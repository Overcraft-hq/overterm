//! Writing over a file on Windows. A rename puts another one in its place, with
//! its folder's rights and without its other streams, and is refused while
//! anybody has the file open. So the new one takes over what the old one has
//! (`ReplaceFileW`), and where that can't be done, or would let anybody at it who
//! can't now, the file itself is written.

#![allow(unsafe_code, reason = "a file's rights and handing them on have no safe wrapper")]

use std::fs::{self, File, TryLockError};
use std::io::{self, BufReader, Read};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::FromRawHandle;
use std::path::{Path, PathBuf};

use tempfile::{NamedTempFile, TempPath};
use windows::Win32::Foundation::{
    ERROR_INSUFFICIENT_BUFFER, ERROR_INVALID_FUNCTION, ERROR_NOT_SUPPORTED, GENERIC_READ,
    GENERIC_WRITE, WIN32_ERROR,
};
use windows::Win32::Security::{
    DACL_SECURITY_INFORMATION, GetFileSecurityW, INHERITED_ACE, OWNER_SECURITY_INFORMATION,
    PSECURITY_DESCRIPTOR, SE_DACL_AUTO_INHERIT_REQ, SE_DACL_AUTO_INHERITED, SE_DACL_PRESENT,
    SE_DACL_PROTECTED, SECURITY_ATTRIBUTES, SetFileSecurityW,
};
use windows::Win32::Storage::FileSystem::{
    CREATE_NEW, CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_DELETE, FILE_SHARE_READ,
    FILE_SHARE_WRITE, REPLACE_FILE_FLAGS, ReplaceFileW,
};
use windows::core::PCWSTR;

/// A new file in `folder`, `target`'s, for [`over`]. From the start only those
/// can open it who can open `target`: the text is in it, for a moment or, when
/// something goes wrong, for good.
pub(crate) fn beside(
    target: &Path,
    folder: &Path,
    names: &tempfile::Builder<'_, '_>,
) -> io::Result<NamedTempFile> {
    // Its folder adds nothing to one that says so.
    let rights = Rights::of(target)?.map(|rights| rights.with(SE_DACL_PROTECTED.0));
    names.make_in(long(folder), |path| create(path, rights.as_ref()))
}

/// Gives `target` the text of `new`: whole, or it stays as it was, but for the
/// disk failing in the middle of the second way. Then the error says where the
/// text is.
pub(crate) fn over(new: TempPath, target: &Path) -> io::Result<()> {
    let rights = Rights::of(target)?;
    let stay = match &rights {
        Some(rights) => {
            // In its place `new` would stay whoever's saves, or for an
            // administrator all of theirs. To give it away takes a right that
            // few have, and takes the owner's own rights off it.
            Rights::of(&new)?.is_none_or(|new| new.owner() == rights.owner())
                && (rights.has(SE_DACL_PROTECTED.0) || rights.have_all_of(target)?)
        }
        None => true,
    };
    if stay && replaced(&new, target)? {
        if let Some(rights) = rights {
            rights.put_back(target);
        }
        return Ok(());
    }
    let text = BufReader::with_capacity(1 << 20, File::open(&new)?);
    in_place(new, target, text)
}

/// Whether `new` is in `target`'s place now, with its rights, its streams and
/// the time it was made. If not all of that can be had, or somebody has it
/// open and doesn't let it be renamed, nothing has happened. For a moment
/// there is no file of the name.
fn replaced(new: &Path, target: &Path) -> io::Result<bool> {
    let long = long(target);
    // Without a name for the old one, a failure can leave nothing in its place.
    let old = new.with_extension("old");
    let [this, by, away] = [long.as_path(), new, old.as_path()].map(wide);
    let [this, by, away] = [&this, &by, &away].map(|path| PCWSTR(path.as_ptr()));
    // SAFETY: the three names end with a zero and are there for the call.
    if unsafe { ReplaceFileW(this, by, away, REPLACE_FILE_FLAGS(0), None, None) }.is_ok() {
        // Those who have it open keep it until they close it.
        let _ = fs::remove_file(&old);
        return Ok(true);
    }
    if old.exists() && !long.exists() {
        // The old one went and the new one didn't come.
        fs::rename(&old, &long).map_err(|error| {
            let old = target.with_file_name(old.file_name().unwrap_or_default());
            io::Error::new(error.kind(), format!("{error} The file is now {}.", old.display()))
        })?;
    }
    Ok(false)
}

