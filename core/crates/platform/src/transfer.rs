//! A file or a folder moved or copied to where there is nothing. What is there is
//! never replaced, though it came a moment before: the system is asked to do both in
//! one, not whether the place is free.
//!
//! Nothing here deletes. A copy that ends half way stays as it is, and the error says
//! so.

use std::fs::{self, File, FileType};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Debug, thiserror::Error)]
pub enum TransferError {
    /// Nothing was done.
    #[error("something is there already")]
    Taken,
    /// Nothing was done.
    #[error("a folder can't go into itself")]
    IntoItself,
    /// Nothing was done.
    #[error(transparent)]
    Failed(io::Error),
    /// What was copied until then is there.
    #[error("only some of it was copied: {0}")]
    Partly(io::Error),
    /// What was copied until then is there.
    #[error("only some of it was copied: it was stopped")]
    Stopped,
}

impl From<io::Error> for TransferError {
    fn from(error: io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::AlreadyExists => Self::Taken,
            _ => Self::Failed(error),
        }
    }
}

impl TransferError {
    /// Of something in a folder whose copy was begun.
    fn within(self) -> Self {
        match self {
            Self::Taken => Self::Partly(io::ErrorKind::AlreadyExists.into()),
            Self::Failed(error) => Self::Partly(error),
            other => other,
        }
    }
}

/// `from` is at `to` afterwards; a link itself, not what it leads to. Another disk's
/// folder is refused: [`io::ErrorKind::CrossesDevices`].
pub fn move_to(from: &Path, to: &Path) -> Result<(), TransferError> {
    if goes_into_itself(from, to)? {
        return Err(TransferError::IntoItself);
    }
    Ok(rename_new(from, to)?)
}

/// The same at `to` as at `from`: a folder with everything in it, links as links.
/// Sockets and pipes hold nothing and are left out. It ends at the next file once
/// `stop` is set.
pub fn copy_to(from: &Path, to: &Path, stop: &AtomicBool) -> Result<(), TransferError> {
    let found = fs::symlink_metadata(from)?;
    if !found.is_dir() {
        return copy_one(from, to, found.file_type());
    }
    if goes_into_itself(from, to)? {
        return Err(TransferError::IntoItself);
    }
    fs::create_dir(to)?;
    let whole = copy_within(from, to, stop);
    // Last, as nothing could be put into a folder that nobody may write to.
    whole.and_then(|folders| {
        let kept = folders.iter().rev().try_for_each(|(from, to)| {
            fs::set_permissions(to, fs::symlink_metadata(from)?.permissions())
        });
        kept.map_err(TransferError::Partly)
    })
}

type Pair = (PathBuf, PathBuf);

/// What is in `from` into `to`, which was made for it. The folders of it, each after
/// the one that it is in.
fn copy_within(from: &Path, to: &Path, stop: &AtomicBool) -> Result<Vec<Pair>, TransferError> {
    let mut folders = vec![(from.to_owned(), to.to_owned())];
    let mut at = 0;
    while let Some((from, to)) = folders.get(at).cloned() {
        at += 1;
        for entry in fs::read_dir(from).map_err(TransferError::Partly)? {
            if stop.load(Ordering::Relaxed) {
                return Err(TransferError::Stopped);
            }
            let entry = entry.map_err(TransferError::Partly)?;
            let kind = entry.file_type().map_err(TransferError::Partly)?;
            let (from, to) = (entry.path(), to.join(entry.file_name()));
            if kind.is_dir() {
                fs::create_dir(&to).map_err(TransferError::Partly)?;
                folders.push((from, to));
            } else if kind.is_file() || kind.is_symlink() {
                copy_one(&from, &to, kind).map_err(TransferError::within)?;
            }
        }
    }
    Ok(folders)
}

/// A file, or a link.
fn copy_one(from: &Path, to: &Path, kind: FileType) -> Result<(), TransferError> {
    if kind.is_symlink() {
        return Ok(link(from, to)?);
    }
    if !kind.is_file() {
        return Err(TransferError::Failed(io::Error::other("it is no file")));
    }
    let file = File::open(from)?;
    #[cfg(target_os = "macos")]
    {
        use rustix::fs::{CWD, CloneFlags, fclonefileat};
        // It would go through a broken link, and make what that leads to.
        if to.is_symlink() {
            return Err(TransferError::Taken);
        }
        // At once, whatever its size, where the disk can.
        match fclonefileat(&file, CWD, to, CloneFlags::empty()) {
            Ok(()) => return Ok(()),
            Err(rustix::io::Errno::EXIST) => return Err(TransferError::Taken),
            Err(_) => {}
        }
    }
    // The place is taken first: `fs::copy` writes over what it finds.
    if let Err(error) = File::create_new(to) {
        // Windows says of a folder that nobody may write to it, not that it is there.
        let is_there = fs::symlink_metadata(to).is_ok();
        return Err(if is_there { TransferError::Taken } else { error.into() });
    }
    fs::copy(from, to).map_err(TransferError::Partly)?;
    drop(file);
    Ok(())
}

