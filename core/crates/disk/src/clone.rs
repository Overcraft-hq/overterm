//! The dependencies of a checkout, `node_modules` before all, cloned into a new worktree:
//! its files share what is on the disk with the first ones until one of them changes, so
//! that a worktree costs nothing for them and nobody has to install them again.
//!
//! Only folders that a rule names dependencies and that Git ignores on both sides, and
//! over nothing. It is a clone or it isn't there: one file that would have to be copied
//! ends it, and what was made goes again.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process;

use crate::classify::class_now;
use crate::git::Git;
use crate::rules::{self, Class};
use crate::system::Files;

/// At most so many folders for one worktree.
const MOST: usize = 40;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    /// From the checkout's top on, with `/`.
    pub cloned: Vec<String>,
    /// And why not.
    pub refused: Vec<(String, String)>,
}

/// `ignored`: the folders that Git ignores whole in `source`
/// ([`Program::ignored_folders`](crate::git::Program::ignored_folders)). It takes the
/// thread until all of them are cloned.
pub fn clone(
    files: &dyn Files,
    git: &dyn Git,
    ignored: &[String],
    source: &Path,
    worktree: &Path,
) -> Report {
    let mut report = Report::default();
    let (Ok(source), Ok(worktree)) = (source.canonicalize(), worktree.canonicalize()) else {
        return report;
    };
    let mut found = candidates(ignored);
    found.retain(|folder| {
        let path = source.join(folder);
        // A link to one isn't one.
        path.symlink_metadata().is_ok_and(|it| it.is_dir())
            && class_now(files, git, &path, &source)
                .is_ok_and(|now| now.class == Class::Dependencies)
    });
    if found.is_empty() {
        return report;
    }
    // As folders, which aren't there yet: `node_modules/` in a .gitignore is one's only.
    let asked: Vec<String> = found.iter().map(|folder| format!("{folder}/")).collect();
    let there = git.ignores(&worktree, &asked).unwrap_or_default();
    for (folder, asked) in found.into_iter().zip(asked) {
        let is_ignored = there.contains(&asked) || there.contains(&folder);
        let cloned = match is_ignored {
            true => one(&source.join(&folder), &worktree.join(&folder), &worktree),
            false => Err("git doesn’t ignore it in the new worktree".into()),
        };
        match cloned {
            Ok(()) => report.cloned.push(folder),
            Err(why) => report.refused.push((folder, why)),
        }
    }
    report
}

/// Those that have a rule's name, and none inside another.
fn candidates(ignored: &[String]) -> Vec<String> {
    let mut all: Vec<&str> = ignored.iter().map(|it| it.trim_end_matches('/')).collect();
    all.sort_unstable();
    let mut found: Vec<String> = Vec::new();
    for path in all {
        let is_named = path.rsplit('/').next().is_some_and(rules::is_named);
        let is_kept = |part: &str| matches!(part, "" | "." | "..") || rules::is_state(part);
        let is_inside = found
            .iter()
            .any(|it| path.strip_prefix(it.as_str()).is_some_and(|rest| rest.starts_with('/')));
        if is_named && !path.split('/').any(is_kept) && !is_inside {
            found.push(path.to_owned());
        }
    }
    found.truncate(MOST);
    found
}

const IS_THERE: &str = "the new worktree already has it: left as it is";

