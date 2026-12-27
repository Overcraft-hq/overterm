//! Files that git doesn't have, `.env` before all, copied into a new worktree: only out of
//! the repository, only into the worktree, and over nothing. They are copied, not read.

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    pub copied: Vec<String>,
    /// And why not.
    pub skipped: Vec<(String, String)>,
}

pub fn copy(paths: &[String], repository: &Path, worktree: &Path) -> Report {
    let mut report = Report::default();
    let real = (repository.canonicalize(), worktree.canonicalize());
    for path in paths {
        let copied = match &real {
            (Ok(from), Ok(to)) => one(path, from, to),
            _ => Err("the repository or the worktree can't be read"),
        };
        match copied {
            Ok(()) => report.copied.push(path.clone()),
            Err(why) => report.skipped.push((path.clone(), why.to_owned())),
        }
    }
    report
}

/// Why `path` names nothing that is to be copied.
pub fn problem(path: &str) -> Option<&'static str> {
    inside(path).err()
}

fn inside(path: &str) -> Result<PathBuf, &'static str> {
    const NOT_INSIDE: &str = "it isn't a path inside the repository";
    // As it was typed: `Path` would leave a `.` in the middle out without a word.
    if path.starts_with('~') || path.split(['/', '\\']).any(|part| part == ".") {
        return Err(NOT_INSIDE);
    }
    let parts: Vec<Component<'_>> = Path::new(path).components().collect();
    if parts.is_empty() || !parts.iter().all(|part| matches!(part, Component::Normal(_))) {
        return Err(NOT_INSIDE);
    }
    if parts[0].as_os_str().eq_ignore_ascii_case(".git") {
        return Err("git's own folder isn't copied");
    }
    Ok(parts.iter().collect())
}

/// `repository` and `worktree` as they are without any link.
fn one(path: &str, repository: &Path, worktree: &Path) -> Result<(), &'static str> {
    let path = inside(path)?;
    // What a link leads to is copied, not the link: it may lead nowhere from there.
    let Ok(from) = repository.join(&path).canonicalize() else {
        return Err("it isn't in the repository");
    };
    if from == repository || !from.starts_with(repository) {
        return Err("it leads outside the repository");
    }
    let to = worktree.join(&path);
    if to.symlink_metadata().is_ok() {
        return Err("the worktree already has it");
    }
    make_folders(&path, worktree)?;
    copy_all(&from, &to).map_err(|_| "it couldn't be copied")
}

/// The folders of `path` in the worktree, from the outermost down: nothing is made under one
/// that leads elsewhere, not even a folder.
fn make_folders(path: &Path, worktree: &Path) -> Result<(), &'static str> {
    let mut at = worktree.to_owned();
    for part in path.parent().into_iter().flat_map(Path::components) {
        at.push(part);
        match (at.canonicalize(), at.symlink_metadata()) {
            (Ok(real), _) if real.starts_with(worktree) => {}
            // It leads elsewhere, or nowhere.
            (Ok(_), _) | (_, Ok(_)) => return Err("its place in the worktree leads outside it"),
            _ => {
                fs::create_dir(&at).map_err(|_| "its folder couldn't be made in the worktree")?;
            }
        }
    }
    Ok(())
}

/// A folder with all that is in it. Its links are copied as links, and what is neither a
/// file nor a folder isn't.
fn copy_all(from: &Path, to: &Path) -> io::Result<()> {
    let found = from.symlink_metadata()?;
    if found.is_dir() {
        fs::create_dir(to)?;
        for one in fs::read_dir(from)? {
            let one = one?;
            copy_all(&one.path(), &to.join(one.file_name()))?;
        }
        return fs::set_permissions(to, found.permissions());
    }
    if found.is_symlink() {
        return link(&fs::read_link(from)?, to, from);
    }
    // Reading a pipe would never end.
    if found.is_file() { fs::copy(from, to).map(drop) } else { Ok(()) }
}

#[cfg(unix)]
fn link(leads_to: &Path, at: &Path, _: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(leads_to, at)
}

#[cfg(windows)]
fn link(leads_to: &Path, at: &Path, like: &Path) -> io::Result<()> {
    if like.is_dir() {
        std::os::windows::fs::symlink_dir(leads_to, at)
    } else {
        std::os::windows::fs::symlink_file(leads_to, at)
    }
}
