//! What is this user's alone: folders and files made so, and whether anything is.

#[cfg_attr(unix, path = "private/unix.rs")]
#[cfg_attr(windows, path = "private/windows.rs")]
mod system;

#[cfg(windows)]
pub(crate) use system::{Descriptor, nobody_else_may};

use std::io;
use std::path::Path;

/// Makes `path` and what is missing above it, each for this user alone,
/// whatever others may do in the folder it is made in.
pub(crate) fn make(path: &Path) -> io::Result<()> {
    system::make(path)
}

/// Makes a file that isn't there yet, for this user alone whatever its folder hands down,
/// and that nobody else can open until this handle is closed. Elsewhere a file is made with
/// its rights (`mode`).
#[cfg(windows)]
pub(crate) fn create_file(
    path: &Path,
    attributes: windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES,
) -> io::Result<std::fs::File> {
    system::create_file(path, attributes)
}

/// An error unless `path` is a folder and no link, this user's, and nobody
/// else may do anything with it. Somebody who may change the folder above may
/// have laid it there.
pub(crate) fn check(path: &Path) -> io::Result<()> {
    let found = system::look(path)?;
    if found.is_folder && found.is_ours_alone {
        return Ok(());
    }
    Err(io::Error::new(
        io::ErrorKind::PermissionDenied,
        format!("{} is not this user's own private folder", path.display()),
    ))
}

/// Whether what is at `path`, a file, a socket or a folder, is this user's and
/// nobody else may do anything with it. Asked of itself: a link never is, whatever
/// it leads to.
///
/// For what another program made, before it is trusted with anything. The system
/// and its administrators don't count: they get at everything anyhow.
pub fn is_ours_alone(path: &Path) -> io::Result<bool> {
    Ok(system::look(path)?.is_ours_alone)
}

/// What is said of one thing, all of it asked of the same one.
struct Found {
    is_folder: bool,
    is_ours_alone: bool,
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn what_is_made_in_a_private_folder_is_ours_alone_and_a_link_never() {
        let desk = tempfile::tempdir().unwrap();
        let folder = desk.path().join("folder");
        make(&folder).unwrap();
        assert!(is_ours_alone(&folder).unwrap());
        assert!(check(&folder).is_ok());
        assert_eq!(
            is_ours_alone(&folder.join("gone")).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );

        let file = folder.join("file");
        fs::write(&file, "").unwrap();
        close_to_others(&file);
        assert!(is_ours_alone(&file).unwrap());
        assert_eq!(check(&file).unwrap_err().kind(), io::ErrorKind::PermissionDenied, "no folder");
        open_to_others(&file);
        assert!(!is_ours_alone(&file).unwrap());
    }

    /// On Windows it takes over the folder's rights.
    fn close_to_others(file: &Path) {
        #[cfg(unix)]
        fs::set_permissions(file, std::os::unix::fs::PermissionsExt::from_mode(0o600)).unwrap();
        #[cfg(windows)]
        let _ = file;
    }

    /// As little as may be given.
    fn open_to_others(file: &Path) {
        #[cfg(unix)]
        fs::set_permissions(file, std::os::unix::fs::PermissionsExt::from_mode(0o601)).unwrap();
        #[cfg(windows)]
        {
            let mut icacls = std::process::Command::new("icacls");
            let given = icacls.arg(file).args(["/grant", "*S-1-1-0:(RA)"]).output().unwrap();
            assert!(given.status.success(), "{given:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_socket_and_a_link_are_looked_at_themselves() {
        use std::os::unix::fs::{PermissionsExt, symlink};

        let desk = tempfile::tempdir().unwrap();
        let socket = desk.path().join("socket");
        let _listens = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        for (mode, is_ours) in [(0o700, true), (0o770, false), (0o702, false)] {
            fs::set_permissions(&socket, PermissionsExt::from_mode(mode)).unwrap();
            assert_eq!(is_ours_alone(&socket).unwrap(), is_ours, "{mode:o}");
        }
        fs::set_permissions(&socket, PermissionsExt::from_mode(0o700)).unwrap();
        let link = desk.path().join("link");
        symlink(&socket, &link).unwrap();
        assert!(!is_ours_alone(&link).unwrap());
    }
}