fn one(from: &Path, to: &Path, worktree: &Path) -> Result<(), String> {
    if to.symlink_metadata().is_ok() {
        return Err(IS_THERE.into());
    }
    let (Some(parent), Some(name)) = (to.parent(), to.file_name()) else {
        return Err("it has no name".into());
    };
    if !parent.canonicalize().is_ok_and(|real| real.starts_with(worktree)) {
        return Err("its folder isn’t in the new worktree".into());
    }
    // Under a name of its own until it is whole.
    let name = format!(".{}.overterm-clone-{}", name.to_string_lossy(), process::id());
    let made = Made(parent.join(name));
    if made.0.symlink_metadata().is_ok() {
        // Not this call's to take away.
        std::mem::forget(made);
        return Err("a folder of the same name is in the way".into());
    }
    clone_all(from, &made.0).map_err(|error| match error.kind() {
        io::ErrorKind::CrossesDevices => {
            "the new worktree is on another disk: a clone can’t go there, and nothing is copied"
                .into()
        }
        io::ErrorKind::Unsupported => {
            "this disk can’t clone all of its files, and nothing is copied".to_owned()
        }
        _ => format!("it couldn’t be cloned: {error}"),
    })?;
    // Somebody may have installed them meanwhile. `rename` would take an empty folder's
    // place, and lose nothing by it; a full one it leaves.
    if to.symlink_metadata().is_ok() {
        return Err(IS_THERE.into());
    }
    fs::rename(&made.0, to).map_err(|error| format!("it couldn’t be put in place: {error}"))
}

/// The folder that a clone is made in: whatever is left there goes.
struct Made(PathBuf);

impl Drop for Made {
    fn drop(&mut self) {
        _ = fs::remove_dir_all(&self.0);
    }
}

fn clone_all(from: &Path, to: &Path) -> io::Result<()> {
    let found = from.symlink_metadata()?;
    if found.is_dir() {
        fs::create_dir(to)?;
        for one in fs::read_dir(from)? {
            let one = one?;
            clone_all(&one.path(), &to.join(one.file_name()))?;
        }
        return fs::set_permissions(to, found.permissions());
    }
    #[cfg(unix)]
    if found.is_symlink() {
        return std::os::unix::fs::symlink(fs::read_link(from)?, to);
    }
    if found.is_file() {
        return clone_file(from, to, &found);
    }
    // A pipe or a socket is nobody's dependency.
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(unix)]
fn is_no_clone(error: rustix::io::Errno) -> io::Error {
    use rustix::io::Errno;
    // What a disk says that can't: Linux's have several words for it.
    let cant = [Errno::NOTSUP, Errno::OPNOTSUPP, Errno::NOTTY, Errno::INVAL, Errno::NOSYS];
    match cant.contains(&error) {
        true => io::ErrorKind::Unsupported.into(),
        false => error.into(),
    }
}

#[cfg(target_os = "macos")]
fn clone_file(from: &Path, to: &Path, _: &fs::Metadata) -> io::Result<()> {
    use rustix::fs::{CWD, CloneFlags, fclonefileat};
    let from = fs::File::open(from)?;
    // With its rights and its times.
    fclonefileat(&from, CWD, to, CloneFlags::empty()).map_err(is_no_clone)
}

#[cfg(target_os = "linux")]
fn clone_file(from: &Path, to: &Path, found: &fs::Metadata) -> io::Result<()> {
    let from = fs::File::open(from)?;
    let to = fs::File::create_new(to)?;
    rustix::fs::ioctl_ficlone(&to, &from).map_err(is_no_clone)?;
    // Python takes what it compiled for old when its source has another time.
    to.set_modified(found.modified()?)?;
    to.set_permissions(found.permissions())
}