/// Writes `text`, which is what `new` holds, over the file itself. It keeps all
/// it has, also its readers. `new` is there until the disk has the text.
fn in_place(mut new: TempPath, target: &Path, mut text: impl Read) -> io::Result<()> {
    let length = fs::metadata(&new)?.len();
    let mut file = File::options().write(true).open(target)?;
    // Who has locked a part of it refuses now and not half way, and nobody
    // reads half of it. Not every disk has locks.
    if let Err(TryLockError::WouldBlock) = file.try_lock() {
        let why = "Another program has locked the file.";
        return Err(io::Error::new(io::ErrorKind::ResourceBusy, why));
    }
    // The room first: without it nothing has changed.
    file.set_len(length)?;
    let written = io::copy(&mut text, &mut file).and_then(|_| {
        let _ = file.unlock();
        file.sync_all()
    });
    written.map_err(|error| {
        new.disable_cleanup(true);
        let whole = target.with_file_name(new.file_name().unwrap_or_default());
        let why =
            format!("{error} The file has only a part of the text: all is in {}.", whole.display());
        io::Error::new(error.kind(), why)
    })
}

fn create(path: &Path, rights: Option<&Rights>) -> io::Result<File> {
    let name = wide(path);
    let attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        // None are its folder's.
        lpSecurityDescriptor: rights.map_or(std::ptr::null_mut(), |rights| rights.raw().0),
        bInheritHandle: false.into(),
    };
    // SAFETY: the name ends with a zero, and it, the attributes and the rights
    // in them are there for the call. The new handle is nobody else's.
    unsafe {
        let file = CreateFileW(
            PCWSTR(name.as_ptr()),
            (GENERIC_READ | GENERIC_WRITE).0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            Some(&raw const attributes),
            CREATE_NEW,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )
        .map_err(|error| match WIN32_ERROR::from_error(&error) {
            Some(code) => io::Error::from_raw_os_error(code.0.cast_signed()),
            None => io::Error::other(error),
        })?;
        Ok(File::from_raw_handle(file.0))
    }
}

/// Whose a file is and who may do what with it, in the system's own words (a
/// self-relative security descriptor).
///
/// What a file has of its folder is worked out when it is made, and written
/// down as its own. `ReplaceFileW` works it out anew: that of a file which was
/// moved there, or whose list was made shorter without a word that it is to
/// stay so, can come out longer.
struct Rights(Vec<u32>);

/// One line of the list: its kind, its flags, its length in two bytes, then who
/// and what.
type Entry = Vec<u8>;

/// The kind that permits something. The others refuse it, or say when.
const PERMITS: u8 = 0;

impl Rights {
    /// None on a disk that has none.
    fn of(path: &Path) -> io::Result<Option<Self>> {
        let name = wide(&long(path));
        let what = OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION;
        let mut words = vec![0; 128];
        loop {
            let room = size_of_val(&*words) as u32;
            let mut needed = 0;
            let into = PSECURITY_DESCRIPTOR(words.as_mut_ptr().cast());
            // SAFETY: the name ends with a zero, and there is as much room as
            // is said, aligned as the system wants it.
            let asked = unsafe {
                GetFileSecurityW(PCWSTR(name.as_ptr()), what.0, Some(into), room, &raw mut needed)
            };
            let Err(error) = asked.ok() else { return Ok(Some(Self(words))) };
            match WIN32_ERROR::from_error(&error) {
                Some(ERROR_INSUFFICIENT_BUFFER) if needed > room => {
                    words = vec![0; needed.div_ceil(4) as usize];
                }
                Some(ERROR_NOT_SUPPORTED | ERROR_INVALID_FUNCTION) => return Ok(None),
                Some(code) => return Err(io::Error::from_raw_os_error(code.0.cast_signed())),
                None => return Err(io::Error::other(error)),
            }
        }
    }

    /// As they were to the letter, where they were worked out anew. No more is
    /// permitted either way, so it is no harm if that is refused.
    fn put_back(&self, path: &Path) {
        if Self::of(path).is_ok_and(|now| now.is_some_and(|now| now.is_same(self))) {
            return;
        }
        // The word for "worked out" is only taken from who asks for it to be.
        let asks = if self.has(SE_DACL_AUTO_INHERITED.0) { SE_DACL_AUTO_INHERIT_REQ.0 } else { 0 };
        let rights = Self(self.0.clone()).with(asks);
        let name = wide(&long(path));
        // SAFETY: the name ends with a zero, and the rights are the system's
        // own, there for the call.
        let _ = unsafe {
            SetFileSecurityW(PCWSTR(name.as_ptr()), DACL_SECURITY_INFORMATION, rights.raw())
        };
    }

    /// Whether they are no fewer than what any new file beside `path` gets.
    /// Only then can they be worked out anew without anybody gaining by it.
    fn have_all_of(&self, path: &Path) -> io::Result<bool> {
        let folder = path.parent().filter(|folder| !folder.as_os_str().is_empty());
        let folder = long(folder.unwrap_or(Path::new(".")));
        let usual = tempfile::Builder::new().prefix(".overterm-").tempfile_in(folder)?;
        let Some(usual) = Self::of(usual.path())? else { return Ok(true) };
        Ok(match (self.list(), usual.list()) {
            // Where something is refused, the order counts as well.
            (Some(own), Some(usual)) => {
                let own: Vec<_> = own.into_iter().map(as_its_own).collect();
                own.iter().all(|entry| entry[0] == PERMITS)
                    && usual.into_iter().map(as_its_own).all(|entry| own.contains(&entry))
            }
            (own, usual) => own.is_none() && usual.is_none(),
        })
    }

