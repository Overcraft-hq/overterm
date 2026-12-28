//! What can be done to a file or a folder: its menu, a new one, another name,
//! the trash.

use std::path::{Path, PathBuf};

use gpui::{
    App, Context, Entity, Focusable as _, Pixels, Point, PromptLevel, SharedString, Subscription,
    Window, prelude::*,
};
use overterm_field::{Field, FieldColors, FieldEvent, here};
use overterm_layout::Opening;
use overterm_window::{Entry, MenuItem, OpenFile, REVEAL};

use crate::disk::{self, Made};
use crate::panel::FilesPanel;
use crate::tree::Row;

/// As the system calls them.
const TRASH: &str = if cfg!(windows) { "Recycle Bin" } else { "Trash" };

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    New { folder: PathBuf, is_folder: bool },
    Rename { path: PathBuf },
}

/// A name being typed in the tree.
pub(crate) struct Naming {
    pub what: What,
    pub field: Entity<Field>,
    /// The disk is at it.
    is_busy: bool,
    _listening: [Subscription; 2],
}

/// How much of a name is selected to be typed over: not what kind of file it
/// is.
fn stem(name: &str, is_folder: bool) -> usize {
    let dot = name.rfind('.').filter(|at| !is_folder && *at > 0);
    dot.unwrap_or(name.len())
}

/// What is asked before something goes to the trash.
fn question(path: &Path, is_folder: bool, open: &[OpenFile]) -> (String, String) {
    let name = |path: &Path| {
        format!("“{}”", path.file_name().unwrap_or(path.as_os_str()).to_string_lossy())
    };
    let mut detail = if is_folder { "The folder and everything in it. " } else { "" }.to_owned();
    detail += &format!("You can put it back from the {TRASH}.");
    let unsaved: Vec<_> = open.iter().filter(|it| it.is_unsaved).map(|it| name(&it.file)).collect();
    if !unsaved.is_empty() {
        detail += &format!(" Unsaved changes to {} will be lost.", unsaved.join(", "));
    }
    (format!("Move {} to the {TRASH}?", name(path)), detail)
}

impl FilesPanel {
    /// The folder that something new comes into from a row: the row's own, or
    /// the one it is in.
    fn folder_of(&self, row: Option<&Row>) -> Option<PathBuf> {
        match row {
            Some(row) if row.entry().is_folder => Some(row.path()),
            Some(row) => Some(row.folder().to_owned()),
            None => self.tree.root().map(ToOwned::to_owned),
        }
    }

    pub fn open_menu(
        &mut self,
        row: Option<&Row>,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let entries = self.entries(row, cx);
        self.ask(window, cx, move |it, window, cx| it.open_menu(entries, at, window, cx));
    }

