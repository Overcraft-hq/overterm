//! The freedesktop.org Trash specification 1.0:
//! <https://specifications.freedesktop.org/trash-spec/latest/>.
//!
//! A trash is a folder with `files`, what was deleted, and `info`, a small
//! file for each that says where it was and when it went. The person's is in
//! `$XDG_DATA_HOME/Trash`; every other disk has its own at its top, so that
//! deleting never copies: `.Trash/<user>` where an administrator made a
//! `.Trash` for all, else `.Trash-<user>`.
//!
//! The specification's `directorysizes`, a cache of folders' sizes, isn't
//! written: who reads it measures what isn't in it.

use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use rustix::process::getuid;

use super::TrashError;

#[cfg(target_os = "linux")]
pub(super) fn put(path: &Path) -> Result<PathBuf, TrashError> {
    let home = std::env::home_dir().filter(|home| home.is_absolute());
    let data =
        std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|data| data.is_absolute());
    let data = data.or_else(|| home.map(|home| home.join(".local/share"))).ok_or_else(|| {
        TrashError::NoTrash {
            path: path.to_owned(),
            source: io::Error::other("there is no home folder"),
        }
    })?;
    put_in(path, &data.join("Trash"), top_of)
}

/// One trash, and what the paths in its `info` are relative to: a disk's own
/// has to say them so, for the disk may be elsewhere tomorrow.
struct Can {
    folder: PathBuf,
    top: Option<PathBuf>,
}

/// `path` is settled: no link above it. `top_of` finds the top of the disk a
/// folder is on.
fn put_in(
    path: &Path,
    home: &Path,
    top_of: impl Fn(&Path) -> io::Result<PathBuf>,
) -> Result<PathBuf, TrashError> {
    let failed =
        |error: io::Error| TrashError::Failed { path: path.to_owned(), why: error.to_string() };
    let refused = |why| TrashError::Refused { path: path.to_owned(), why };
    let parent = path.parent().ok_or_else(|| refused("it has no folder"))?;
    let facts = fs::symlink_metadata(path).map_err(failed)?;
    let disk = fs::symlink_metadata(parent).map_err(failed)?.dev();
    if facts.is_dir() && facts.dev() != disk {
        return Err(refused("a disk is mounted there"));
    }
    let home_can = Can { folder: home.to_owned(), top: None };
    prepare(&home_can.folder).map_err(failed)?;
    let home = home_can.folder.canonicalize().map_err(failed)?;
    if home.starts_with(path) || path.starts_with(&home) {
        return Err(refused("it is the trash, or in it"));
    }
    if fs::metadata(&home).map_err(failed)?.dev() == disk {
        match throw(path, &home_can) {
            // The same disk by its number, but mounted twice (a bind mount):
            // then it has a trash at its own top.
            Err(error) if error.kind() == io::ErrorKind::CrossesDevices => {}
            other => return other.map_err(failed),
        }
    }
    let no_trash = |source| TrashError::NoTrash { path: path.to_owned(), source };
    let top = top_of(parent).map_err(no_trash)?;
    let can = can_of(&top).map_err(no_trash)?;
    if path.starts_with(&can.folder) || can.folder.starts_with(path) {
        return Err(refused("it is the trash, or in it"));
    }
    throw(path, &can).map_err(failed)
}

/// The top of the disk that `folder` is on: up, while it is the same disk
/// mounted at the same place.
#[cfg(target_os = "linux")]
fn top_of(folder: &Path) -> io::Result<PathBuf> {
    use rustix::fs::{AtFlags, CWD, StatxFlags, statx};
    let place = |path: &Path| -> io::Result<(u64, Option<u64>)> {
        let device = fs::metadata(path)?.dev();
        let mount = statx(CWD, path, AtFlags::empty(), StatxFlags::MNT_ID).ok();
        // Kernels before 5.8 don't say; the disk's number alone then.
        let mount = mount
            .filter(|facts| {
                StatxFlags::from_bits_retain(facts.stx_mask).contains(StatxFlags::MNT_ID)
            })
            .map(|facts| facts.stx_mnt_id);
        Ok((device, mount))
    };
    let here = place(folder)?;
    // `ancestors` ends at the root by itself.
    let mut top = folder;
    for above in folder.ancestors().skip(1) {
        if place(above)? != here {
            break;
        }
        top = above;
    }
    Ok(top.to_owned())
}

