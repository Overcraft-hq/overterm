use std::path::{Path, PathBuf};

use objc2_foundation::{NSFileManager, NSURL};

use super::TrashError;

pub(super) fn put(path: &Path) -> Result<PathBuf, TrashError> {
    let failed = |why: String| TrashError::Failed { path: path.to_owned(), why };
    let url = NSURL::from_file_path(path)
        .ok_or_else(|| failed("its name isn't one macOS can be told".to_owned()))?;
    let mut landed = None;
    NSFileManager::defaultManager()
        .trashItemAtURL_resultingItemURL_error(&url, Some(&mut landed))
        .map_err(|error| failed(error.localizedDescription().to_string()))?;
    landed
        .and_then(|landed| landed.to_file_path())
        .ok_or_else(|| failed("the Trash didn't say where it went".to_owned()))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::process::Command;

    use super::*;

    /// A disk of the test's own, not shown in the Finder: what goes to the
    /// trash there stays there, and the person's is never touched.
    struct Disk {
        folder: tempfile::TempDir,
    }

    impl Disk {
        fn new() -> Self {
            let folder = tempfile::tempdir().unwrap();
            let image = folder.path().join("disk.sparseimage");
            let mount = folder.path().join("mount");
            let run = |arguments: &[&str]| {
                let done = Command::new("/usr/bin/hdiutil").args(arguments).output().unwrap();
                assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
            };
            let (image, mount) = (image.to_str().unwrap(), mount.to_str().unwrap());
            run(&[
                "create", "-quiet", "-size", "20m", "-fs", "HFS+", "-type", "SPARSE", "-volname",
                "ot", image,
            ]);
            run(&[
                "attach",
                "-quiet",
                "-nobrowse",
                "-noautofsck",
                "-owners",
                "on",
                "-mountpoint",
                mount,
                image,
            ]);
            Self { folder }
        }

        fn mount(&self) -> PathBuf {
            self.folder.path().join("mount").canonicalize().unwrap()
        }
    }

    impl Drop for Disk {
        fn drop(&mut self) {
            let mount = self.folder.path().join("mount");
            let _ = Command::new("/usr/bin/hdiutil")
                .args(["detach", "-quiet", "-force"])
                .arg(mount)
                .status();
        }
    }

    #[test]
    #[ignore = "makes and mounts a disk image: cargo test -p overterm-platform -- --ignored"]
    fn what_is_deleted_lands_in_its_own_disks_trash() {
        let disk = Disk::new();
        let mount = disk.mount();
        let (file, target) = (mount.join("çöp 1.txt"), mount.join("kept.txt"));
        fs::write(&target, "kept").unwrap();
        fs::write(&file, "text").unwrap();
        let landed = super::super::Trash::system().put(&file).unwrap();
        assert!(landed.starts_with(mount.join(".Trashes")), "{landed:?}");
        assert!(!file.exists());
        assert_eq!(fs::read_to_string(&landed).unwrap(), "text");

        let link = mount.join("link");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let landed = super::super::Trash::system().put(&link).unwrap();
        assert!(fs::symlink_metadata(&landed).unwrap().is_symlink());
        assert!(target.exists(), "a link goes, not what it points at");
    }
}