    /// The menu of a row, or of the folder that all of them are in.
    fn entries(&self, row: Option<&Row>, cx: &Context<Self>) -> Vec<Entry> {
        let Some(folder) = self.folder_of(row) else { return Vec::new() };
        let this = cx.weak_entity();
        let named = move |label: SharedString, does: Does| {
            let this = this.clone();
            MenuItem::new(label, move |window: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| does(this, window, cx));
            })
        };
        let line = |label: &'static str, does: Does| named(label.into(), does);
        let new = |is_folder| {
            let what = What::New { folder: folder.clone(), is_folder };
            Box::new(move |it: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                it.begin_naming(what.clone(), window, cx);
            })
        };
        #[cfg(target_os = "macos")]
        let quick_look = row.cloned().map(|row| {
            let shows = line("Quick Look", Box::new(move |it, w, cx| it.quick_look(&row, w, cx)));
            Entry::from(shows.key(Some("Space".into())))
        });
        let path = row.map_or_else(|| folder.clone(), Row::path);
        let mut entries: Vec<Entry> = vec![
            line("New File…", new(false)).into(),
            line("New Folder…", new(true)).into(),
            Entry::Line,
        ];
        #[cfg(target_os = "macos")]
        entries.extend(quick_look);
        if let Some(row) = row.filter(|it| !it.entry().is_folder) {
            let path = row.path();
            let open = line("Open", Box::new(move |it, window, cx| it.open(&path, window, cx)));
            entries.push(open.key(Some(key("↩", "Enter").into())).into());
            let last = self.window.upgrade().and_then(|it| it.read(cx).opener(cx));
            let elsewhere = |asks: bool| -> Does {
                let path = row.path();
                Box::new(move |it, window, cx| it.open_elsewhere(&path, asks, window, cx))
            };
            if let Some(last) = last {
                entries.push(named(format!("Open in {last}").into(), elsewhere(false)).into());
            }
            entries.push(line("Open With…", elsewhere(true)).into());
            let path = row.path();
            let runs =
                Box::new(move |it: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                    let path = path.clone();
                    it.ask(window, cx, move |it, window, cx| it.offer_runnables(&path, window, cx));
                });
            entries.push(line("Run…", runs).into());
        }
        let (typed, there) = (path.clone(), folder.clone());
        let has_terminal =
            self.window.upgrade().is_some_and(|it| it.read(cx).front_terminal().is_some());
        let insert = line(
            "Insert Path in Terminal",
            Box::new(move |it, window, cx| it.insert(&typed, window, cx)),
        );
        let tab = line(
            "New Terminal Tab Here",
            Box::new(move |it, window, cx| {
                let there = there.clone();
                it.ask(window, cx, move |it, window, cx| {
                    let after = it.tabs().selected_id();
                    it.open_terminal(Some(there), Opening::Here, after, window, cx);
                });
            }),
        );
        let shown = path.clone();
        entries.extend([
            insert.key(Some(key("⌥↩", "Alt+Enter").into())).enabled(has_terminal).into(),
            tab.into(),
            line(REVEAL, Box::new(move |_, _, cx| cx.reveal_path(&shown))).into(),
            Entry::Line,
        ]);
        let copy = |label, text: String| {
            line(label, Box::new(move |it, window, cx| it.copy(text.clone(), window, cx)))
        };
        let relative = self.tree.root().and_then(|root| path.strip_prefix(root).ok());
        let relative = relative.filter(|it| !it.as_os_str().is_empty());
        entries.push(copy("Copy Path", path.to_string_lossy().into_owned()).into());
        if let Some(relative) = relative {
            let relative = relative.to_string_lossy().into_owned();
            entries.push(copy("Copy Relative Path", relative).into());
        }
        let real = path.clone();
        entries.push(
            line(
                "Copy Real Path",
                Box::new(move |it, window, cx| it.copy_real_path(real.clone(), window, cx)),
            )
            .into(),
        );
        if row.is_some() {
            let what = What::Rename { path: path.clone() };
            let twice = path.clone();
            let duplicate =
                line("Duplicate", Box::new(move |it, window, cx| it.duplicate(&twice, window, cx)));
            let rename = line(
                "Rename…",
                Box::new(move |it, window, cx| it.begin_naming(what.clone(), window, cx)),
            );
            let trash = line(
                if cfg!(windows) { "Move to Recycle Bin…" } else { "Move to Trash…" },
                Box::new(move |it, window, cx| it.ask_to_trash(&path, window, cx)),
            );
            entries.extend([
                Entry::Line,
                rename.key(Some("F2".into())).into(),
                duplicate.into(),
                trash.key(Some(key("⌘⌫", "Delete").into())).into(),
            ]);
        }
        entries
    }

    // In the window.

    pub fn open(&self, path: &Path, window: &Window, cx: &mut Context<Self>) {
        let path = path.to_owned();
        self.ask(window, cx, move |it, window, cx| {
            it.open_file(&path, window, cx);
        });
    }

    /// In another program: the last one that the person chose, or one that he is asked
    /// for.
    pub fn open_elsewhere(&self, path: &Path, asks: bool, window: &Window, cx: &mut Context<Self>) {
        let path = path.to_owned();
        self.ask(window, cx, move |it, window, cx| it.open_elsewhere(&path, asks, window, cx));
    }

    /// Types a path in the terminal in front, quoted as its shell wants it.
    pub fn insert(&self, path: &Path, window: &Window, cx: &mut Context<Self>) {
        let path = path.to_owned();
        self.ask(window, cx, move |it, window, cx| {
            if let Some(terminal) = it.front_terminal().cloned() {
                terminal.update(cx, |it, cx| it.drop_files(&[path], window, cx));
            }
        });
    }

    pub fn copy(&self, text: String, window: &Window, cx: &mut Context<Self>) {
        self.ask(window, cx, move |it, _, cx| it.copy(text, cx));
    }

    // Names.

    pub fn begin_naming(&mut self, what: What, window: &mut Window, cx: &mut Context<Self>) {
        self.failed = None;
        let placeholder = match &what {
            What::New { is_folder: true, .. } => "folder",
            What::New { .. } => "file",
            What::Rename { .. } => "",
        };
        let colors = FieldColors {
            text: self.theme.text,
            dim: self.theme.text3,
            selection: self.theme.accent.opacity(0.4),
        };
        let field = cx.new(|cx| {
            let mut field = Field::new(placeholder, cx);
            field.colors = colors;
            field
        });
        match &what {
            What::Rename { path } => {
                let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                let row = self.tree.rows().iter().find(|it| it.path() == *path);
                let is_folder = row.is_some_and(|it| it.entry().is_folder);
                field.update(cx, |field, cx| {
                    field.set_text(&name, cx);
                    field.select(0..stem(&name, is_folder), cx);
                });
            }
            // It is typed inside the folder, which has to be open.
            What::New { folder, .. } => {
                let is_closed = |it: &Row| !it.is_open && it.path() == *folder;
                if self.tree.rows().iter().any(is_closed) {
                    self.tree.toggle(folder);
                    self.read(cx);
                }
            }
        }
        let focus = field.focus_handle(cx);
        let listening = [
            here::subscribe(&field, window, cx, |this, field, event, window, cx| match event {
                FieldEvent::Entered(_) => this.end_naming(window, cx),
                FieldEvent::Escaped => this.leave_naming(window, cx),
                event => {
                    if *event == FieldEvent::Changed {
                        this.failed = None;
                        cx.notify();
                    }
                    let _ = this.window.update(cx, |it, cx| it.field_said(field, event, cx));
                }
            }),
            // Another app in front takes nothing away.
            cx.on_blur(&focus, window, |this, window, cx| {
                if window.is_window_active() && this.naming.as_ref().is_some_and(|it| !it.is_busy) {
                    this.naming = None;
                    this.failed = None;
                    cx.notify();
                }
            }),
        ];
        window.focus(&focus, cx);
        self.naming = Some(Naming { what, field, is_busy: false, _listening: listening });
        if let Some((at, _)) = self.new_line() {
            self.scroll.scroll_to_item(at, gpui::ScrollStrategy::Nearest);
        }
        cx.notify();
    }

    fn leave_naming(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        (self.naming, self.failed) = (None, None);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Return was pressed: the disk is asked for it.
    fn end_naming(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(naming) = self.naming.as_mut().filter(|it| !it.is_busy) else { return };
        let name = naming.field.read(cx).text().to_owned();
        let what = naming.what.clone();
        let is_same = match &what {
            What::New { .. } => name.trim().is_empty(),
            What::Rename { path } => path.file_name().is_some_and(|it| *it == *name.trim()),
        };
        if is_same {
            return self.leave_naming(window, cx);
        }
        let open = match &what {
            What::Rename { path } => self.open_files(path, cx),
            What::New { .. } => Vec::new(),
        };
        if self.has_unsaved(&open, cx) {
            return;
        }
        if let Some(naming) = &mut self.naming {
            naming.is_busy = true;
        }
        let asked = what.clone();
        let done = cx.background_executor().spawn(async move {
            match &asked {
                What::New { folder, is_folder } => disk::create(folder, &name, *is_folder),
                What::Rename { path } => {
                    disk::rename(path, &name).map(|path| Made { path, is_folder: false })
                }
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let done = done.await;
            here::update(&this, cx, |this, window, cx| this.named(what, done, open, window, cx));
        })
        .detach();
    }

    /// Whether one of them would be written under the name that it no longer has; said.
    pub fn has_unsaved(&mut self, open: &[OpenFile], cx: &mut Context<Self>) -> bool {
        let Some(unsaved) = open.iter().find(|it| it.is_unsaved) else { return false };
        let name = disk::name_of(&unsaved.file);
        self.failed = Some(format!("“{name}” has unsaved changes: save them first."));
        cx.notify();
        true
    }

    pub fn open_files(&self, at: &Path, cx: &App) -> Vec<OpenFile> {
        self.window.upgrade().map(|it| it.read(cx).open_files(at, cx)).unwrap_or_default()
    }

    fn named(
        &mut self,
        what: What,
        done: Result<Made, String>,
        open: Vec<OpenFile>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Made { path, is_folder } = match done {
            Ok(made) => made,
            Err(why) => {
                self.failed = Some(why);
                if let Some(naming) = &mut self.naming {
                    naming.is_busy = false;
                }
                return cx.notify();
            }
        };
        self.leave_naming(window, cx);
        let folder = match &what {
            What::New { folder, .. } => folder.clone(),
            What::Rename { path } => path.parent().map(Path::to_owned).unwrap_or_default(),
        };
        self.tree.changed(&folder);
        self.reveal(&path, cx);
        match what {
            What::New { .. } if is_folder => {}
            What::New { .. } => self.open(&path, window, cx),
            What::Rename { path: from } if !open.is_empty() => {
                self.ask(window, cx, move |it, window, cx| {
                    it.moved(&open, [&from, &path], window, cx);
                });
            }
            What::Rename { .. } => {}
        }
    }

    // The trash.

    pub fn ask_to_trash(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        self.failed = None;
        let row = self.tree.rows().iter().find(|it| it.path() == path);
        // A link goes by itself.
        let is_folder = row.is_some_and(|it| it.entry().is_folder && it.entry().link.is_none());
        let open = self.open_files(path, cx);
        let (question, detail) = question(path, is_folder, &open);
        let answers =
            [if cfg!(windows) { "Move to Recycle Bin" } else { "Move to Trash" }, "Cancel"];
        let answer = window.prompt(PromptLevel::Warning, &question, Some(&detail), &answers, cx);
        let (path, trash) = (path.to_owned(), self.platform.trash());
        cx.spawn_in(window, async move |this, cx| {
            if !matches!(answer.await, Ok(0)) {
                return;
            }
            let folder = path.parent().map(Path::to_owned).unwrap_or_default();
            let put = cx.background_executor().spawn(async move { trash.put(&path) }).await;
            here::update(&this, cx, |this, window, cx| {
                match put {
                    Ok(_) if open.is_empty() => {}
                    Ok(_) => {
                        this.ask(window, cx, move |it, window, cx| it.gone(&open, window, cx));
                    }
                    Err(why) => this.failed = Some(why.to_string()),
                }
                this.tree.changed(&folder);
                this.read(cx);
                cx.notify();
            });
        })
        .detach();
    }
}

type Does = Box<dyn Fn(&mut FilesPanel, &mut Window, &mut Context<FilesPanel>)>;

pub(crate) fn key(mac: &'static str, other: &'static str) -> &'static str {
    if cfg!(target_os = "macos") { mac } else { other }
}

