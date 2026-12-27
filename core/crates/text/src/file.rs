//! A text's file: how its bytes are read and written again, and whether
//! someone else wrote it meanwhile.

use std::fmt;
use std::fs::{self, File, Metadata};
use std::hash::{DefaultHasher, Hasher};
use std::io::{self, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use ropey::Rope;

#[cfg(windows)]
use crate::replace;

/// Larger is a dump, not something to edit: the text takes its size again in
/// the view and in the syntax tree.
pub const MAX_BYTES: u64 = 256 << 20;

/// How a file's bytes are text, so that they are written back the same.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Encoding {
    #[default]
    Utf8,
    /// With the byte-order mark it began with, which is not in the text.
    Utf8WithMark,
    Utf16Le,
    Utf16Be,
    /// None of them: every byte a character, so that it can be read. A guess,
    /// so it is never written.
    Latin1,
}

impl Encoding {
    pub fn name(self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Utf8WithMark => "UTF-8 with BOM",
            Self::Utf16Le => "UTF-16 LE",
            Self::Utf16Be => "UTF-16 BE",
            Self::Latin1 => "Latin-1",
        }
    }

    /// Why a text read so can't be edited, if it can't.
    pub fn read_only(self) -> Option<&'static str> {
        (self == Self::Latin1).then_some(
            "Read as Latin-1 because it isn't UTF-8 — read only, so it is never written in another encoding",
        )
    }

    /// The text, or None for a binary file. UTF-16 only by its mark, and only
    /// when all of it is: without one its NULs say binary, as they do to git.
    pub fn decode(bytes: Vec<u8>) -> Option<(Rope, Self)> {
        let utf16 = match bytes.get(..2) {
            Some([0xFF, 0xFE]) => decode_utf16(&bytes[2..], u16::from_le_bytes, Self::Utf16Le),
            Some([0xFE, 0xFF]) => decode_utf16(&bytes[2..], u16::from_be_bytes, Self::Utf16Be),
            _ => None,
        };
        if utf16.is_some() {
            return utf16;
        }
        if bytes.iter().take(8192).any(|byte| *byte == 0) {
            return None;
        }
        Some(match std::str::from_utf8(&bytes) {
            Ok(text) => match text.strip_prefix('\u{FEFF}') {
                Some(text) => (Rope::from_str(text), Self::Utf8WithMark),
                None => (Rope::from_str(text), Self::Utf8),
            },
            Err(_) => {
                let text: String = bytes.into_iter().map(char::from).collect();
                (Rope::from_str(&text), Self::Latin1)
            }
        })
    }

    /// Writes `text` as the file had it.
    fn encode(self, text: &Rope, mut to: impl Write) -> io::Result<()> {
        let unit: fn(u16) -> [u8; 2] = match self {
            Self::Utf8 | Self::Utf8WithMark => {
                if self == Self::Utf8WithMark {
                    to.write_all("\u{FEFF}".as_bytes())?;
                }
                return text.chunks().try_for_each(|chunk| to.write_all(chunk.as_bytes()));
            }
            Self::Utf16Le => u16::to_le_bytes,
            Self::Utf16Be => u16::to_be_bytes,
            Self::Latin1 => return Err(io::Error::other("a text read as Latin-1 isn't written")),
        };
        to.write_all(&unit(0xFEFF))?;
        text.chunks().flat_map(str::encode_utf16).try_for_each(|code| to.write_all(&unit(code)))
    }
}

fn decode_utf16(
    bytes: &[u8],
    unit: fn([u8; 2]) -> u16,
    encoding: Encoding,
) -> Option<(Rope, Encoding)> {
    let (pairs, rest) = bytes.as_chunks::<2>();
    let text: Result<String, _> = char::decode_utf16(pairs.iter().copied().map(unit)).collect();
    // One that isn't whole couldn't be written back as it was.
    text.ok().filter(|_| rest.is_empty()).map(|text| (Rope::from_str(&text), encoding))
}

/// Why a file has no text to show. What it says is for the person.
#[derive(Debug)]
#[non_exhaustive]
pub enum OpenError {
    Binary,
    /// A folder, a pipe, a device: reading one might never end.
    NotAFile,
    TooLarge(u64),
    Io(io::Error),
}

impl fmt::Display for OpenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Binary => f.write_str("Binary file."),
            Self::NotAFile => f.write_str("Not a regular file."),
            Self::TooLarge(bytes) => {
                write!(f, "Too large to edit here ({} MB).", bytes.div_ceil(1 << 20))
            }
            Self::Io(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for OpenError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        if let Self::Io(error) = self { Some(error) } else { None }
    }
}

impl From<io::Error> for OpenError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// How a file was when it was last read or written here, to tell someone
/// else's change of it: what the system says of it, and what it held, which
/// decides when the system says it changed. A checkout there and back, or a
/// formatter with nothing to do, writes the same bytes again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Stamp {
    length: u64,
    modified: Option<SystemTime>,
    /// The file's own number, or on Windows when it was made: a rename over it
    /// makes it another.
    file: u64,
    contents: u64,
    /// Read long enough after it was modified for the next change to have
    /// another time: file systems count in steps of up to two seconds.
    settled: bool,
}