/// Windows clones only on a Dev Drive, and block by block: not yet.
#[cfg(windows)]
fn clone_file(_: &Path, _: &Path, _: &fs::Metadata) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::tests::Repository;
    use crate::system::Computer;

    #[test]
    fn only_what_has_a_rules_name_is_looked_at() {
        let ignored = [
            "web/node_modules/",
            "web/node_modules/a/node_modules/",
            "node_modules",
            "notes/",
            ".git/node_modules/",
            "../node_modules/",
            ".terraform/providers/",
        ];
        let ignored: Vec<String> = ignored.iter().map(|it| it.to_string()).collect();
        assert_eq!(candidates(&ignored), ["node_modules", "web/node_modules"]);
        let many: Vec<String> = (0..60).map(|it| format!("{it}/node_modules/")).collect();
        assert_eq!(candidates(&many).len(), MOST);
    }

    fn checkout() -> Repository {
        let files = [".gitignore: node_modules/\ntarget/", "package.json", "web/package.json"];
        let repository = Repository::new(&files);
        for file in ["node_modules/a/index.js: one", "web/node_modules/b.js", "notes/a.md"] {
            repository.write(file);
        }
        repository
    }

    /// Where the test's disk can't clone, it says so and nothing is there.
    #[test]
    fn dependencies_are_cloned_or_not_there() {
        let repository = checkout();
        let source = repository.path();
        let git = repository.asked();
        let ignored = git.ignored_folders(source).unwrap();
        assert_eq!(ignored, ["node_modules", "web/node_modules"]);
        repository.git(&["worktree", "add", "--quiet", "../new"]);
        let worktree = source.with_file_name("new");
        #[cfg(unix)]
        std::os::unix::fs::symlink("a/index.js", source.join("node_modules/link")).unwrap();

        let report = clone(&Computer, git, &ignored, source, &worktree);
        if report.cloned.is_empty() {
            let cant = |(_, why): &(String, String)| why.contains("can’t clone");
            assert!(report.refused.len() == 2 && report.refused.iter().all(cant), "{report:?}");
            assert!(!worktree.join("node_modules").exists());
        } else {
            assert_eq!(report.cloned, ignored, "{report:?}");
            let file = "node_modules/a/index.js";
            assert_eq!(fs::read_to_string(worktree.join(file)).unwrap(), "one");
            let changed = |of: &Path| of.join(file).metadata().unwrap().modified().unwrap();
            assert_eq!(changed(&worktree), changed(source));
            #[cfg(unix)]
            assert!(worktree.join("node_modules/link").symlink_metadata().unwrap().is_symlink());
            // It is another file from here on.
            fs::write(worktree.join(file), "two").unwrap();
            assert_eq!(fs::read_to_string(source.join(file)).unwrap(), "one");
            // And never over one that is there.
            let again = clone(&Computer, git, &ignored, source, &worktree);
            assert!(again.cloned.is_empty() && again.refused.iter().all(|it| it.1 == IS_THERE));
            assert_eq!(fs::read_to_string(worktree.join(file)).unwrap(), "two");
        }
        let left = fs::read_dir(&worktree).unwrap().map(|it| it.unwrap().file_name());
        assert!(left.into_iter().all(|it| !it.to_string_lossy().contains("overterm-clone")));
        #[cfg(target_os = "macos")]
        assert_eq!(report.refused, [], "APFS clones");
    }

    #[test]
    fn what_git_would_show_in_the_new_worktree_is_left_out() {
        let repository = checkout();
        let source = repository.path();
        let ignored = repository.asked().ignored_folders(source).unwrap();
        // The new branch ignores nothing.
        repository.git(&["worktree", "add", "--quiet", "../new"]);
        let worktree = source.with_file_name("new");
        fs::write(worktree.join(".gitignore"), "").unwrap();
        let report = clone(&Computer, repository.asked(), &ignored, source, &worktree);
        assert_eq!(report.cloned, [""; 0]);
        assert!(report.refused.iter().all(|it| it.1.contains("doesn’t ignore it")), "{report:?}");
        assert!(!worktree.join("node_modules").exists());
    }

    #[cfg(unix)]
    #[test]
    fn nothing_is_made_through_a_link() {
        let repository = checkout();
        let source = repository.path();
        let ignored = repository.asked().ignored_folders(source).unwrap();
        repository.git(&["worktree", "add", "--quiet", "../new"]);
        let (worktree, elsewhere) = (source.with_file_name("new"), source.with_file_name("other"));
        fs::create_dir(&elsewhere).unwrap();
        fs::remove_dir_all(worktree.join("web")).unwrap();
        std::os::unix::fs::symlink(&elsewhere, worktree.join("web")).unwrap();
        let report = clone(&Computer, repository.asked(), &ignored, source, &worktree);
        assert!(!report.cloned.contains(&"web/node_modules".to_owned()), "{report:?}");
        assert_eq!(fs::read_dir(&elsewhere).unwrap().count(), 0);
    }
}
