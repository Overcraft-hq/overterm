//! The files that Disk keeps: small, this user's alone, whole or not there.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::Path;

use jiff::Timestamp;
use serde_json::Value;

/// No file of Disk's own is as large.
const MOST: u64 = 32 << 20;

/// What a file of this user's holds, that isn't a link. `None`: there is none,
/// or none that can be read.
fn read(path: &Path) -> io::Result<Vec<u8>> {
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
    if fs::symlink_metadata(path)?.is_symlink() {
        return Err(refused());
    }
    let file = options.open(path)?;
    let found = file.metadata()?;
    #[cfg(unix)]
    let is_own = std::os::unix::fs::MetadataExt::uid(&found) == rustix::process::geteuid().as_raw();
    #[cfg(not(unix))]
    let is_own = true;
    if !found.is_file() || !is_own || found.len() > MOST {
        return Err(refused());
    }
    let mut bytes = Vec::new();
    file.take(MOST).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// The list in a file; empty where there is none, or what is there is something
/// else. What Disk keeps can be measured again.
pub(crate) fn list<T>(path: &Path, one: impl Fn(&Value) -> Option<T>) -> Vec<T> {
    let json: Option<Value> = read(path).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok());
    let list = json.as_ref().and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    list.iter().filter_map(one).collect()
}

/// The whole of it at once, readable by this user alone; what is there and
/// isn't a file is left as it is.
pub(crate) fn write(path: &Path, list: Vec<Value>) -> io::Result<()> {
    let folder = path.parent().ok_or_else(refused)?;
    fs::create_dir_all(folder)?;
    if fs::symlink_metadata(path).is_ok_and(|found| !found.is_file()) {
        return Err(refused());
    }
    // Made for its owner alone, and it takes the old one's place.
    let mut new = tempfile::NamedTempFile::new_in(folder)?;
    new.write_all(Value::Array(list).to_string().as_bytes())?;
    new.persist(path).map_err(|error| error.error)?;
    Ok(())
}

/// The file goes, if there is one.
pub(crate) fn remove(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// In whole seconds, as `2026-12-01T10:00:00Z`.
pub(crate) fn time(at: Timestamp) -> Value {
    Timestamp::from_second(at.as_second()).unwrap_or(at).to_string().into()
}

pub(crate) fn time_of(value: &Value) -> Option<Timestamp> {
    value.as_str()?.parse().ok()
}

fn refused() -> io::Error {
    io::Error::from(io::ErrorKind::PermissionDenied)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn numbers(path: &Path) -> Vec<u64> {
        list(path, Value::as_u64)
    }

    #[test]
    fn a_list_is_written_whole_and_read_again() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a/b.json");
        assert!(numbers(&path).is_empty());
        write(&path, vec![1.into(), 2.into()]).unwrap();
        write(&path, vec![3.into(), "x".into()]).unwrap();
        assert_eq!(numbers(&path), [3]);
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
        fs::write(&path, "{").unwrap();
        assert!(numbers(&path).is_empty());
        remove(&path).unwrap();
        remove(&path).unwrap();
        assert!(write(folder.path(), vec![]).is_err() && folder.path().is_dir());
    }

    #[cfg(unix)]
    #[test]
    fn it_is_this_users_alone_and_never_reached_through_a_link() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.json");
        write(&path, vec![1.into()]).unwrap();
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        let link = folder.path().join("link.json");
        symlink(&path, &link).unwrap();
        assert!(numbers(&link).is_empty() && write(&link, vec![2.into()]).is_err());
        assert_eq!(numbers(&path), [1]);
    }

    #[test]
    fn a_time_is_whole_seconds() {
        let at: Timestamp = "2026-12-01T10:00:00.25Z".parse().unwrap();
        assert_eq!(time(at), "2026-12-01T10:00:00Z");
        assert_eq!(time_of(&time(at)).unwrap().as_second(), at.as_second());
    }
}