#[cfg(unix)]
fn link(from: &Path, to: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(fs::read_link(from)?, to)
}

#[cfg(windows)]
fn link(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::windows::fs::{symlink_dir, symlink_file};
    let leads_to = fs::read_link(from)?;
    let is_folder = fs::metadata(from).is_ok_and(|it| it.is_dir());
    if is_folder { symlink_dir(leads_to, to) } else { symlink_file(leads_to, to) }
}

/// By where both really are: the folder that something goes into may be a link.
fn goes_into_itself(from: &Path, to: &Path) -> io::Result<bool> {
    if !fs::symlink_metadata(from)?.is_dir() {
        return Ok(false);
    }
    let into = to.parent().ok_or(io::ErrorKind::InvalidInput)?.canonicalize()?;
    Ok(into.starts_with(from.canonicalize()?))
}

/// Another name for `from`, on the same disk.
#[cfg(unix)]
pub(crate) fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    use rustix::io::Errno;
    let error = match renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE) {
        Ok(()) => return Ok(()),
        Err(error) => error,
    };
    // Some file systems (a network's) don't know how: asked before then.
    if ![Errno::INVAL, Errno::NOSYS, Errno::OPNOTSUPP, Errno::NOTSUP].contains(&error) {
        return Err(error.into());
    }
    if fs::symlink_metadata(to).is_ok() {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    fs::rename(from, to)
}

#[cfg(windows)]
pub(crate) use crate::win32::rename_new;

#[cfg(test)]
mod tests {
    use super::*;

    /// Everything at and below a folder, by its name, with what a file holds.
    fn all(top: &Path) -> Vec<(String, Option<String>)> {
        let mut found = Vec::new();
        let mut folders = vec![top.to_owned()];
        while let Some(folder) = folders.pop() {
            for entry in fs::read_dir(&folder).unwrap().map(Result::unwrap) {
                let path = entry.path();
                let name = path.strip_prefix(top).unwrap().components();
                let name: Vec<_> = name.map(|it| it.as_os_str().to_string_lossy()).collect();
                let kind = entry.file_type().unwrap();
                found.push((
                    name.join("/"),
                    kind.is_file().then(|| fs::read_to_string(&path).unwrap()),
                ));
                if kind.is_dir() {
                    folders.push(path);
                }
            }
        }
        found.sort();
        found
    }

    fn desk() -> (tempfile::TempDir, PathBuf) {
        let folder = tempfile::tempdir().unwrap();
        let top = folder.path().to_owned();
        fs::create_dir_all(top.join("a/deep/empty")).unwrap();
        fs::create_dir(top.join("b")).unwrap();
        fs::write(top.join("a/one"), "1").unwrap();
        fs::write(top.join("a/deep/two"), "2").unwrap();
        fs::write(top.join("b/one"), "other").unwrap();
        (folder, top)
    }

    fn copy(from: &Path, to: &Path) -> Result<(), TransferError> {
        copy_to(from, to, &AtomicBool::new(false))
    }

    #[test]
    fn a_file_and_a_folder_move() {
        let (_folder, top) = desk();
        move_to(&top.join("a/one"), &top.join("b/two")).unwrap();
        assert_eq!(fs::read_to_string(top.join("b/two")).unwrap(), "1");
        assert!(!top.join("a/one").exists());
        move_to(&top.join("a"), &top.join("b/a")).unwrap();
        assert_eq!(fs::read_to_string(top.join("b/a/deep/two")).unwrap(), "2");
        assert!(!top.join("a").exists());
    }

