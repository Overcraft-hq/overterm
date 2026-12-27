//! The person's snippets: `snippets.json` in the support folder, a file they
//! may edit by hand too (Swift's `SnippetStore`). A change reads the file
//! again first, so an outside edit is never written over; a file that
//! doesn't decode is set aside before the next write; one that can't be read
//! at all is left alone, and nothing is written until it reads again.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use overterm_platform::{Folder, Folders};
use serde_json::{Value, json};

use crate::{Snippet, moving, uuid, without_planted};

/// Where they are kept: `snippets.json` in the support folder.
pub fn file(folders: &Folders) -> PathBuf {
    folders.path(Folder::Support).join("snippets.json")
}

/// The snippets in `bytes`, as Swift's `JSONDecoder` reads them; none when
/// it doesn't.
pub fn decode(bytes: &[u8]) -> Option<Vec<Snippet>> {
    let value: Value = serde_json::from_slice(bytes).ok()?;
    value
        .as_array()?
        .iter()
        .map(|item| {
            let object = item.as_object()?;
            Some(Snippet {
                id: uuid(object.get("id")?.as_str()?)?,
                name: object.get("name")?.as_str()?.to_string(),
                command: object.get("command")?.as_str()?.to_string(),
            })
        })
        .collect()
}

/// The file's text for `snippets`, as `JSONEncoder` writes it.
pub fn encode(snippets: &[Snippet]) -> String {
    let list = snippets
        .iter()
        .map(|it| json!({ "id": it.id, "name": it.name, "command": it.command }))
        .collect();
    overterm_foundation::encoder_pretty(&Value::Array(list))
}

/// What reading the file found.
enum Read {
    Data(Vec<u8>),
    Missing,
    Failed,
}

fn read(file: &Path) -> Read {
    match fs::read(file) {
        Ok(bytes) => Read::Data(bytes),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Read::Missing,
        Err(_) => Read::Failed,
    }
}

/// The snippets as last read, and the file they came from.
#[derive(Debug)]
pub struct Store {
    file: PathBuf,
    snippets: Vec<Snippet>,
    /// The file as last read or written, to tell an outside edit from ours.
    known: Option<Vec<u8>>,
    /// The file doesn't decode: the list stays, the next save sets it aside.
    unreadable: bool,
    /// The file is there but couldn't be read: nothing is written.
    read_failed: bool,
}

impl Store {
    /// The store over `file`. Planted snippets found in it are dropped, and
    /// only then is the file written; one that doesn't decode is set aside.
    pub fn open(file: impl Into<PathBuf>) -> Store {
        let mut store = Store {
            file: file.into(),
            snippets: Vec::new(),
            known: None,
            unreadable: false,
            read_failed: false,
        };
        let data = match read(&store.file) {
            Read::Data(bytes) => Some(bytes),
            Read::Missing => None,
            Read::Failed => {
                store.read_failed = true;
                None
            }
        };
        store.known = data.clone();
        if store.read_failed {
            return store;
        }
        let Some(data) = data else { return store };
        match decode(&data) {
            Some(saved) => {
                let count = saved.len();
                store.snippets = without_planted(saved);
                if store.snippets.len() != count {
                    store.save();
                }
            }
            None => {
                store.unreadable = overterm_foundation::set_aside(&store.file).is_none();
                if !store.unreadable {
                    store.known = None;
                }
            }
        }
        store
    }

    pub fn snippets(&self) -> &[Snippet] {
        &self.snippets
    }

    pub fn file(&self) -> &Path {
        &self.file
    }

    /// Whether the file is there but couldn't be read.
    pub fn read_failed(&self) -> bool {
        self.read_failed
    }

    /// Reads the file again when it changed since it was last read or
    /// written: what a watcher does, and every write first.
    pub fn reload(&mut self) {
        let data = match read(&self.file) {
            Read::Data(bytes) => Some(bytes),
            Read::Missing => None,
            Read::Failed => {
                self.read_failed = true;
                return;
            }
        };
        self.read_failed = false;
        if data == self.known {
            return;
        }
        self.known = data.clone();
        let Some(data) = data else {
            // Removed by hand: nothing left to keep.
            self.unreadable = false;
            self.snippets.clear();
            return;
        };
        match decode(&data) {
            Some(saved) => {
                self.unreadable = false;
                self.snippets = without_planted(saved);
            }
            None => self.unreadable = true,
        }
    }