#[cfg(test)]
mod tests {
    use super::*;
    use overterm_layout::PaneId;

    #[test]
    fn the_ending_of_a_files_name_is_kept() {
        for (name, is_folder, selected) in [
            ("main.rs", false, "main"),
            (".env", false, ".env"),
            ("a.tar.gz", false, "a.tar"),
            ("Makefile", false, "Makefile"),
            ("v1.2", true, "v1.2"),
        ] {
            assert_eq!(&name[..stem(name, is_folder)], selected);
        }
    }

    #[test]
    fn what_is_lost_is_said() {
        let open = |file: &str, is_unsaved| OpenFile {
            pane: PaneId::new(),
            file: file.into(),
            is_unsaved,
        };
        let (asks, says) = question(Path::new("/a/b"), true, &[open("/a/b/c", false)]);
        assert_eq!(asks, format!("Move “b” to the {TRASH}?"));
        assert_eq!(
            says,
            format!("The folder and everything in it. You can put it back from the {TRASH}.")
        );
        let open = [open("/a/b/c", true), open("/a/b/d", true)];
        let (_, says) = question(Path::new("/a/b"), false, &open);
        assert_eq!(
            says,
            format!(
                "You can put it back from the {TRASH}. Unsaved changes to “c”, “d” will be lost."
            )
        );
    }
}