const STEP: Duration = Duration::from_secs(2);

impl Stamp {
    fn new(about: &Metadata, contents: u64) -> Self {
        let modified = about.modified().ok();
        Self {
            length: about.len(),
            modified,
            file: file_number(about),
            contents,
            settled: modified
                .and_then(|modified| SystemTime::now().duration_since(modified).ok())
                .is_some_and(|age| age > STEP),
        }
    }

    /// Nothing says it changed, and something would have.
    fn is_of(&self, about: &Metadata) -> bool {
        self.settled
            && self.length == about.len()
            && self.modified.is_some()
            && self.modified == about.modified().ok()
            && self.file == file_number(about)
    }
}

#[cfg(unix)]
fn file_number(about: &Metadata) -> u64 {
    std::os::unix::fs::MetadataExt::ino(about)
}

#[cfg(unix)]
fn is_one(path: &Path, other: &Path) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    let place = |path| fs::metadata(path).ok().map(|about: Metadata| (about.dev(), about.ino()));
    place(path).is_some_and(|one| Some(one) == place(other))
}

/// A path that was asked of the system has the capitals that the disk has.
#[cfg(windows)]
fn is_one(path: &Path, other: &Path) -> bool {
    let real = |path: &Path| path.canonicalize().ok();
    real(path).is_some_and(|one| Some(one) == real(other))
}

/// The number itself takes opening the file.
#[cfg(windows)]
fn file_number(about: &Metadata) -> u64 {
    std::os::windows::fs::MetadataExt::creation_time(about)
}

fn hash(bytes: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    hasher.write(bytes);
    hasher.finish()
}

/// A file as it was read.
#[derive(Debug, Clone)]
pub struct Loaded {
    pub text: Rope,
    pub encoding: Encoding,
    pub(crate) stamp: Stamp,
}

/// What a file is now, beside what was last read or written here.
#[derive(Debug, Clone)]
pub enum Disk {
    /// As it was, or written again with the same bytes.
    Same,
    Changed(Loaded),
    /// Gone, or no longer anything that can be read as text.
    Lost,
}

/// The file a text is from. Reading, writing and asking take as long as the
/// disk does: call them off the interface's thread, on a clone.
#[derive(Debug, Clone)]
pub struct TextFile {
    path: PathBuf,
    encoding: Encoding,
    pub(crate) stamp: Option<Stamp>,
}

impl TextFile {
    /// Reads `path`, through a link to what it points at.
    pub fn open(path: impl Into<PathBuf>) -> Result<(Self, Rope), OpenError> {
        let path = path.into();
        let (bytes, stamp) = read(&path)?;
        let (text, encoding) = Encoding::decode(bytes).ok_or(OpenError::Binary)?;
        Ok((Self { path, encoding, stamp: Some(stamp) }, text))
    }

