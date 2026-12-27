//! A folder held by what it is, while something in it is moved or removed: one
//! that takes its place meanwhile isn't the one that was asked about.
//!
//! - **macOS and Linux**: the folder is opened from the root on, one name after
//!   the other, and never through a link. What is in it is then named from the
//!   open folder.
//! - **Windows**: an open folder that isn't shared for deletion can't be
//!   renamed or replaced, nor any folder above it, so that paths through it are
//!   safe for as long as it is open.

use std::ffi::{OsStr, OsString};
use std::io;
use std::path::Path;

use super::{Computer, Files, Kind, Look};
use crate::text;
use crate::tree::Identity;

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
use unix as here;
#[cfg(windows)]
use windows as here;

pub use here::{Held, move_back};

/// Something in a folder that is held.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub name: OsString,
    pub look: Look,
    /// Something is mounted here.
    pub is_mount: bool,
}

/// Where a removal ends at the latest.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub entries: u64,
    /// Every level is a folder held open.
    pub depth: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self { entries: 5_000_000, depth: 128 }
    }
}

/// Where a removal stopped and why; nothing after it was touched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stop {
    /// From the folder on; itself is `.`.
    pub at: String,
    pub why: String,
}

/// So many files and folders are gone. `stop`: `None` when the folder is.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Removal {
    pub removed: u64,
    pub stop: Option<Stop>,
}

struct Walk {
    limits: Limits,
    volume: u64,
    removed: u64,
}

fn stop(at: &Path, why: impl Into<String>) -> Stop {
    let is_itself = at.as_os_str().is_empty();
    let at = if is_itself { ".".to_owned() } else { text::shown(&at.to_string_lossy()) };
    Stop { at, why: why.into() }
}

impl Walk {
    fn empty(&mut self, folder: &Held, at: &Path, depth: usize) -> Result<(), Stop> {
        let failed = |at: &Path, error: &io::Error| stop(at, error.to_string());
        if depth >= self.limits.depth {
            let depth = self.limits.depth;
            return Err(stop(at, format!("It is more than {depth} folders deep: stopped there.")));
        }
        let items =
            folder.items().map_err(|error| stop(at, format!("It couldn’t be listed: {error}")))?;
        // Looked for before; it may have come since.
        if let Some(git) = items.iter().find(|item| item.name.eq_ignore_ascii_case(".git")) {
            let why = "A git repository is inside it: stopped before it.";
            return Err(stop(&at.join(&git.name), why));
        }
        for item in items {
            let at = at.join(&item.name);
            if self.removed >= self.limits.entries {
                let most = text::grouped(self.limits.entries);
                return Err(stop(&at, format!("{most} items removed, the bound: stopped.")));
            }
            if item.look.kind == Kind::Folder {
                if item.is_mount || item.look.identity.volume != self.volume {
                    return Err(stop(&at, "Another volume is mounted there: never deleted."));
                }
                let inner = folder.open_inside(&item.name, item.look.identity);
                let inner = inner.map_err(|error| failed(&at, &error))?;
                self.empty(&inner, &at, depth + 1)?;
                folder.remove_folder(&item.name, inner).map_err(|error| failed(&at, &error))?;
            } else {
                folder.remove_file(&item.name).map_err(|error| failed(&at, &error))?;
            }
            self.removed += 1;
        }
        Ok(())
    }
}

/// Removes `name` from the folder that is held, with everything in it: links as
/// links, nothing of another disk, and only if it is still `identity`. It stops
/// at the first thing that can't go. Nothing brings it back.
pub fn remove(parent: &Held, name: &OsStr, identity: Identity, limits: Limits) -> Removal {
    // Nothing is fetched to be deleted.
    let _reader = Computer.reader();
    let mut walk = Walk { limits, volume: identity.volume, removed: 0 };
    let removed = parent
        .open_inside(name, identity)
        .map_err(|error| stop(Path::new(""), error.to_string()))
        .and_then(|folder| {
            walk.empty(&folder, Path::new(""), 0)?;
            parent
                .remove_folder(name, folder)
                .map_err(|error| stop(Path::new(""), format!("Emptied, but not removed: {error}")))
        });
    match removed {
        Ok(()) => Removal { removed: walk.removed + 1, stop: None },
        Err(stop) => Removal { removed: walk.removed, stop: Some(stop) },
    }
}

pub const CHANGED: &str = "it changed since it was looked at: something else is at that path now";

