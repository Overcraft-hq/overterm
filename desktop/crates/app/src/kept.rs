//! How the person left the app's windows, in a file of its own: the sidebar, what stood
//! at the right, and the program that files were opened with last. A file that can't be
//! read, or says what can't be, is as none: it is only how things looked.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Write as _};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use overterm_layout::{Aside, Sidebar};
use overterm_platform::{Folder, Platform};
use serde::{Deserialize, Serialize};

const FILE: &str = "window.json";

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase")]
struct Words {
    sidebar: Column,
    #[serde(skip_serializing_if = "Option::is_none")]
    opener: Option<Opener>,
    right: Right,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
struct Opener {
    id: String,
    name: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase")]
struct Right {
    /// The last of them was on screen.
    stands: Vec<String>,
    widths: BTreeMap<String, f32>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase")]
struct Column {
    is_open: bool,
    panel: Option<String>,
    is_put_away: bool,
    width: f32,
}

impl Default for Column {
    fn default() -> Self {
        Self::of(&Sidebar::default())
    }
}

impl Column {
    fn of(sidebar: &Sidebar) -> Self {
        let Sidebar { is_open, panel, is_put_away, wanted } = sidebar.clone();
        Self { is_open, panel, is_put_away, width: wanted }
    }
}

/// Clones are the same one.
#[derive(Clone)]
pub struct Kept {
    platform: Platform,
    words: Arc<Mutex<Words>>,
    /// Held while the file is written: the last to get it writes the latest.
    writing: Arc<Mutex<()>>,
}

fn lock<T>(it: &Mutex<T>) -> MutexGuard<'_, T> {
    it.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Kept {
    /// Reads the file, which blocks: once, as the app starts.
    pub fn open(platform: &Platform) -> Self {
        let file = platform.folders().path(Folder::Support).join(FILE);
        let words = std::fs::read(file).ok().and_then(|it| serde_json::from_slice(&it).ok());
        Self {
            platform: platform.clone(),
            words: Arc::new(Mutex::new(words.unwrap_or_default())),
            writing: Arc::default(),
        }
    }

    pub fn sidebar(&self) -> Sidebar {
        let Column { is_open, panel, is_put_away, width } = lock(&self.words).sidebar.clone();
        Sidebar { is_open, panel, is_put_away, wanted: width }
    }

    /// True when it has to be [written](Self::write).
    pub fn keep_sidebar(&self, sidebar: &Sidebar) -> bool {
        let column = Column::of(sidebar);
        let mut words = lock(&self.words);
        let is_new = words.sidebar != column;
        words.sidebar = column;
        is_new
    }

    /// The program that files were opened with last: its id and its name.
    pub fn opener(&self) -> Option<(String, String)> {
        lock(&self.words).opener.clone().map(|it| (it.id, it.name))
    }

    /// True when it has to be written.
    pub fn keep_opener(&self, id: &str, name: &str) -> bool {
        let opener = Some(Opener { id: id.to_owned(), name: name.to_owned() });
        let mut words = lock(&self.words);
        let is_new = words.opener != opener;
        words.opener = opener;
        is_new
    }

    pub fn aside(&self) -> Aside {
        let Right { stands, widths } = lock(&self.words).right.clone();
        Aside { stands, wanted: widths }
    }

    /// True when it has to be written.
    pub fn keep_aside(&self, aside: &Aside) -> bool {
        let Aside { stands, wanted } = aside.clone();
        let right = Right { stands, widths: wanted };
        let mut words = lock(&self.words);
        let is_new = words.right != right;
        words.right = right;
        is_new
    }

    /// Writes what is known now. It blocks.
    pub fn write(&self) {
        let _writing = lock(&self.writing);
        let words = lock(&self.words).clone();
        let folder = self.platform.folders().make(Folder::Support);
        let written = folder.and_then(|folder| {
            write(&folder.join(FILE), |file| {
                serde_json::to_writer_pretty(&mut *file, &words)?;
                file.write_all(b"\n")
            })
        });
        if let Err(error) = written {
            eprintln!("overterm: {FILE} couldn't be written: {error}");
        }
    }
}

/// The whole of a file or nothing of it, whatever stops the app or the machine
/// meanwhile. Nobody else can read it.
pub fn write(file: &Path, what: impl FnOnce(&mut File) -> io::Result<()>) -> io::Result<()> {
    let mut new = tempfile::NamedTempFile::new_in(file.parent().unwrap_or(file))?;
    what(new.as_file_mut())?;
    new.as_file().sync_data()?;
    new.persist(file)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::APP;

    #[test]
    fn it_is_there_the_next_time() {
        let platform = Platform::isolated(APP).unwrap();
        let kept = Kept::open(&platform);
        assert_eq!(kept.sidebar(), Sidebar::default());
        let mut sidebar = Sidebar { wanted: 300.0, ..Sidebar::default() };
        sidebar.show("files");
        assert!(kept.keep_sidebar(&sidebar));
        assert!(!kept.clone().keep_sidebar(&sidebar));
        let mut aside = Aside::default();
        assert_eq!(kept.aside(), aside);
        aside.show("changes");
        aside.show("inbox");
        aside.wanted.insert("inbox".into(), 500.0);
        assert!(kept.keep_aside(&aside));
        assert!(!kept.keep_aside(&aside));
        kept.write();
        let again = Kept::open(&platform);
        assert_eq!((again.sidebar(), again.aside()), (sidebar, aside));
    }

    #[test]
    fn a_file_that_says_nonsense_is_none() {
        let platform = Platform::isolated(APP).unwrap();
        let file = platform.folders().make(Folder::Support).unwrap().join(FILE);
        let read = |text: &str| {
            std::fs::write(&file, text).unwrap();
            Kept::open(&platform).sidebar()
        };
        for nonsense in ["", "{", "[]", r#"{"sidebar":{"width":"wide"}}"#] {
            assert_eq!(read(nonsense), Sidebar::default(), "{nonsense}");
        }
        // Another version's: what is known of it counts.
        let sidebar = read(r#"{"later":1,"sidebar":{"isPutAway":true,"later":2}}"#);
        assert_eq!(sidebar, Sidebar { is_put_away: true, ..Sidebar::default() });
    }
}
