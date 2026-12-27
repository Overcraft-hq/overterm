//! The files that Activity keeps: small, this user's alone, whole or not
//! there.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use jiff::ZonedDateTime;

/// A file of this user's that isn't a link and isn't larger than `most`.
/// `None`: there is none.
pub(crate) fn read(path: &Path, most: u64) -> io::Result<Option<Vec<u8>>> {
    read_of(path, most, is_own)
}

/// The same of whosever it is.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn read_anyones(path: &Path, most: u64) -> io::Result<Option<Vec<u8>>> {
    read_of(path, most, |_| true)
}

#[cfg(unix)]
fn is_own(found: &fs::Metadata) -> bool {
    std::os::unix::fs::MetadataExt::uid(found) == rustix::process::geteuid().as_raw()
}

#[cfg(not(unix))]
fn is_own(_: &fs::Metadata) -> bool {
    true
}

fn read_of(
    path: &Path,
    most: u64,
    is_right: impl Fn(&fs::Metadata) -> bool,
) -> io::Result<Option<Vec<u8>>> {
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
        return Err(refused());
    }
    let file = match options.open(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        file => file?,
    };
    let found = file.metadata()?;
    if !found.is_file() || !is_right(&found) || found.len() > most {
        return Err(refused());
    }
    let mut bytes = Vec::new();
    file.take(most + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > most { Err(refused()) } else { Ok(Some(bytes)) }
}

/// The whole of it at once, readable by this user alone; what is there and
/// isn't a file is left as it is.
pub(crate) fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let folder = path.parent().ok_or_else(refused)?;
    fs::create_dir_all(folder)?;
    if fs::symlink_metadata(path).is_ok_and(|found| !found.is_file()) {
        return Err(refused());
    }
    // Made for its owner alone, and it takes the old one's place.
    let mut new = tempfile::NamedTempFile::new_in(folder)?;
    new.write_all(bytes)?;
    new.persist(path).map_err(|error| error.error)?;
    Ok(())
}

/// Moves a file away that can't be read, beside it: the next one written
/// would take its place, with whatever a person had in it.
pub(crate) fn set_aside(path: &Path, now: &ZonedDateTime) -> io::Result<PathBuf> {
    let stem = path.file_stem().and_then(|name| name.to_str()).ok_or_else(refused)?;
    let end = path.extension().and_then(|end| end.to_str()).unwrap_or("old");
    let at = now.strftime("%Y-%m-%d-%H%M%S");
    // Nobody sets aside a hundred within a second.
    for number in 1..=100 {
        let number = if number == 1 { String::new() } else { format!("-{number}") };
        let aside = path.with_file_name(format!("{stem}.unreadable-{at}{number}.{end}"));
        if fs::symlink_metadata(&aside).is_err() {
            fs::rename(path, &aside)?;
            return Ok(aside);
        }
    }
    Err(io::Error::from(io::ErrorKind::AlreadyExists))
}

fn refused() -> io::Error {
    io::Error::from(io::ErrorKind::PermissionDenied)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_written_whole_and_read_again() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a/b.json");
        assert!(read(&path, 10).unwrap().is_none());
        write(&path, b"one").unwrap();
        write(&path, b"two and").unwrap();
        assert_eq!(read(&path, 10).unwrap().unwrap(), b"two and");
        assert!(read(&path, 6).is_err());
        assert!(read(folder.path(), 10).is_err());
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);

        let now: ZonedDateTime = "2026-09-27T14:30:05[UTC]".parse().unwrap();
        let aside = set_aside(&path, &now).unwrap();
        assert!(aside.ends_with("b.unreadable-2026-09-27-143005.json") && !path.exists());
        write(&path, b"again").unwrap();
        let aside = set_aside(&path, &now).unwrap();
        assert!(aside.ends_with("b.unreadable-2026-09-27-143005-2.json"));
    }

    #[cfg(unix)]
    #[test]
    fn it_is_this_users_alone_and_never_reached_through_a_link() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.json");
        fs::write(&path, "wide").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        write(&path, b"narrow").unwrap();
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        let link = folder.path().join("link.json");
        symlink(&path, &link).unwrap();
        assert!(read(&link, 10).is_err() && write(&link, b"other").is_err());
        assert_eq!(fs::read(&path).unwrap(), b"narrow");
    }
}
