//! What comes out of a container, written on this computer.
//!
//! It is made beside its place, in a folder or a file that nobody else has, and moved there
//! once all of it came: whatever goes wrong before leaves nothing. In that folder there are
//! only folders and files that were made here, so there is no link to follow.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use overterm_docker::tar::{Event, Header, Kind, Reader};
use tempfile::{NamedTempFile, TempDir};

use super::{MOST_COPIED, MOST_OUT, shown};

pub(super) const DEEPEST: usize = 64;
/// So many of those that were left out are named.
pub(super) const NAMED: usize = 5;
/// The longest first line.
const HEAD: usize = 64;

/// Where it goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct To {
    pub path: PathBuf,
    /// The person said that the file which is there goes. Never a folder.
    pub replaces: bool,
}

/// What became of it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Copied {
    pub files: usize,
    pub bytes: u64,
    /// Links, devices, and names that can't be had here.
    pub left_out: usize,
    /// Some of them, as they are shown.
    pub named: Vec<String>,
}

/// Whether a name can be one here, and only that: no way elsewhere, nothing that can't be
/// seen, and on Windows no device and no second stream of a file.
pub fn fits_here(name: &str) -> bool {
    fits(name, cfg!(windows))
}

pub(super) fn fits(name: &str, is_windows: bool) -> bool {
    let is_one = !matches!(name, "" | "." | "..")
        && name.len() <= 255
        && !name.contains(['/', '\\', '\u{FFFD}'])
        && !name.chars().any(super::is_unseen);
    if !is_one || !is_windows {
        return is_one;
    }
    let stem = name.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    let is_port = |it: &str| {
        let number = it.strip_prefix("COM").or_else(|| it.strip_prefix("LPT"));
        number.is_some_and(|it| it.chars().count() == 1 && !it.starts_with(char::is_alphabetic))
    };
    let is_device = matches!(&*stem, "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$");
    !name.contains(['<', '>', ':', '"', '|', '?', '*'])
        && !name.ends_with(['.', ' '])
        && !is_device
        && !is_port(&stem)
}

fn couldnt(what: &Path, why: &io::Error) -> String {
    format!("{} couldn't be written: {why}.", what.display())
}

fn too_long() -> String {
    format!(
        "It is more than {} MB, so it wasn't copied. kubectl cp in a terminal has no such bound.",
        MOST_OUT >> 20
    )
}

impl To {
    fn folder(&self) -> Result<&Path, String> {
        let folder = self.path.parent().filter(|_| self.path.is_absolute());
        folder.ok_or_else(|| format!("{} is no place for it.", self.path.display()))
    }

    fn is_taken(&self) -> bool {
        fs::symlink_metadata(&self.path).is_ok()
    }

    fn taken(&self) -> String {
        format!("There is a {} already, and it was left as it is.", self.path.display())
    }
}

/// One file, which comes with its size on a line before it.
pub(crate) struct OneFile {
    to: To,
    file: NamedTempFile,
    head: Vec<u8>,
    size: Option<u64>,
    copied: Copied,
    failed: Option<String>,
}

impl OneFile {
    pub fn new(to: To) -> Result<Self, String> {
        let file = NamedTempFile::with_prefix_in(".overterm-", to.folder()?);
        let file = file.map_err(|it| couldnt(&to.path, &it))?;
        let copied = Copied { files: 1, ..Copied::default() };
        Ok(Self { to, file, head: Vec::new(), size: None, copied, failed: None })
    }

    /// `false`: nothing more of it is wanted.
    pub fn hears(&mut self, mut more: &[u8]) -> bool {
        if self.failed.is_some() {
            return false;
        }
        if self.size.is_none() {
            let end = more.iter().position(|it| *it == b'\n');
            self.head.extend_from_slice(&more[..end.unwrap_or(more.len())]);
            let Some(end) = end else {
                if self.head.len() > HEAD {
                    self.failed = Some("The container didn't say how long the file is.".into());
                }
                return self.failed.is_none();
            };
            more = &more[end + 1..];
            self.size = std::str::from_utf8(&self.head).ok().and_then(|it| it.trim().parse().ok());
            if self.size.is_none() {
                self.failed = Some("The container didn't say how long the file is.".into());
            }
        }
        self.copied.bytes += more.len() as u64;
        if self.size.is_some_and(|it| it > MOST_OUT) || self.copied.bytes > MOST_OUT {
            self.failed = Some(too_long());
        } else if let Err(why) = self.file.write_all(more) {
            self.failed = Some(couldnt(&self.to.path, &why));
        }
        self.failed.is_none()
    }

    pub fn failed(&self) -> Option<String> {
        self.failed.clone()
    }

