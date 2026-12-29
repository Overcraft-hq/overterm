//! Whether something was deleted, or is only out of reach.

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

/// Whether `path` was deleted: the disk that it was on is there, and it isn't.
///
/// What Overterm keeps for a checkout goes with it. One on a disk that nobody has
/// plugged in is there again with the disk, however long that takes. And a disk that is
/// there may be another by the same name: every stick from the shop is "Untitled", and
/// `E:` is the one that was plugged in first. So only what was on a disk that stays in
/// this computer is ever deleted. Where it can't be told (no right to look, a link that
/// leads nowhere, a path that begins nowhere), it isn't.
pub fn is_deleted(path: &Path) -> bool {
    is_deleted_where(path, is_disks, stays)
}

/// `stays`: whether a folder that is there is on a disk that stays.
fn is_deleted_where(
    path: &Path,
    is_disks: impl Fn(&Path) -> bool,
    stays: impl Fn(&Path) -> bool,
) -> bool {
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
            Err(error) => {
                let is_gone = error.kind() == io::ErrorKind::NotFound && !is_disks(&at);
                return is_gone && at.parent().is_some_and(&stays);
            }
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

/// The system's own disk, though it was started from one outside, or one that is built
/// in and that nobody takes out.
#[cfg(target_os = "macos")]
#[allow(unsafe_code, reason = "macOS says what kind of disk it is by address")]
fn stays(folder: &Path) -> bool {
    use std::ffi::{CStr, c_void};
    use std::ptr;

    use objc2_core_foundation::{
        CFBoolean, CFRetained, CFString, CFURL, kCFURLVolumeIsEjectableKey,
        kCFURLVolumeIsInternalKey, kCFURLVolumeIsRemovableKey,
    };

    let Ok(found) = rustix::fs::statfs(folder) else { return false };
    // SAFETY: the system ends the name with a zero, inside its field.
    let place = unsafe { CStr::from_ptr(found.f_mntonname.as_ptr()) };
    if matches!(place.to_bytes(), b"/" | b"/System/Volumes/Data") {
        return true;
    }
    let place = Path::new(std::ffi::OsStr::new(place.to_str().unwrap_or_default()));
    let Some(place) = CFURL::from_directory_path(place) else { return false };
    let says = |key: Option<&CFString>| {
        let mut value: *const CFBoolean = ptr::null();
        let into = (&raw mut value).cast::<c_void>();
        // SAFETY: the key is one of a boolean's, which is written there as ours to let
        // go; nobody asks why it failed.
        let is_said = unsafe { place.resource_property_for_key(key, into, ptr::null_mut()) };
        let value = ptr::NonNull::new(value.cast_mut()).filter(|_| is_said)?;
        // SAFETY: as above.
        Some(unsafe { CFRetained::from_raw(value) }.as_bool())
    };
    // SAFETY: the system's own names, there since macOS 10.6.
    let (internal, removable, ejectable) = unsafe {
        (kCFURLVolumeIsInternalKey, kCFURLVolumeIsRemovableKey, kCFURLVolumeIsEjectableKey)
    };
    says(internal) == Some(true) && says(removable) == Some(false) && says(ejectable) == Some(false)
}

/// The system's own disk, its `/tmp` in memory, or a disk that it mounts whenever it starts.
#[cfg(all(unix, not(target_os = "macos")))]
fn stays(folder: &Path) -> bool {
    let Ok(folder) = folder.canonicalize() else { return false };
    let read = |file: &str| fs::read(file).unwrap_or_default();
    stays_by(&read("/proc/self/mountinfo"), &read("/etc/fstab"), &folder)
}

/// A line of `fstab` that names one very disk, and without which the system wouldn't
/// have started.
#[cfg(all(unix, not(target_os = "macos")))]
fn stays_by(mounts: &[u8], fstab: &[u8], folder: &Path) -> bool {
    let (mounts, fstab) = (String::from_utf8_lossy(mounts), String::from_utf8_lossy(fstab));
    let places = mounts.lines().filter_map(|line| {
        let (at, what) = line.split_once(" - ")?;
        Some((at.split(' ').nth(4)?, what.split(' ').next()?))
    });
    let holds = |it: &(&str, &str)| folder.starts_with(it.0.replace("\\040", " "));
    // Of two on one place the later lies on top.
    let Some((place, kind)) = places.filter(holds).max_by_key(|it| it.0.len()) else {
        return false;
    };
    // Many systems have `/tmp` in memory, which nobody takes out. Others in memory hold the
    // places of what comes and goes: `/run/user/1000/gvfs`.
    if place == "/" || (place, kind) == ("/tmp", "tmpfs") {
        return true;
    }
    fstab.lines().map(|line| line.split_whitespace().collect::<Vec<_>>()).any(|line| {
        let [disk, on, kind, options, ..] = line[..] else { return false };
        let is_one = ["UUID=", "PARTUUID=", "/dev/disk/by-uuid/", "/dev/mapper/"]
            .iter()
            .any(|name| disk.starts_with(name));
        let may_be_away = |option: &str| {
            let away = ["noauto", "nofail", "user", "users", "_netdev"];
            away.contains(&option) || option.starts_with("x-systemd.automount")
        };
        on == place && is_one && !kind.contains("fuse") && !options.split(',').any(may_be_away)
    })
}

/// A disk that is built in, as Windows knows it: no stick, no share, no disk in memory.
#[cfg(windows)]
#[allow(unsafe_code, reason = "Windows takes the disk's name by address")]
fn stays(folder: &Path) -> bool {
    use std::path::Prefix;

    use windows::Win32::Storage::FileSystem::GetDriveTypeW;
    use windows::core::HSTRING;

    /// `DRIVE_FIXED`.
    const FIXED: u32 = 3;
    let Some(Component::Prefix(disk)) = folder.components().next() else { return false };
    let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = disk.kind() else { return false };
    let top = HSTRING::from(format!("{}:\\", char::from(letter)));
    // SAFETY: a text that ends with a zero and outlives the call.
    unsafe { GetDriveTypeW(&top) == FIXED }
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
        fs::create_dir_all(disks.join("stick/r")).unwrap();
        fs::create_dir_all(root.join("home/r")).unwrap();
        fs::write(root.join("home/file"), "").unwrap();
        let is_deleted = |path: &str| {
            is_deleted_where(
                &root.join(path),
                |path| path.parent() == Some(disks.as_path()),
                |folder| !folder.starts_with(disks.join("stick")),
            )
        };
        for there in ["disks/work/r/shop", "home/r", "home/file"] {
            assert!(!is_deleted(there), "{there}");
        }
        for deleted in ["disks/work/r/shop-wt", "disks/work/q/x", "home/r/shop", "home/q/deep/er"] {
            assert!(is_deleted(deleted), "{deleted}");
        }
        // The last two: a stick by that name is there, and nobody knows whether it is that one.
        for away in ["disks/away", "disks/away/r/shop", "disks/stick/r/shop", "disks/stick/q"] {
            assert!(!is_deleted(away), "{away}");
        }
        for nowhere in ["", "overterm-none", "overterm-none/shop"] {
            assert!(!super::is_deleted(Path::new(nowhere)), "{nowhere}");
        }
    }

    #[test]
    fn the_systems_own_disk_stays() {
        #[cfg(unix)]
        assert!(stays(Path::new("/")));
        #[cfg(target_os = "macos")]
        assert!(stays(Path::new("/Users")) && !stays(Path::new("/dev")));
        #[cfg(windows)]
        assert!(stays(Path::new(&std::env::var("SystemRoot").unwrap())));
        assert!(!stays(&std::env::temp_dir().join("overterm-none")) || cfg!(windows));
        #[cfg(windows)]
        assert!(!stays(Path::new(r"\\overterm-none.invalid\share")) && !stays(Path::new(r"Q:\")));
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn a_disk_that_the_system_starts_with_stays() {
        let mounts = b"22 1 8:2 / / rw - ext4 /dev/sda2 rw\n\
            30 22 8:3 / /home rw - ext4 /dev/sda3 rw\n\
            31 22 8:17 / /srv/work rw - ext4 /dev/sdb1 rw\n\
            32 22 8:33 / /media/ali/My\\040disk rw - vfat /dev/sdc1 rw\n\
            33 22 0:50 / /srv/share rw - nfs4 nas:/r rw\n\
            34 22 0:51 / /tmp rw,nosuid shared:227 - tmpfs tmpfs rw\n\
            35 22 0:52 / /run/user/1000 rw - tmpfs tmpfs rw\n";
        let fstab = b"# made by the installer\n\
            UUID=1 / ext4 defaults 0 1\n\
            UUID=2 /home ext4 defaults 0 2\n\
            UUID=3 /srv/work ext4 defaults,nofail 0 2\n\
            nas:/r /srv/share nfs4 defaults 0 0\n";
        let stays = |folder: &str| stays_by(mounts, fstab, Path::new(folder));
        assert!(stays("/") && stays("/opt/r") && stays("/home/ali/r") && stays("/tmp/r"));
        for other in
            ["/srv/work/r", "/media/ali/My disk/r", "/srv/share/r", "/run/user/1000/gvfs/r"]
        {
            assert!(!stays(other), "{other}");
        }
        let stick =
            b"22 1 8:2 / / rw - ext4 /dev/sda2 rw\n34 22 8:33 / /tmp rw - vfat /dev/sdc1 rw\n";
        assert!(!stays_by(stick, fstab, Path::new("/tmp/r")));
        assert!(!stays_by(b"", fstab, Path::new("/home")), "nobody can tell");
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
            let is_deleted = |path: &str| is_deleted_where(Path::new(path), is_disks, |_| true);
            assert!(!is_deleted(&top), "{top}");
            for gone in ["shop", r"shop\deep\er"] {
                let gone = format!(r"{top}\{gone}");
                assert!(is_deleted(&gone), "{gone}");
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
        let is_deleted = |path: &Path| is_deleted_where(path, is_disks, |_| true);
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