    /// The file for the editor: made, an empty list, when nothing has been
    /// written yet.
    pub fn file_for_editing(&mut self) -> &Path {
        self.reload();
        if !self.read_failed && !self.file.exists() {
            self.save();
        }
        &self.file
    }

    /// Whether it was saved: not while the file can't be read or set aside.
    pub fn upsert(&mut self, snippet: Snippet) -> bool {
        if !self.ready_to_write() {
            return false;
        }
        match self.snippets.iter_mut().find(|it| it.id == snippet.id) {
            Some(kept) => *kept = snippet,
            None => self.snippets.push(snippet),
        }
        self.save();
        true
    }

    /// Whether it went.
    pub fn delete(&mut self, id: &str) -> bool {
        if !self.ready_to_write() {
            return false;
        }
        self.snippets.retain(|it| it.id != id);
        self.save();
        true
    }

    /// The panel's drag: the saved order is the list's.
    pub fn move_onto(&mut self, id: &str, target: &str) {
        if !self.ready_to_write() {
            return;
        }
        let moved = moving(id, target, &self.snippets);
        if moved != self.snippets {
            self.snippets = moved;
            self.save();
        }
    }

    /// Before a change: the file read again, and set aside when it doesn't
    /// decode. False when it couldn't be read, or couldn't be moved while
    /// still there.
    fn ready_to_write(&mut self) -> bool {
        self.reload();
        if self.read_failed {
            return false;
        }
        if !self.unreadable {
            return true;
        }
        if overterm_foundation::set_aside(&self.file).is_none() && self.file.exists() {
            return false;
        }
        self.unreadable = false;
        true
    }

    fn save(&mut self) {
        let text = encode(&self.snippets);
        if overterm_foundation::write_whole(&self.file, text.as_bytes(), false).is_ok() {
            self.known = Some(text.into_bytes());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_first_run_writes_nothing_and_changes_persist() {
        let folder = tempfile::tempdir().expect("a folder");
        let file = folder.path().join("snippets.json");
        let mut store = Store::open(&file);
        assert!(store.snippets().is_empty());
        assert!(!file.exists());
        assert!(store.upsert(Snippet::new(
            "E621E1F8-C36C-495A-93FC-0C247A3E6E5F",
            "New",
            "echo hi"
        )));
        assert_eq!(Store::open(&file).snippets()[0].name, "New");
    }

    #[test]
    fn an_outside_edit_is_read_before_a_write() {
        let folder = tempfile::tempdir().expect("a folder");
        let file = folder.path().join("snippets.json");
        let mut store = Store::open(&file);
        store.upsert(Snippet::new("E621E1F8-C36C-495A-93FC-0C247A3E6E5F", "Mine", "ls"));
        let edited = encode(&[
            Snippet::new("E621E1F8-C36C-495A-93FC-0C247A3E6E5F", "Mine", "ls"),
            Snippet::new("11111111-2222-3333-4444-555555555555", "By hand", "pwd"),
        ]);
        fs::write(&file, edited).expect("written");
        store.upsert(Snippet::new("AAAAAAAA-2222-3333-4444-555555555555", "Third", "id"));
        let names: Vec<String> =
            Store::open(&file).snippets().iter().map(|it| it.name.clone()).collect();
        assert_eq!(names, ["Mine", "By hand", "Third"]);
    }

    #[test]
    fn a_file_that_doesnt_decode_is_set_aside_first() {
        let folder = tempfile::tempdir().expect("a folder");
        let file = folder.path().join("snippets.json");
        fs::write(&file, "[{").expect("written");
        let mut store = Store::open(&file);
        assert!(!file.exists(), "set aside");
        fs::write(&file, "still [ not").expect("written");
        assert!(store.upsert(Snippet::new(
            "E621E1F8-C36C-495A-93FC-0C247A3E6E5F",
            "New",
            "echo hi"
        )));
        let kept = fs::read_dir(folder.path()).expect("listed").count();
        assert_eq!(kept, 3, "the file and two set aside");
    }
}