    pub fn ends(self) -> Result<Copied, String> {
        if let Some(why) = self.failed {
            return Err(why);
        }
        if self.size.is_none_or(|it| self.copied.bytes < it) {
            return Err("The file was cut short on its way, so it wasn't kept.".into());
        }
        let done = match self.to.replaces {
            true => self.file.persist(&self.to.path),
            false => self.file.persist_noclobber(&self.to.path),
        };
        match done {
            Ok(_) => Ok(self.copied),
            Err(_) if !self.to.replaces && self.to.is_taken() => Err(self.to.taken()),
            Err(why) => Err(couldnt(&self.to.path, &why.error)),
        }
    }
}

/// A folder with all that is in it, as a tar.
pub(crate) struct Folder {
    to: To,
    made: TempDir,
    reader: Reader,
    file: Option<File>,
    entries: usize,
    copied: Copied,
    failed: Option<String>,
}

impl Folder {
    pub fn new(to: To) -> Result<Self, String> {
        if to.is_taken() {
            return Err(to.taken());
        }
        let made = tempfile::Builder::new().prefix(".overterm-").tempdir_in(to.folder()?);
        let made = made.map_err(|it| couldnt(&to.path, &it))?;
        Ok(Self {
            to,
            made,
            reader: Reader::new(),
            file: None,
            entries: 0,
            copied: Copied::default(),
            failed: None,
        })
    }

    pub fn hears(&mut self, more: &[u8]) -> bool {
        if self.failed.is_some() {
            return false;
        }
        for event in self.reader.feed(more) {
            let done = match event {
                Event::Entry(header) => self.begins(&header),
                Event::Data(data) => self.goes_on(&data),
                Event::End => {
                    self.file = None;
                    Ok(())
                }
            };
            if let Err(why) = done {
                self.failed = Some(why);
                return false;
            }
        }
        true
    }

    fn leaves_out(&mut self, name: &str) {
        self.copied.left_out += 1;
        if self.copied.named.len() < NAMED {
            self.copied.named.push(shown(name));
        }
    }

    fn begins(&mut self, header: &Header) -> Result<(), String> {
        self.entries += 1;
        if self.entries > MOST_COPIED {
            return Err(format!(
                "It holds more than {MOST_COPIED} files and folders, so it wasn't copied. kubectl \
                 cp in a terminal has no such bound."
            ));
        }
        if u64::try_from(header.size).is_ok_and(|it| self.copied.bytes + it > MOST_OUT) {
            return Err(too_long());
        }
        let parts: Vec<_> = header.name.split('/').filter(|it| !matches!(*it, "" | ".")).collect();
        let is_kept = matches!(header.kind, Kind::File | Kind::Directory)
            && !header.name.starts_with('/')
            && parts.len() <= DEEPEST
            && parts.iter().all(|it| fits_here(it));
        if !is_kept {
            self.leaves_out(&header.name);
            return Ok(());
        }
        let Some((own, folders)) = parts.split_last() else { return Ok(()) };
        let mut at = self.made.path().to_owned();
        let is_folder = header.kind == Kind::Directory;
        for part in folders.iter().chain(is_folder.then_some(own)) {
            at.push(part);
            // Made here before, or by an entry that has its name in another case.
            let is_there = || fs::symlink_metadata(&at).is_ok_and(|it| it.is_dir());
            match fs::create_dir(&at) {
                Ok(()) => {}
                Err(_) if is_there() => {}
                Err(why) if why.kind() == io::ErrorKind::AlreadyExists => {
                    self.leaves_out(&header.name);
                    return Ok(());
                }
                Err(why) => return Err(couldnt(&self.to.path, &why)),
            }
        }
        if is_folder {
            return Ok(());
        }
        match OpenOptions::new().write(true).create_new(true).open(at.join(own)) {
            Ok(file) => {
                self.file = Some(file);
                self.copied.files += 1;
            }
            Err(why) if why.kind() == io::ErrorKind::AlreadyExists => {
                self.leaves_out(&header.name);
            }
            Err(why) => return Err(couldnt(&self.to.path, &why)),
        }
        Ok(())
    }

    fn goes_on(&mut self, data: &[u8]) -> Result<(), String> {
        let Some(file) = &mut self.file else { return Ok(()) };
        self.copied.bytes += data.len() as u64;
        if self.copied.bytes > MOST_OUT {
            return Err(too_long());
        }
        file.write_all(data).map_err(|it| couldnt(&self.to.path, &it))
    }

    pub fn failed(&self) -> Option<String> {
        self.failed.clone()
    }

    pub fn ends(mut self) -> Result<Copied, String> {
        self.file = None;
        if let Some(why) = self.failed {
            return Err(why);
        }
        if !self.reader.finished() {
            return Err("The folder was cut short on its way, so it wasn't kept.".into());
        }
        if self.to.is_taken() {
            return Err(self.to.taken());
        }
        fs::rename(self.made.path(), &self.to.path).map_err(|it| couldnt(&self.to.path, &it))?;
        // It isn't there any more to be taken away.
        let _ = self.made.keep();
        Ok(self.copied)
    }
}
