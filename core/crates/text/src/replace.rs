//! Writing over a file on Windows. A rename puts another one in its place, with
//! its folder's rights and without its other streams, and is refused while
//! anybody has the file open. So the new one takes over what the old one has
//! (`ReplaceFileW`), and where that can't be done the file itself is written.

#![allow(unsafe_code, reason = "a file's rights and handing them on have no safe wrapper")]

use std::fs::{self, File, TryLockError};
use std::io::{self, BufReader, Read};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::FromRawHandle;
use std::path::{Path, PathBuf};

use tempfile::{NamedTempFile, TempPath};
use windows::Win32::Foundation::{
    ERROR_INVALID_FUNCTION, ERROR_NOT_SUPPORTED, ERROR_SUCCESS, GENERIC_READ, GENERIC_WRITE,
    HLOCAL, LocalFree, WIN32_ERROR,
};
use windows::Win32::Security::Authorization::{GetNamedSecurityInfoW, SE_FILE_OBJECT};
use windows::Win32::Security::{
    DACL_SECURITY_INFORMATION, EqualSid, OBJECT_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION,
    PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES,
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
    let rights = Kept::of(&long(target), DACL_SECURITY_INFORMATION)?;
    names.make_in(long(folder), |path| create(path, rights.as_ref()))
}

/// Gives `target` the text of `new`: whole, or it stays as it was, but for the
/// disk failing in the middle of the second way. Then the error says where the
/// text is.
pub(crate) fn over(new: TempPath, target: &Path) -> io::Result<()> {
    if !is_anothers(&new, target) && replaced(&new, target)? {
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

fn create(path: &Path, rights: Option<&Kept>) -> io::Result<File> {
    let name = wide(path);
    let attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        // None are its folder's.
        lpSecurityDescriptor: rights.map_or(std::ptr::null_mut(), |rights| rights.kept.0),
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

/// Whether `target` belongs to somebody else than `new`, which is whoever's
/// saves, or for an administrator all of theirs. In its place `new` would stay
/// that: to give it away takes a right that few have, and takes the owner's
/// own rights off it.
fn is_anothers(new: &Path, target: &Path) -> bool {
    let owner = |path: &Path| Kept::of(&long(path), OWNER_SECURITY_INFORMATION).ok().flatten();
    let (Some(new), Some(target)) = (owner(new), owner(target)) else { return false };
    // SAFETY: both are there as long as what they are in.
    unsafe { EqualSid(new.owner, target.owner) }.is_err()
}

/// Of a file's own: who may do what with it, or whose it is.
struct Kept {
    kept: PSECURITY_DESCRIPTOR,
    /// In `kept`, or null.
    owner: PSID,
}

impl Kept {
    /// None on a disk that has none.
    fn of(path: &Path, what: OBJECT_SECURITY_INFORMATION) -> io::Result<Option<Self>> {
        let name = wide(path);
        let mut kept = PSECURITY_DESCRIPTOR::default();
        let mut owner = PSID::default();
        // SAFETY: the name ends with a zero, and both are there to be written
        // to. What it answers is freed once, below.
        let answer = unsafe {
            GetNamedSecurityInfoW(
                PCWSTR(name.as_ptr()),
                SE_FILE_OBJECT,
                what,
                Some(&raw mut owner),
                None,
                None,
                None,
                &raw mut kept,
            )
        };
        match answer {
            ERROR_SUCCESS => Ok(Some(Self { kept, owner })),
            ERROR_NOT_SUPPORTED | ERROR_INVALID_FUNCTION => Ok(None),
            code => Err(io::Error::from_raw_os_error(code.0.cast_signed())),
        }
    }
}

impl Drop for Kept {
    fn drop(&mut self) {
        // SAFETY: the system made it, for this call to free.
        unsafe { LocalFree(Some(HLOCAL(self.kept.0))) };
    }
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