    fn is_same(&self, other: &Self) -> bool {
        let known = SE_DACL_PROTECTED.0 | SE_DACL_AUTO_INHERITED.0;
        self.control() & known == other.control() & known && self.list() == other.list()
    }

    fn control(&self) -> u16 {
        (self.0[0] >> 16) as u16
    }

    fn has(&self, flag: u16) -> bool {
        self.control() & flag != 0
    }

    fn with(mut self, flags: u16) -> Self {
        self.0[0] |= u32::from(flags) << 16;
        self
    }

    /// The number of whose it is.
    fn owner(&self) -> Option<Vec<u8>> {
        let bytes = self.part(self.0[1])?;
        let count = usize::from(*bytes.get(1)?);
        Some(bytes.get(..8 + 4 * count)?.to_vec())
    }

    /// None where there is none, and anybody may do anything.
    fn list(&self) -> Option<Vec<Entry>> {
        let bytes = self.part(self.0[4]).filter(|_| self.has(SE_DACL_PRESENT.0))?;
        let word =
            |at: usize| Some(usize::from(u16::from_le_bytes([bytes[at], *bytes.get(at + 1)?])));
        let mut at = 8;
        (0..word(4)?)
            .map(|_| {
                let entry = bytes.get(at..at + word(at + 2)?.max(4))?.to_vec();
                at += entry.len();
                Some(entry)
            })
            .collect()
    }

    /// The part that begins at this byte, if there is one.
    fn part(&self, at: u32) -> Option<Vec<u8>> {
        let bytes = self.0.iter().flat_map(|word| word.to_le_bytes());
        (at != 0).then(|| bytes.skip(at as usize).collect())
    }

    fn raw(&self) -> PSECURITY_DESCRIPTOR {
        PSECURITY_DESCRIPTOR(self.0.as_ptr().cast_mut().cast())
    }
}

/// Without the word that it is its folder's.
fn as_its_own(mut entry: Entry) -> Entry {
    entry[1] &= !(INHERITED_ACE.0 as u8);
    entry
}

/// The path in its long form, which isn't held to 260 letters. Some disks have
/// none.
fn long(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_owned())
}

/// For a call that reads until a zero.
fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    /// As a disk that is pulled out.
    struct Torn;

    impl Read for Torn {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::other("The disk is gone."))
        }
    }

    #[test]
    fn the_text_is_nobodys_who_cant_read_the_file() {
        let folder = tempfile::tempdir().unwrap();
        let target = folder.path().join("a.txt");
        fs::write(&target, "text").unwrap();
        let mut rights = Rights::of(&target).unwrap().unwrap();
        let all = rights.list().unwrap().len();
        assert!(all > 1, "it has its folder's");
        // One entry of them, and no word that it is to stay so.
        rights.0[0] &= !(u32::from(SE_DACL_PROTECTED.0) << 16);
        let list = rights.0[4] as usize / 4;
        rights.0[list + 1] = rights.0[list + 1] & 0xffff_0000 | 1;
        rights.put_back(&target);
        let rights = Rights::of(&target).unwrap().unwrap();
        assert_eq!((rights.list().unwrap().len(), rights.has(SE_DACL_PROTECTED.0)), (1, false));
        assert!(!rights.have_all_of(&target).unwrap());
        let new = beside(&target, folder.path(), &tempfile::Builder::new()).unwrap();
        let new = Rights::of(new.path()).unwrap().unwrap();
        assert_eq!((new.list(), new.has(SE_DACL_PROTECTED.0)), (rights.list(), true));
    }

    #[test]
    fn what_fails_half_way_says_where_the_text_is() {
        let folder = tempfile::tempdir().unwrap();
        let target = folder.path().join("a.txt");
        fs::write(&target, "the old text").unwrap();
        let mut new = beside(&target, folder.path(), &tempfile::Builder::new()).unwrap();
        new.write_all(b"all of the new text").unwrap();
        let torn = b"all of".chain(Torn);
        let error = in_place(new.into_temp_path(), &target, torn).unwrap_err().to_string();
        let mut others = fs::read_dir(folder.path()).unwrap().map(|entry| entry.unwrap().path());
        let whole = others.find(|path| *path != target).unwrap();
        assert!(error.contains(whole.to_str().unwrap()), "{error}");
        assert_eq!(fs::read_to_string(whole).unwrap(), "all of the new text");
    }
}