    #[test]
    fn a_copy_is_the_same() {
        let (_folder, top) = desk();
        copy(&top.join("a"), &top.join("c")).unwrap();
        assert_eq!(all(&top.join("a")), all(&top.join("c")));
        copy(&top.join("a/one"), &top.join("one")).unwrap();
        assert_eq!(fs::read_to_string(top.join("one")).unwrap(), "1");
        // Its own, not the same one once more.
        fs::write(top.join("one"), "changed").unwrap();
        assert_eq!(fs::read_to_string(top.join("a/one")).unwrap(), "1");
    }

    #[test]
    fn nothing_takes_anothers_place() {
        let (_folder, top) = desk();
        let before = all(&top);
        for (from, to) in [("a/one", "b/one"), ("a/one", "b"), ("a", "b"), ("a", "b/one")] {
            let (from, to) = (top.join(from), top.join(to));
            assert!(matches!(move_to(&from, &to), Err(TransferError::Taken)), "{from:?}");
            assert!(matches!(copy(&from, &to), Err(TransferError::Taken)), "{from:?}");
        }
        assert_eq!(all(&top), before);
    }

    #[test]
    fn a_folder_goes_nowhere_into_itself() {
        let (_folder, top) = desk();
        let before = all(&top);
        for to in ["a/a", "a/deep/a"] {
            let (from, to) = (top.join("a"), top.join(to));
            assert!(matches!(move_to(&from, &to), Err(TransferError::IntoItself)), "{to:?}");
            assert!(matches!(copy(&from, &to), Err(TransferError::IntoItself)), "{to:?}");
        }
        assert_eq!(all(&top), before);
    }

    #[test]
    fn what_isnt_there_goes_nowhere() {
        let (_folder, top) = desk();
        for (from, to) in [("none", "c"), ("a/one", "none/one")] {
            let (from, to) = (top.join(from), top.join(to));
            assert!(matches!(move_to(&from, &to), Err(TransferError::Failed(_))), "{from:?}");
            assert!(matches!(copy(&from, &to), Err(TransferError::Failed(_))), "{from:?}");
        }
    }

    #[test]
    fn a_stopped_copy_ends() {
        let (_folder, top) = desk();
        let stopped = copy_to(&top.join("a"), &top.join("c"), &AtomicBool::new(true));
        assert!(matches!(stopped, Err(TransferError::Stopped)));
        assert_eq!(all(&top.join("c")), []);
    }

    #[cfg(unix)]
    #[test]
    fn links_stay_links_and_who_may_do_what_stays() {
        use std::os::unix::fs::{PermissionsExt as _, symlink};
        let (_folder, top) = desk();
        let mode = |path: &Path| fs::symlink_metadata(path).unwrap().permissions().mode() & 0o777;
        let allow = |path: &Path, mode| {
            fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
        };
        symlink("one", top.join("a/link")).unwrap();
        symlink("nowhere", top.join("a/broken")).unwrap();
        symlink("..", top.join("a/deep/up")).unwrap();
        let _socket = std::os::unix::net::UnixListener::bind(top.join("a/socket")).unwrap();
        allow(&top.join("a/one"), 0o755);
        allow(&top.join("a/deep"), 0o555);
        copy(&top.join("a"), &top.join("c")).unwrap();
        for (link, leads_to) in [("link", "one"), ("broken", "nowhere"), ("deep/up", "..")] {
            assert_eq!(fs::read_link(top.join("c").join(link)).unwrap(), Path::new(leads_to));
        }
        assert_eq!((mode(&top.join("c/one")), mode(&top.join("c/deep"))), (0o755, 0o555));
        assert!(!top.join("c/socket").exists());
        // So that they can be deleted.
        allow(&top.join("a/deep"), 0o755);
        allow(&top.join("c/deep"), 0o755);

        // Itself, not what it leads to; and a broken one's place is taken too.
        copy(&top.join("a/link"), &top.join("a/other")).unwrap();
        assert_eq!(fs::read_link(top.join("a/other")).unwrap(), Path::new("one"));
        move_to(&top.join("a/link"), &top.join("link")).unwrap();
        assert_eq!(fs::read_link(top.join("link")).unwrap(), Path::new("one"));
        let onto_a_broken_one = copy(&top.join("a/one"), &top.join("a/broken"));
        assert!(matches!(onto_a_broken_one, Err(TransferError::Taken)));
        assert!(!top.join("a/nowhere").exists());

        // Into itself by another way.
        symlink("a/deep", top.join("inside")).unwrap();
        for done in [move_to, copy] {
            let into = done(&top.join("a"), &top.join("inside/a"));
            assert!(matches!(into, Err(TransferError::IntoItself)));
        }
    }
}