    /// A file to be made by the first save.
    pub fn to_be_made(path: impl Into<PathBuf>, encoding: Encoding) -> Self {
        Self { path: path.into(), encoding, stamp: None }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn encoding(&self) -> Encoding {
        self.encoding
    }

    /// The same file under another name, renamed from here.
    pub fn moved_to(&mut self, path: impl Into<PathBuf>) {
        self.path = path.into();
    }

    /// Whether `path` is this file too, and not another that has its bytes.
    pub(crate) fn is_at(&self, path: &Path) -> bool {
        let real = |path: &Path| path.canonicalize().ok();
        let Some((own, other)) = real(&self.path).zip(real(path)) else { return false };
        own == other || self.differs_in_capitals(path) && is_one(&own, &other)
    }

    /// In the same folder, by the same name in small letters.
    fn differs_in_capitals(&self, path: &Path) -> bool {
        let small = |path: &Path| Some(path.file_name()?.to_str()?.to_lowercase());
        let folders = self.path.parent().zip(path.parent());
        self.path.file_name() != path.file_name()
            && small(&self.path).is_some_and(|name| Some(name) == small(path))
            && folders.is_some_and(|(own, other)| own == other || is_one(own, other))
    }

    /// The same file by its name `path`, which the disk has then too when it is
    /// the old one in other capitals.
    pub(crate) fn named(&self, path: &Path) -> io::Result<Self> {
        if self.differs_in_capitals(path) && self.path.symlink_metadata().is_ok() {
            fs::rename(&self.path, path)?;
        }
        Ok(Self { path: path.to_owned(), ..self.clone() })
    }

    /// Someone else's file, taken as read.
    pub(crate) fn follow(&mut self, loaded: &Loaded) {
        self.encoding = loaded.encoding;
        self.stamp = Some(loaded.stamp.clone());
    }

    /// Whether someone else changed the file. Ours is `Same`: a watcher tells
    /// of our own saves too.
    pub fn look(&self) -> Result<Disk, OpenError> {
        let about = match fs::metadata(&self.path) {
            Ok(about) => about,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(if self.stamp.is_some() { Disk::Lost } else { Disk::Same });
            }
            Err(error) => return Err(error.into()),
        };
        if self.stamp.as_ref().is_some_and(|stamp| stamp.is_of(&about)) {
            return Ok(Disk::Same);
        }
        let (bytes, stamp) = match read(&self.path) {
            Ok(read) => read,
            Err(OpenError::NotAFile | OpenError::TooLarge(_)) => return Ok(Disk::Lost),
            Err(OpenError::Io(error)) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(Disk::Lost);
            }
            Err(error) => return Err(error),
        };
        if let Some(ours) = &self.stamp
            && (ours.contents, ours.length) == (stamp.contents, stamp.length)
        {
            return Ok(Disk::Same);
        }
        Ok(match Encoding::decode(bytes) {
            Some((text, encoding)) => Disk::Changed(Loaded { text, encoding, stamp }),
            None => Disk::Lost,
        })
    }

    /// Writes `text` whole or not at all: beside the file, then renamed over
    /// it, with its permissions; through a link to what it points at. On
    /// Windows, where that can't be done while others have it open, over the
    /// file itself. It asks nothing: [`Document`](crate::Document) looks first.
    pub(crate) fn write(&mut self, text: &Rope) -> io::Result<()> {
        let target = followed(&self.path)?;
        let folder = target.parent().filter(|folder| !folder.as_os_str().is_empty());
        let about = match fs::metadata(&target) {
            Ok(about) => Some(about),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error),
        };
        if about.as_ref().is_some_and(|about| about.permissions().readonly()) {
            // The rename would go through where writing the file doesn't.
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, "the file is read-only"));
        }
        let mut new = tempfile::Builder::new();
        new.prefix(".overterm-");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            // A new file's, less what the person's umask takes.
            let mode = if about.is_some() { 0o600 } else { 0o666 };
            new.permissions(fs::Permissions::from_mode(mode));
        }
        let folder = folder.unwrap_or(Path::new("."));
        #[cfg(windows)]
        let new = match about {
            Some(_) => replace::beside(&target, folder, &new)?,
            None => new.tempfile_in(folder)?,
        };
        #[cfg(not(windows))]
        let new = new.tempfile_in(folder)?;
        let mut hashing =
            Hashing { to: BufWriter::new(new.as_file()), hasher: DefaultHasher::new() };
        self.encoding.encode(text, &mut hashing)?;
        hashing.flush()?;
        let contents = hashing.hasher.finish();
        drop(hashing);
        if let Some(about) = &about {
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                // Another's group needs a right we may not have.
                let _ = std::os::unix::fs::fchown(new.as_file(), None, Some(about.gid()));
            }
            new.as_file().set_permissions(about.permissions())?;
        }
        new.as_file().sync_all()?;
        #[cfg(windows)]
        if about.is_some() {
            replace::over(new.into_temp_path(), &target)?;
            self.stamp = Some(Stamp::new(&fs::metadata(&target)?, contents));
            return Ok(());
        }
        let written = new.persist(&target).map_err(|error| error.error)?;
        self.stamp = Some(Stamp::new(&written.metadata()?, contents));
        Ok(())
    }
}

/// Hashes what goes by, as [`hash`] does the whole at once.
struct Hashing<W> {
    to: W,
    hasher: DefaultHasher,
}

impl<W: Write> Write for Hashing<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let written = self.to.write(bytes)?;
        self.hasher.write(&bytes[..written]);
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.to.flush()
    }
}

fn read(path: &Path) -> Result<(Vec<u8>, Stamp), OpenError> {
    // Asked before it is opened: opening a pipe waits for its other end.
    let about = fs::metadata(path)?;
    if !about.is_file() {
        return Err(OpenError::NotAFile);
    }
    if about.len() > MAX_BYTES {
        return Err(OpenError::TooLarge(about.len()));
    }
    let file = File::open(path)?;
    // Before reading: written while it is read, it isn't what this says.
    let about = file.metadata()?;
    let mut bytes = Vec::with_capacity(about.len() as usize);
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(OpenError::TooLarge(bytes.len() as u64));
    }
    let stamp = Stamp::new(&about, hash(&bytes));
    Ok((bytes, stamp))
}

/// What a link points at in the end, even when nothing is there yet.
fn followed(path: &Path) -> io::Result<PathBuf> {
    let mut path = path.to_owned();
    // As many as Linux follows.
    for _ in 0..40 {
        match fs::read_link(&path) {
            Ok(target) => path = path.parent().unwrap_or(Path::new("")).join(target),
            Err(_) => return Ok(path),
        }
    }
    Err(io::Error::other("too many links, one to the other"))
}
