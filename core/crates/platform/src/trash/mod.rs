//! The system's trash: where what a person deletes goes, so that it can come
//! back.
//!
//! - **macOS**: `NSFileManager`, which picks the volume's own trash and
//!   remembers where the item was, for the Finder's Put Back.
//! - **Linux**: the freedesktop.org Trash specification 1.0, written here:
//!   the `trash` crate is archived and says it is unmaintained (December 2026).
//! - **Windows**: `IFileOperation`, the Explorer's own. What has no recycle
//!   bin (another computer's disk) is refused, and the person asked before
//!   anything is deleted that is too large for theirs.
//!
//! Nothing here ever deletes: what can't go to the trash stays where it is,
//! and the error says why.

#[cfg(any(target_os = "linux", test))]
#[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "its tests run on macOS too"))]
#[cfg(unix)]
mod freedesktop;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::folders::make_private;

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum TrashError {
    #[error("there is nothing at {}", .0.display())]
    NotThere(PathBuf),
    #[error("{} can't go to the trash: {why}", path.display())]
    Refused { path: PathBuf, why: &'static str },
    /// The disk it is on has no trash and none can be made there.
    #[error("the disk that {} is on has no trash: {source}", path.display())]
    NoTrash { path: PathBuf, source: io::Error },
    #[error("{} couldn't go to the trash: {why}", path.display())]
    Failed { path: PathBuf, why: String },
}

/// Where deleted things go. From [`Platform::trash`](crate::Platform::trash).
#[derive(Debug, Clone)]
pub struct Trash(Where);

#[derive(Debug, Clone)]
enum Where {
    System,
    /// An isolated run's: a plain folder.
    Folder(PathBuf),
}

impl Trash {
    pub(crate) fn system() -> Self {
        Self(Where::System)
    }

    pub(crate) fn folder(folder: PathBuf) -> Self {
        Self(Where::Folder(folder))
    }

    /// Moves `path` to the trash and says where it is now. A link goes
    /// itself, not what it points at. Blocks: on macOS a second or more
    /// for the first one.
    ///
    /// The system finds the item by its path once more: whoever checked that
    /// it is the right one compares what landed with what was checked.
    pub fn put(&self, path: &Path) -> Result<PathBuf, TrashError> {
        let path = settled(path)?;
        match &self.0 {
            Where::Folder(folder) => into_a_folder(&path, folder),
            #[cfg(target_os = "macos")]
            Where::System => macos::put(&path),
            #[cfg(target_os = "linux")]
            Where::System => freedesktop::put(&path),
            #[cfg(windows)]
            Where::System => windows::put(&path),
        }
    }
}

/// `path` with its folder's links resolved and its own name as it is.
fn settled(path: &Path) -> Result<PathBuf, TrashError> {
    let refused = |why| TrashError::Refused { path: path.to_owned(), why };
    if !path.is_absolute() {
        return Err(refused("it isn't a full path"));
    }
    // `/a/b/..` has no name; `/` neither.
    let (Some(name), Some(folder)) = (path.file_name(), path.parent()) else {
        return Err(refused("it has no name of its own"));
    };
    let there = |error: io::Error| match error.kind() {
        io::ErrorKind::NotFound => TrashError::NotThere(path.to_owned()),
        _ => TrashError::Failed { path: path.to_owned(), why: error.to_string() },
    };
    let settled = folder.canonicalize().map_err(there)?.join(name);
    fs::symlink_metadata(&settled).map_err(there)?;
    Ok(settled)
}

fn into_a_folder(path: &Path, folder: &Path) -> Result<PathBuf, TrashError> {
    let failed =
        |error: io::Error| TrashError::Failed { path: path.to_owned(), why: error.to_string() };
    make_private(folder).map_err(failed)?;
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    for count in 1..10_000 {
        let landing =
            folder.join(if count == 1 { name.to_string() } else { format!("{name} {count}") });
        if fs::symlink_metadata(&landing).is_err() {
            fs::rename(path, &landing).map_err(failed)?;
            return Ok(landing);
        }
    }
    Err(TrashError::Refused { path: path.to_owned(), why: "the trash is full of its name" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_of_its_own_takes_what_an_isolated_run_deletes() {
        let folder = tempfile::tempdir().unwrap();
        let trash = Trash::folder(folder.path().join("trash"));
        let file = folder.path().join("note.txt");
        for text in ["first", "second"] {
            fs::write(&file, text).unwrap();
            let landed = trash.put(&file).unwrap();
            assert!(!file.exists());
            assert_eq!(fs::read_to_string(landed).unwrap(), text, "both kept");
        }
        assert!(matches!(trash.put(&file), Err(TrashError::NotThere(_))));
    }

    #[test]
    fn a_path_that_names_no_one_thing_is_refused() {
        let trash = Trash::folder("/nonexistent".into());
        for path in ["notes.txt", "/", "/tmp/.."] {
            assert!(
                matches!(trash.put(Path::new(path)), Err(TrashError::Refused { .. })),
                "{path}"
            );
        }
    }
}