/// The trash at a disk's top, made if need be.
fn can_of(top: &Path) -> io::Result<Can> {
    let user = getuid().as_raw().to_string();
    let shared = top.join(".Trash");
    // Only a true folder with the sticky bit: in any other, someone else
    // could take what is thrown away.
    if let Ok(facts) = fs::symlink_metadata(&shared)
        && facts.is_dir()
        && facts.mode() & 0o1000 != 0
    {
        let folder = shared.join(&user);
        if prepare(&folder).is_ok() {
            return Ok(Can { folder, top: Some(top.to_owned()) });
        }
    }
    let folder = top.join(format!(".Trash-{user}"));
    prepare(&folder)?;
    Ok(Can { folder, top: Some(top.to_owned()) })
}

/// Makes a trash, or finds that the one there is the user's own.
fn prepare(folder: &Path) -> io::Result<()> {
    if let Err(error) = fs::symlink_metadata(folder)
        && error.kind() == io::ErrorKind::NotFound
    {
        crate::folders::make_private(folder)?;
    }
    let facts = fs::metadata(folder)?;
    if !facts.is_dir() || facts.uid() != getuid().as_raw() {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "its trash is another user's"));
    }
    for part in ["files", "info"] {
        crate::folders::make_private(&folder.join(part))?;
    }
    Ok(())
}

/// Moves `path` into `can`: first the file that says where it was, which also
/// takes the name, then the item. The other way round, a crash in between
/// leaves an item nobody can put back.
fn throw(path: &Path, can: &Can) -> io::Result<PathBuf> {
    let name = path.file_name().unwrap_or_default();
    let from = match &can.top {
        Some(top) => path.strip_prefix(top).unwrap_or(path),
        None => path,
    };
    let text =
        format!("[Trash Info]\nPath={}\nDeletionDate={}\n", escaped(from.as_os_str()), now());
    for count in 1..10_000 {
        let name = numbered(name, count);
        let mut info = name.clone();
        info.push(".trashinfo");
        let info = can.folder.join("info").join(info);
        let mut file = match File::options().write(true).create_new(true).mode(0o600).open(&info) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        };
        let landing = can.folder.join("files").join(&name);
        let moved = file.write_all(text.as_bytes()).and_then(|()| move_new(path, &landing));
        match moved {
            Ok(()) => return Ok(landing),
            Err(error) => {
                // Ours, made just now.
                let _ = fs::remove_file(&info);
                // An item without its info, some other program's: not covered.
                if error.kind() != io::ErrorKind::AlreadyExists {
                    return Err(error);
                }
            }
        }
    }
    Err(io::Error::other("the trash is full of its name"))
}

/// A rename that covers nothing.
fn move_new(from: &Path, to: &Path) -> io::Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    match renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE) {
        Ok(()) => Ok(()),
        // Some file systems (a network's) don't know how: asked before then.
        Err(rustix::io::Errno::INVAL | rustix::io::Errno::NOSYS | rustix::io::Errno::OPNOTSUPP) => {
            if fs::symlink_metadata(to).is_ok() {
                return Err(io::ErrorKind::AlreadyExists.into());
            }
            fs::rename(from, to)
        }
        Err(error) => Err(error.into()),
    }
}

/// `notes.txt`, `notes.2.txt`, `notes.3.txt`: short enough for `.trashinfo`
/// to follow within a name's 255 bytes.
fn numbered(name: &OsStr, count: u32) -> std::ffi::OsString {
    const ROOM: usize = 255 - ".trashinfo".len();
    let path = Path::new(name);
    let number = if count == 1 { String::new() } else { format!(".{count}") };
    let ending =
        path.extension().map(|ending| [b".", ending.as_bytes()].concat()).unwrap_or_default();
    // An "extension" that leaves no room for the name isn't one.
    let ending = if ending.len() + number.len() < ROOM / 2 { ending } else { Vec::new() };
    let stem = &name.as_bytes()[..name.len() - ending.len()];
    let mut cut = stem.len().min(ROOM - number.len() - ending.len());
    // Not through the middle of a character.
    while cut > 0 && cut < stem.len() && stem[cut] & 0xc0 == 0x80 {
        cut -= 1;
    }
    OsStr::from_bytes(&[&stem[..cut], number.as_bytes(), &ending].concat()).to_owned()
}

