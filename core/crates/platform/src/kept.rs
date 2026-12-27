//! The files that Overterm keeps of its own, in the person's support folder: small,
//! this user's alone, there whole or not at all.
//!
//! One that can't be read is not an empty one. It is laid aside ([`set_aside`]) before
//! a new one takes its place: a person's hand slipped in it, or a newer Overterm wrote
//! it, and what he made is in there.

use std::ffi::OsStr;
use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

/// What is in a file of this user's that isn't a link and isn't larger than `most`.
/// `None`: there is none.
pub fn read(path: &Path, most: u64) -> io::Result<Option<Vec<u8>>> {
    let mut options = File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use rustix::fs::OFlags;
        // Not held up by what only looks like a file.
        let flags = (OFlags::NOFOLLOW | OFlags::NONBLOCK).bits();
        std::os::unix::fs::OpenOptionsExt::custom_flags(&mut options, flags as i32);
    }
    #[cfg(not(unix))]
    if fs::symlink_metadata(path).is_ok_and(|found| found.is_symlink()) {
        return Err(refused(path, "a link"));
    }
    let file = match options.open(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        file => file?,
    };
    let found = file.metadata()?;
    if !found.is_file() {
        return Err(refused(path, "no plain file"));
    }
    if !is_own(&found) {
        return Err(refused(path, "somebody else's"));
    }
    let mut bytes = Vec::new();
    file.take(most.saturating_add(1)).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > most {
        return Err(refused(path, "too large"));
    }
    Ok(Some(bytes))
}

/// The whole of it at once, for this user alone, on the disk before it takes the old
/// one's place. What is there and isn't a plain file is left as it is.
pub fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let folder = path.parent().ok_or_else(|| refused(path, "in no folder"))?;
    crate::private::make(folder)?;
    if fs::symlink_metadata(path).is_ok_and(|found| !found.is_file()) {
        return Err(refused(path, "no plain file"));
    }
    // Made for its owner alone.
    let mut new = tempfile::NamedTempFile::new_in(folder)?;
    new.write_all(bytes)?;
    new.as_file().sync_all()?;
    new.persist(path).map_err(|error| error.error)?;
    Ok(())
}

/// Moves a file away that can't be read, beside it: `tasks.json` as
/// `tasks.unreadable-<at>.json`, and where it went. `at` says when, in a file's name.
pub fn set_aside(path: &Path, at: impl fmt::Display) -> io::Result<PathBuf> {
    let stem = path.file_stem().and_then(OsStr::to_str);
    let stem = stem.ok_or_else(|| refused(path, "without a name"))?;
    let end = path.extension().and_then(OsStr::to_str);
    let end = end.map(|end| format!(".{end}")).unwrap_or_default();
    // Nobody's hand slips a hundred times within a second.
    for number in 1..=100 {
        let number = if number == 1 { String::new() } else { format!("-{number}") };
        let aside = path.with_file_name(format!("{stem}.unreadable-{at}{number}{end}"));
        if fs::symlink_metadata(&aside).is_err() {
            fs::rename(path, &aside)?;
            return Ok(aside);
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

/// Whether one of its name lies aside.
pub fn is_any_aside(path: &Path) -> bool {
    let (Some(folder), Some(stem)) = (path.parent(), path.file_stem()) else { return false };
    let start = format!("{}.unreadable-", stem.to_string_lossy());
    let Ok(names) = fs::read_dir(folder) else { return false };
    names.flatten().any(|it| it.file_name().to_string_lossy().starts_with(&start))
}

#[cfg(unix)]
fn is_own(found: &fs::Metadata) -> bool {
    std::os::unix::fs::MetadataExt::uid(found) == rustix::process::geteuid().as_raw()
}

#[cfg(not(unix))]
fn is_own(_: &fs::Metadata) -> bool {
    true
}

fn refused(path: &Path, why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, format!("{} is {why}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_there_whole_and_laid_aside_whole() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a/b.json");
        assert!(read(&path, 10).unwrap().is_none());
        assert!(!is_any_aside(&path));
        write(&path, b"one").unwrap();
        write(&path, b"two and").unwrap();
        assert_eq!(read(&path, 7).unwrap().unwrap(), b"two and");
        assert!(read(&path, 6).unwrap_err().to_string().ends_with("is too large"));
        assert!(read(folder.path(), 10).is_err());
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1, "nothing beside it");

        let at = "2026-09-27-143005";
        let aside = set_aside(&path, at).unwrap();
        assert!(aside.ends_with("b.unreadable-2026-09-27-143005.json") && !path.exists());
        assert!(is_any_aside(&path));
        write(&path, b"again").unwrap();
        let second = set_aside(&path, at).unwrap();
        assert!(second.ends_with("b.unreadable-2026-09-27-143005-2.json"));
        assert_eq!(read(&aside, 10).unwrap().unwrap(), b"two and");
        assert!(set_aside(&path, at).is_err(), "there is none");
    }

    #[cfg(unix)]
    #[test]
    fn it_is_this_users_alone_and_never_reached_through_a_link() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("new/a.json");
        write(&path, b"{}").unwrap();
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!((mode(&path), mode(path.parent().unwrap())), (0o600, 0o700));
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        write(&path, b"{}").unwrap();
        assert_eq!(mode(&path), 0o600, "also over one that others could read");

        let link = folder.path().join("link.json");
        symlink(&path, &link).unwrap();
        assert!(read(&link, 10).is_err() && write(&link, b"through it").is_err());
        assert_eq!(read(&path, 10).unwrap().unwrap(), b"{}");
    }
}
