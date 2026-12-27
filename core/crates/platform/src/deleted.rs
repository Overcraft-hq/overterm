//! Whether something was deleted, or is only out of reach.

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

/// Whether `path` was deleted: the disk that it was on is there, and it isn't.
///
/// What Overterm keeps for a checkout goes with it. One on a disk that nobody has
/// plugged in is there again with the disk, however long that takes. Where it can't be
/// told (no right to look, a link that leads nowhere, a path that begins nowhere), it
/// isn't.
pub fn is_deleted(path: &Path) -> bool {
    is_deleted_where(path, is_disks)
}

fn is_deleted_where(path: &Path, is_disks: impl Fn(&Path) -> bool) -> bool {
    if !path.is_absolute() {
        return false;
    }
    let mut at = PathBuf::new();
    // From the top down: what isn't there first says why.
    for part in path.components().filter(|part| *part != Component::CurDir) {
        at.push(part);
        // `C:` is the folder that this program stands in on that disk, and `\\?\C:` the
        // disk itself, which can't be looked at as a folder. What comes next is its top.
        if matches!(part, Component::Prefix(_)) {
            continue;
        }
        match fs::symlink_metadata(&at) {
            // Such a link may lead to a disk that isn't there.
            Ok(found) if found.is_symlink() && fs::metadata(&at).is_err() => return false,
            Ok(_) => {}
            Err(error) => return error.kind() == io::ErrorKind::NotFound && !is_disks(&at),
        }
    }
    false
}

/// Whether a disk has its folder here, which is gone with it.
#[cfg(target_os = "macos")]
fn is_disks(path: &Path) -> bool {
    path.parent() == Some(Path::new("/Volumes"))
}

/// `/media/ali/disk`, `/run/media/ali/disk`, `/mnt/disk`; also the person's folder,
/// which is made with his first disk.
#[cfg(all(unix, not(target_os = "macos")))]
fn is_disks(path: &Path) -> bool {
    let is_two_below = |top: &str| {
        path.strip_prefix(top).is_ok_and(|rest| matches!(rest.components().count(), 1 | 2))
    };
    path.parent() == Some(Path::new("/mnt")) || is_two_below("/media") || is_two_below("/run/media")
}

/// `D:`, `\\server\share`.
#[cfg(windows)]
fn is_disks(path: &Path) -> bool {
    path.components().all(|part| matches!(part, Component::Prefix(_) | Component::RootDir))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_is_deleted_only_when_its_disk_is_there() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().canonicalize().unwrap();
        let disks = root.join("disks");
        fs::create_dir_all(disks.join("work/r/shop")).unwrap();
        fs::create_dir_all(root.join("home/r")).unwrap();
        fs::write(root.join("home/file"), "").unwrap();
        let is_deleted = |path: &str| {
            is_deleted_where(&root.join(path), |path| path.parent() == Some(disks.as_path()))
        };
        for there in ["disks/work/r/shop", "home/r", "home/file"] {
            assert!(!is_deleted(there), "{there}");
        }
        for deleted in ["disks/work/r/shop-wt", "disks/work/q/x", "home/r/shop", "home/q/deep/er"] {
            assert!(is_deleted(deleted), "{deleted}");
        }
        for away in ["disks/away", "disks/away/r/shop"] {
            assert!(!is_deleted(away), "{away}");
        }
        for nowhere in ["", "overterm-none", "overterm-none/shop"] {
            assert!(!super::is_deleted(Path::new(nowhere)), "{nowhere}");
        }
    }

    /// As git says it, as a person does, and as the system does when it is asked where
    /// something is.
    #[cfg(windows)]
    #[test]
    fn a_path_may_be_written_in_any_way() {
        let folder = tempfile::tempdir().unwrap();
        let plain = folder.path().to_str().unwrap().to_owned();
        let whole = folder.path().canonicalize().unwrap().to_str().unwrap().to_owned();
        assert!(whole.starts_with(r"\\?\"), "{whole}");
        for top in [plain.replace('\\', "/"), plain, whole] {
            assert!(!is_deleted(Path::new(&top)), "{top}");
            for gone in ["shop", r"shop\deep\er"] {
                let gone = format!(r"{top}\{gone}");
                assert!(is_deleted(Path::new(&gone)), "{gone}");
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_link_may_lead_to_a_disk_that_isnt_there() {
        use std::os::unix::fs::symlink;
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().canonicalize().unwrap();
        fs::create_dir(root.join("there")).unwrap();
        symlink(root.join("there"), root.join("work")).unwrap();
        symlink(root.join("away"), root.join("lost")).unwrap();
        assert!(is_deleted(&root.join("work/shop")));
        assert!(!is_deleted(&root.join("lost")) && !is_deleted(&root.join("lost/shop")));
    }

    #[test]
    fn this_systems_disks_are_known() {
        #[cfg(target_os = "macos")]
        let away = ["/Volumes/overterm-none", "/Volumes/overterm-none/r/shop"];
        #[cfg(all(unix, not(target_os = "macos")))]
        let away = ["/mnt/overterm-none/shop", "/media/overterm-none/disk/shop"];
        // A letter that no computer of ours has, and a server that there can't be.
        #[cfg(windows)]
        let away = [
            r"Q:\r\shop",
            "Q:/r/shop",
            r"\\?\Q:\r\shop",
            r"\\overterm-none.invalid\share\shop",
            r"\\?\UNC\overterm-none.invalid\share\shop",
        ];
        for path in away {
            assert!(!is_deleted(Path::new(path)), "{path}");
        }
    }
}
