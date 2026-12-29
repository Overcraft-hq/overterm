//! How the person left the app's windows, in a file of its own: the sidebar, what stood
//! at the right, and the program that files were opened with last. A file that can't be
//! read, or says what can't be, is as none: it is only how things looked.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Write as _};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use gpui::App;
use overterm_layout::{Aside, Looks, Sidebar};
use overterm_platform::{Folder, Platform};
use serde::{Deserialize, Serialize};

pub const FILE: &str = "window.json";
/// How each page was looked at.
const PAGES: &str = "pages.json";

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
    pages: Arc<Mutex<Looks>>,
    /// Held while a file is written: the last to get it writes the latest.
    writing: Arc<Mutex<()>>,
}

fn lock<T>(it: &Mutex<T>) -> MutexGuard<'_, T> {
    it.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Kept {
    /// Reads the file, which blocks: once, as the app starts.
    pub fn open(platform: &Platform) -> Self {
        let read = |file| std::fs::read(platform.folders().path(Folder::Support).join(file)).ok();
        let words = read(FILE).and_then(|it| serde_json::from_slice(&it).ok());
        let pages = read(PAGES).map(|it| Looks::read(&it)).unwrap_or_default();
        Self {
            pages: Arc::new(Mutex::new(pages)),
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

    /// How each page was looked at, for the pages from now on (`overterm_window::look`).
    pub fn tells_pages(&self, cx: &mut App) {
        let (looks, kept) = (lock(&self.pages).clone(), self.clone());
        let writes = move |looks: &Looks, cx: &App| {
            lock(&kept.pages).clone_from(looks);
            let kept = kept.clone();
            cx.background_executor().spawn(async move { kept.write_pages() }).detach();
        };
        overterm_window::set_looks(looks, writes, cx);
    }

    /// Writes what is known now. It blocks.
    pub fn write(&self) {
        self.write_to(FILE, || {
            let words = lock(&self.words).clone();
            Ok(serde_json::to_string_pretty(&words)? + "\n")
        });
    }

    fn write_pages(&self) {
        self.write_to(PAGES, || Ok(lock(&self.pages).written()));
    }

    fn write_to(&self, name: &str, text: impl FnOnce() -> io::Result<String>) {
        let _writing = lock(&self.writing);
        let folder = self.platform.folders().make(Folder::Support);
        let written = folder.and_then(|folder| {
            let text = text()?;
            write(&folder.join(name), |file| file.write_all(text.as_bytes()))
        });
        if let Err(error) = written {
            eprintln!("overterm: {name} couldn't be written: {error}");
        }
    }
}

/// What a file being written is called until it is whole: a run killed
/// meanwhile leaves one, which [`sweep`] takes away later.
pub const WRITING: &str = ".writing-";

/// The whole of a file or nothing of it, whatever stops the app or the machine
/// meanwhile. Nobody else can read it.
pub fn write(file: &Path, what: impl FnOnce(&mut File) -> io::Result<()>) -> io::Result<()> {
    let folder = file.parent().unwrap_or(file);
    let mut new = tempfile::Builder::new().prefix(WRITING).tempfile_in(folder)?;
    what(new.as_file_mut())?;
    new.as_file().sync_data()?;
    new.persist(file)?;
    Ok(())
}

/// Takes away what a killed run was writing in `folder` and never finished:
/// a file of ours that nobody has touched for `older` is nobody's now.
pub fn sweep(folder: &Path, older: std::time::Duration) {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    for entry in entries {
        let ours = entry.file_name().to_string_lossy().starts_with(WRITING);
        let age =
            entry.metadata().and_then(|it| it.modified()).ok().and_then(|it| it.elapsed().ok());
        if ours && age.is_some_and(|it| it >= older) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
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

    #[gpui::test]
    fn a_page_is_as_it_was_left(cx: &mut gpui::TestAppContext) {
        use overterm_window::{forget_look, keep_look, look};
        let platform = Platform::isolated(APP).unwrap();
        cx.update(|cx| {
            Kept::open(&platform).tells_pages(cx);
            assert_eq!(look::<f32>("activity", "detail", cx), None);
            keep_look("activity", "detail", &320.0_f32, cx);
            keep_look("activity", "sort", &("cpu", true), cx);
            keep_look("kubernetes", "detail", &200.0_f32, cx);
            forget_look("kubernetes", "detail", cx);
        });
        cx.run_until_parked();
        // The next run of the app.
        cx.update(|cx| {
            Kept::open(&platform).tells_pages(cx);
            assert_eq!(look::<f32>("activity", "detail", cx), Some(320.0));
            assert_eq!(look("activity", "sort", cx), Some(("cpu".to_owned(), true)));
            // Another version meant something else by it.
            assert_eq!(look::<bool>("activity", "sort", cx), None);
            assert_eq!(look::<f32>("kubernetes", "detail", cx), None);
        });
        let settings = platform.folders().path(Folder::Settings);
        assert!(!settings.join("settings.json").exists());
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