/// As in a URL: every byte that isn't plain is `%XX`, the slashes stay.
fn escaped(path: &OsStr) -> String {
    let mut text = String::new();
    for byte in path.as_bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => {
                text.push(char::from(*byte))
            }
            _ => text.push_str(&format!("%{byte:02X}")),
        }
    }
    text
}

/// The local time, `YYYY-MM-DDThh:mm:ss`: the specification wants the
/// person's clock.
#[allow(unsafe_code, reason = "the time zone is the C library's to know")]
fn now() -> String {
    let mut parts = std::mem::MaybeUninit::<libc::tm>::zeroed();
    // SAFETY: `time` may be given no place to write, and `localtime_r` writes
    // the one it is given; a zeroed `tm` is a valid one if it fails.
    let parts = unsafe {
        let seconds = libc::time(std::ptr::null_mut());
        libc::localtime_r(&raw const seconds, parts.as_mut_ptr());
        parts.assume_init()
    };
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        parts.tm_year + 1900,
        parts.tm_mon + 1,
        parts.tm_mday,
        parts.tm_hour,
        parts.tm_min,
        parts.tm_sec
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Desk {
        folder: tempfile::TempDir,
    }

    impl Desk {
        fn new() -> Self {
            Self { folder: tempfile::tempdir().unwrap() }
        }

        /// The real path, as [`super::super::settled`] gives it.
        fn at(&self, name: &str) -> PathBuf {
            self.folder.path().canonicalize().unwrap().join(name)
        }

        fn file(&self, name: &str, text: &str) -> PathBuf {
            let path = self.at(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, text).unwrap();
            path
        }

        fn put(&self, path: &Path) -> Result<PathBuf, TrashError> {
            put_in(path, &self.at("data/Trash"), |_| panic!("one disk"))
        }
    }

    #[test]
    fn a_file_goes_with_a_note_of_where_it_was() {
        let desk = Desk::new();
        let file = desk.file("work/çöp 1%.txt", "text");
        let landed = desk.put(&file).unwrap();
        assert_eq!(landed, desk.at("data/Trash/files/çöp 1%.txt"));
        assert_eq!(fs::read_to_string(&landed).unwrap(), "text");
        assert!(!file.exists());
        let info = fs::read_to_string(desk.at("data/Trash/info/çöp 1%.txt.trashinfo")).unwrap();
        let lines: Vec<&str> = info.lines().collect();
        assert_eq!(lines[0], "[Trash Info]");
        let path = lines[1].strip_prefix("Path=").unwrap();
        assert!(
            path.starts_with('/') && path.ends_with("/work/%C3%A7%C3%B6p%201%25.txt"),
            "{path}"
        );
        let date = lines[2].strip_prefix("DeletionDate=").unwrap();
        assert_eq!(date.len(), 19, "{date}");
        assert_eq!((&date[4..5], &date[10..11], &date[16..17]), ("-", "T", ":"));
        assert_eq!(fs::metadata(desk.at("data/Trash")).unwrap().mode() & 0o777, 0o700);
    }

    #[test]
    fn the_same_name_twice_is_two_things() {
        let desk = Desk::new();
        let first = desk.put(&desk.file("a/notes.txt", "one")).unwrap();
        let second = desk.put(&desk.file("b/notes.txt", "two")).unwrap();
        assert_eq!(second, desk.at("data/Trash/files/notes.2.txt"));
        assert_eq!(fs::read_to_string(first).unwrap(), "one");
        assert_eq!(fs::read_to_string(second).unwrap(), "two");
        // An item another program left without its note isn't covered.
        desk.file("data/Trash/files/lone", "theirs");
        assert_eq!(
            desk.put(&desk.file("lone", "ours")).unwrap(),
            desk.at("data/Trash/files/lone.2")
        );
        assert_eq!(fs::read_to_string(desk.at("data/Trash/files/lone")).unwrap(), "theirs");
        assert!(!desk.at("data/Trash/info/lone.trashinfo").exists());
    }

    #[test]
    fn a_folder_goes_whole_and_a_link_alone() {
        let desk = Desk::new();
        desk.file("src/deep/file", "x");
        let landed = desk.put(&desk.at("src")).unwrap();
        assert!(landed.join("deep/file").exists());
        let kept = desk.file("kept", "x");
        let link = desk.at("link");
        std::os::unix::fs::symlink(&kept, &link).unwrap();
        assert!(fs::symlink_metadata(desk.put(&link).unwrap()).unwrap().is_symlink());
        assert!(kept.exists());
        let dangling = desk.at("dangling");
        std::os::unix::fs::symlink("/nonexistent", &dangling).unwrap();
        desk.put(&dangling).unwrap();
    }

    #[test]
    fn the_trash_itself_is_not_thrown_away() {
        let desk = Desk::new();
        let landed = desk.put(&desk.file("a", "x")).unwrap();
        for path in [landed.as_path(), &desk.at("data/Trash"), &desk.at("data")] {
            assert!(matches!(desk.put(path), Err(TrashError::Refused { .. })), "{path:?}");
        }
        assert!(landed.exists());
    }

    #[test]
    fn another_disk_has_its_own_and_says_paths_from_its_top() {
        let desk = Desk::new();
        fs::create_dir_all(desk.at("disk/deep")).unwrap();
        let can = can_of(&desk.at("disk")).unwrap();
        let user = getuid().as_raw();
        assert_eq!(can.folder, desk.at(&format!("disk/.Trash-{user}")));
        let landed = throw(&desk.file("disk/deep/a b", "x"), &can).unwrap();
        assert!(landed.starts_with(&can.folder));
        let info = fs::read_to_string(can.folder.join("info/a b.trashinfo")).unwrap();
        assert!(info.contains("\nPath=deep/a%20b\n"), "{info}");
    }

    #[test]
    fn a_shared_trash_is_used_only_when_it_is_safe() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let desk = Desk::new();
        let (top, shared) = (desk.at("disk"), desk.at("disk/.Trash"));
        let user = getuid().as_raw().to_string();
        fs::create_dir_all(&shared).unwrap();
        assert!(!can_of(&top).unwrap().folder.starts_with(&shared), "no sticky bit");
        fs::set_permissions(&shared, fs::Permissions::from_mode(0o1777)).unwrap();
        assert_eq!(can_of(&top).unwrap().folder, shared.join(&user));
        fs::remove_dir_all(&shared).unwrap();
        fs::create_dir_all(desk.at("elsewhere")).unwrap();
        fs::set_permissions(desk.at("elsewhere"), fs::Permissions::from_mode(0o1777)).unwrap();
        symlink(desk.at("elsewhere"), &shared).unwrap();
        assert!(!can_of(&top).unwrap().folder.starts_with(&shared), "a link");
    }

    /// A long name, with its number and `.trashinfo`, still fits.
    #[test]
    fn a_name_is_cut_to_fit() {
        let long = "ç".repeat(127);
        for count in [1, 2, 9999] {
            let name = numbered(OsStr::new(&long), count);
            assert!(name.len() <= 245, "{}", name.len());
            assert!(name.to_str().is_some(), "cut between characters");
        }
        assert_eq!(numbered(OsStr::new("a.tar.gz"), 3), "a.tar.3.gz");
        assert_eq!(numbered(OsStr::new(".env"), 2), ".env.2");
        let desk = Desk::new();
        desk.put(&desk.file(&long, "x")).unwrap();
    }

    /// Two real disks, where this machine has them: the home's, where the
    /// build is, and the one in memory. The disk's top is given, so nothing is
    /// put at the real one's.
    #[cfg(target_os = "linux")]
    #[test]
    fn what_is_on_another_disk_never_crosses_over() {
        let Ok(memory) = tempfile::tempdir_in("/dev/shm") else { return };
        let here = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        if fs::metadata(memory.path()).unwrap().dev() == fs::metadata(here.path()).unwrap().dev() {
            return;
        }
        let top = memory.path().canonicalize().unwrap();
        fs::write(top.join("file"), "x").unwrap();
        let landed =
            put_in(&top.join("file"), &here.path().join("Trash"), |_| Ok(top.clone())).unwrap();
        assert!(landed.starts_with(&top), "{landed:?}");
        assert_eq!(top_of(&top).unwrap(), Path::new("/dev/shm"));
        // A disk where nothing may be made says so, and the file stays.
        fs::write(top.join("file"), "x").unwrap();
        let answer = put_in(&top.join("file"), &here.path().join("Trash"), |_| Ok("/proc".into()));
        assert!(matches!(answer, Err(TrashError::NoTrash { .. })), "{answer:?}");
        assert!(top.join("file").exists());
    }
}