fn changed() -> io::Error {
    io::Error::other(CHANGED)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    /// A folder of the test's own, by its real path.
    fn own() -> (tempfile::TempDir, std::path::PathBuf) {
        let folder = tempfile::tempdir().unwrap();
        let real = Computer.real(folder.path()).unwrap();
        (folder, real)
    }

    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn identity(path: &Path) -> Identity {
        Computer.look(path).unwrap().identity
    }

    fn remove(folder: &Path, limits: Limits) -> Removal {
        let held = Held::open(folder.parent().unwrap()).unwrap();
        super::remove(&held, folder.file_name().unwrap(), identity(folder), limits)
    }

    #[cfg(unix)]
    fn link(to: &Path, at: &Path) {
        std::os::unix::fs::symlink(to, at).unwrap();
    }

    #[cfg(windows)]
    fn link(to: &Path, at: &Path) {
        // A junction needs no right of its own, and leads away as well.
        use overterm_platform::process::warden::Guard;
        use overterm_platform::process::{Command, Processes, Run, find_program};
        const APP: overterm_platform::App =
            overterm_platform::App { id: "overterm.test.disk", name: "Test", folder: "test-disk" };
        let platform = overterm_platform::Platform::isolated(APP).unwrap();
        let environment = platform.environment();
        let cmd = find_program("cmd.exe", &environment).unwrap();
        // With a `/` in it `cmd` takes a part of a path for a switch.
        let plain = |path: &Path| path.components().collect::<std::path::PathBuf>();
        let made = Command::new(cmd, environment.clone()).args(["/c", "mklink", "/J"]);
        let made = made.arg(plain(at)).arg(plain(to));
        let processes = Processes::new(Guard::Nobody).unwrap();
        let run = Run::new(made);
        assert!(processes.run(run, &Default::default()).unwrap().succeeded());
    }

    #[test]
    fn a_folder_goes_with_all_in_it_and_nothing_else() {
        let (_own, top) = own();
        for file in ["out/a.o", "out/deep/er/b.o", "out/ünï/ç d.o", "kept/c.txt", "beside.txt"] {
            write(&top.join(file), "x");
        }
        link(&top.join("kept"), &top.join("out/deep/link"));
        let removal = remove(&top.join("out"), Limits::default());
        assert_eq!(removal, Removal { removed: 8, stop: None });
        assert!(!top.join("out").exists());
        assert!(top.join("kept/c.txt").exists() && top.join("beside.txt").exists());
    }

    #[test]
    fn what_is_only_for_reading_goes_too() {
        let (_own, top) = own();
        let only_read = |path: &Path| {
            let mut mark = fs::metadata(path).unwrap().permissions();
            mark.set_readonly(true);
            fs::set_permissions(path, mark).unwrap();
        };
        write(&top.join("out/deep/a.o"), "x");
        only_read(&top.join("out/deep/a.o"));
        // Elsewhere nothing goes from such a folder, and that is said.
        if cfg!(windows) {
            only_read(&top.join("out/deep"));
            only_read(&top.join("out"));
        }
        let removal = remove(&top.join("out"), Limits::default());
        assert_eq!(removal, Removal { removed: 3, stop: None });
        assert!(!top.join("out").exists());
    }

    /// A path through a folder that is held leads there for as long as it is.
    #[cfg(windows)]
    #[test]
    fn nobody_renames_a_folder_that_is_held_nor_one_above_it() {
        let (_own, top) = own();
        write(&top.join("a/b/c/x"), "x");
        let held = Held::open(&top.join("a").join("b")).unwrap();
        assert!(fs::rename(top.join("a/b"), top.join("a/other")).is_err());
        assert!(fs::rename(top.join("a"), top.join("other")).is_err());
        // What is in it may still be.
        fs::rename(top.join("a/b/c"), top.join("a/b/d")).unwrap();
        drop(held);
        fs::rename(top.join("a"), top.join("other")).unwrap();
        assert!(top.join("other/b/d/x").exists());
    }

    /// A program has a file open that it lets nobody remove.
    #[cfg(windows)]
    #[test]
    fn a_file_that_is_in_use_stops_it() {
        use std::os::windows::fs::OpenOptionsExt;
        let (_own, top) = own();
        write(&top.join("out/deep/used"), "x");
        /// `FILE_SHARE_READ`.
        const OTHERS_READ: u32 = 1;
        let file = fs::File::options()
            .read(true)
            .share_mode(OTHERS_READ)
            .open(top.join("out/deep/used"))
            .unwrap();
        let removal = remove(&top.join("out"), Limits::default());
        let stop = removal.stop.unwrap();
        assert_eq!((removal.removed, &*stop.at.replace('\\', "/")), (0, "deep/used"));
        assert!(top.join("out/deep/used").exists());
        drop(file);
        let removal = remove(&top.join("out"), Limits::default());
        assert_eq!(removal, Removal { removed: 3, stop: None });
    }

    /// `name.` and `name` are two files, and to most programs one.
    #[cfg(windows)]
    #[test]
    fn a_name_that_ends_in_a_point_is_its_own() {
        let (_own, top) = own();
        write(&top.join("out/name"), "x");
        let exact = crate::system::windows::verbatim(&top.join("out"));
        fs::write(exact.join("name."), "y").unwrap();
        let held = Held::open(&top.join("out")).unwrap();
        held.remove_file(OsStr::new("name.")).unwrap();
        assert!(top.join("out/name").exists());
        assert_eq!(fs::read_to_string(top.join("out/name")).unwrap(), "x");
        drop(held);
        fs::write(exact.join("name."), "y").unwrap();
        let removal = remove(&top.join("out"), Limits::default());
        assert_eq!(removal, Removal { removed: 3, stop: None });
    }

    #[test]
    fn a_link_in_the_folders_place_is_not_followed() {
        let (_own, top) = own();
        write(&top.join("real/a.o"), "x");
        let was = identity(&top.join("real"));
        link(&top.join("real"), &top.join("out"));
        let held = Held::open(&top).unwrap();
        let removal = super::remove(&held, OsStr::new("out"), was, Limits::default());
        assert_eq!(removal.removed, 0);
        assert!(removal.stop.is_some() && top.join("real/a.o").exists());
        // Nor in the place of a folder above it.
        write(&top.join("elsewhere/real/a.o"), "x");
        link(&top.join("elsewhere"), &top.join("way"));
        assert!(Held::open(&top.join("way/real")).is_err());
    }

    #[test]
    fn another_folder_at_the_path_stays() {
        let (_own, top) = own();
        write(&top.join("out/a.o"), "x");
        write(&top.join("new/b.o"), "x");
        let was = identity(&top.join("out"));
        fs::rename(top.join("out"), top.join("old")).unwrap();
        fs::rename(top.join("new"), top.join("out")).unwrap();
        let held = Held::open(&top).unwrap();
        let removal = super::remove(&held, OsStr::new("out"), was, Limits::default());
        assert!(removal.stop.unwrap().why.contains("changed"));
        assert!(top.join("out/b.o").exists());
    }

    #[test]
    fn a_repository_inside_stops_it() {
        let (_own, top) = own();
        write(&top.join("out/dep/.GIT/HEAD"), "x");
        let removal = remove(&top.join("out"), Limits::default());
        let stop = removal.stop.unwrap();
        assert_eq!((removal.removed, &*stop.at.replace('\\', "/")), (0, "dep/.GIT"));
        assert!(top.join("out/dep/.GIT/HEAD").exists());
    }

    #[test]
    fn it_ends_at_its_bounds_and_says_where() {
        let (_own, top) = own();
        for number in 0..5 {
            write(&top.join(format!("out/{number}")), "x");
        }
        write(&top.join("deep/a/b/c"), "x");
        let removal = remove(&top.join("out"), Limits { entries: 3, ..Limits::default() });
        assert_eq!(removal.removed, 3);
        assert!(removal.stop.unwrap().why.starts_with("3 items removed"));
        assert_eq!(fs::read_dir(top.join("out")).unwrap().count(), 2);
        let removal = remove(&top.join("deep"), Limits { depth: 2, ..Limits::default() });
        let stop = removal.stop.unwrap();
        assert_eq!((removal.removed, &*stop.at.replace('\\', "/")), (0, "a/b"));
        assert!(top.join("deep/a/b/c").exists());
    }

    #[test]
    fn what_is_put_back_takes_nobodys_place() {
        let (_own, top) = own();
        write(&top.join("a/x"), "x");
        write(&top.join("b/y"), "y");
        assert!(move_back(&top.join("a"), &top.join("b")).is_err());
        assert!(top.join("a/x").exists() && top.join("b/y").exists());
        move_back(&top.join("a"), &top.join("c")).unwrap();
        assert!(top.join("c/x").exists() && !top.join("a").exists());
    }
}
