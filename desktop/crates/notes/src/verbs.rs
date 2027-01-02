//! What is done to the notes: one made, renamed, moved, put in the trash, its
//! task ticked. The disk is asked off the interface's thread, and every write is
//! the core's.

use std::cell::Cell;
use std::collections::BTreeSet;
use std::convert::Infallible;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{
    App, Context, Entity, ExternalPaths, Focusable as _, PathPromptOptions, Pixels, Point,
    PromptLevel, SharedString, Task, Window, prelude::*,
};
use jiff::civil::Date;
use jiff::{Timestamp, ZonedDateTime};
use overterm_field::here;
use overterm_layout::Opening;
use overterm_notes::rename::{Rename, Rewritten, applied, dropped};
use overterm_notes::undo::{Done, Kept, Written};
use overterm_notes::vault::{Kind, Problem, Vault};
use overterm_notes::{names, obsidian, template, vault, writing};
use overterm_window::{Entry, MenuItem, OpenFile, REVEAL, Workspace};

use crate::book::Book;
use crate::panel::Shown;
use crate::rows::Line;
use crate::sheet::{Sheet, SheetEvent, Wanted};
use crate::sides::TaskLine;

/// As the system calls them.
const TRASH: &str = if cfg!(windows) { "Recycle Bin" } else { "Trash" };
/// So many notes are named of those whose links break.
const NAMED: usize = 5;

type Does = Box<dyn Fn(&mut Shown, &mut Window, &mut Context<Shown>)>;

/// What a name is asked for.
#[derive(Clone, Debug)]
enum Naming {
    Note { folder: String, template: Option<String> },
    Folder { folder: String },
    Rename { path: String },
}

/// What a note or a folder is called, in the words of whoever renames it.
fn shown_name(path: &str) -> &str {
    if Kind::is_markdown(path) { names::without_md(names::name(path)) } else { names::name(path) }
}

/// Where `path` is once it is called `name`; none for the name it has.
fn renamed(path: &str, name: &str) -> Option<Result<String, Problem>> {
    if name == shown_name(path) {
        return None;
    }
    let bare = if Kind::is_markdown(path) { names::without_md(name) } else { name };
    if let Some(why) = vault::name_problem(bare, cfg!(windows)) {
        return Some(Err(Problem::Name(why)));
    }
    let file = if Kind::is_markdown(path) { format!("{bare}.md") } else { name.to_owned() };
    Some(Ok(within(names::folder(path), &file)))
}

/// What takes the folder in iCloud Drive for the vault.
pub const IN_ICLOUD: &str = "Use “Overterm Notes” in iCloud Drive";

fn within(folder: &str, name: &str) -> String {
    if folder.is_empty() { name.to_owned() } else { format!("{folder}/{name}") }
}

/// What a menu copies as a link: an image and a drawing are shown, others named.
fn linked(kind: Kind, text: &str) -> String {
    match kind {
        Kind::Image | Kind::Drawing => format!("![[{text}]]"),
        _ => format!("[[{text}]]"),
    }
}

/// It was moved, and not every link to it could be written: which notes have the
/// new one, and which don't and why. None when all have.
fn half_written(written: &[&str], failed: &[(String, Problem)]) -> Option<String> {
    let name = |path: &str| format!("“{}”", names::without_md(path));
    let left: Vec<String> =
        failed.iter().map(|(path, why)| format!("{} ({why})", name(path))).collect();
    if left.is_empty() {
        return None;
    }
    let written: Vec<String> = written.iter().map(|it| name(it)).collect();
    let written = match written.is_empty() {
        true => "No other note was changed.".to_owned(),
        false => format!("Changed: {}.", written.join(", ")),
    };
    Some(format!("It was moved, but its links weren’t changed in {}. {written}", left.join(", ")))
}

/// What is asked before something goes to the trash.
fn question(line: &Line, unsaved: &[String], links: Option<&str>) -> (String, String) {
    let mut detail =
        if line.is_folder() { "The folder and everything in it. " } else { "" }.to_owned();
    detail += &format!("You can put it back from the {TRASH}.");
    if !unsaved.is_empty() {
        detail += &format!(" Unsaved changes to {} will be lost.", unsaved.join(", "));
    }
    if let Some(links) = links {
        detail += &format!(" {links}");
    }
    (format!("Move “{}” to the {TRASH}?", names::name(&line.path)), detail)
}

impl Shown {
    /// The vault shown, as a task on another thread gets it: also one that no
    /// panel has read yet. Without one it is said, in the panel.
    fn vault(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<impl FnOnce() -> Arc<Vault> + Send + 'static + use<>> {
        let Some(book) = self.book() else {
            if !self.is_shown() {
                self.ask(window, cx, |it, window, cx| it.show_panel("notes", window, cx));
            }
            return None;
        };
        let book = book.read(cx);
        let (known, root) = (book.vault.clone(), book.root().to_owned());
        Some(move || known.unwrap_or_else(|| Arc::new(Vault::new(root))))
    }

    pub(crate) fn fail(&mut self, why: impl ToString, cx: &mut Context<Self>) {
        self.failed = Some(why.to_string());
        cx.notify();
    }

    fn read_again(&self, cx: &mut Context<Self>) {
        if let Some(book) = self.book() {
            book.update(cx, |it, cx| it.read_again(cx));
        }
    }

    // Opening.

    pub fn open(&self, path: &str, window: &Window, cx: &mut Context<Self>) {
        let Some(book) = self.book() else { return };
        let file = book.read(cx).root().join(path);
        self.open_file(file, window, cx);
    }

    pub(crate) fn open_file(&self, file: PathBuf, window: &Window, cx: &mut Context<Self>) {
        self.ask(window, cx, move |it, window, cx| {
            it.open_file(&file, window, cx);
        });
    }

    pub fn open_at(&self, path: &str, line: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(book) = self.book() else { return };
        let file = book.read(cx).root().join(path);
        let opens = self.files.opens.clone();
        window.defer(cx, move |window, cx| opens(&file, line, window, cx));
    }

    /// Another folder as the vault, picked in the system's own dialog.
    pub fn choose_vault(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let options = PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Open as Vault".into()),
        };
        let asks = cx.prompt_for_paths(options);
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(chosen))) = asks.await else { return };
            let Some(root) = chosen.into_iter().next() else { return };
            let _ = this.update(cx, |it, cx| it.show_vault(&root, cx));
        })
        .detach();
    }

    /// Overterm's folder in iCloud Drive is the vault from now on. The disk is
    /// looked at only here, where the person asked for it.
    pub fn use_icloud(&mut self, cx: &mut Context<Self>) {
        self.failed = None;
        let platform = self.hub.read(cx).platform.clone();
        let made =
            cx.background_executor().spawn(async move { obsidian::make_in_icloud(&platform) });
        cx.spawn(async move |this, cx| {
            let made = made.await;
            let _ = this.update(cx, |this, cx| match made {
                Ok(root) => this.show_vault(&root, cx),
                Err(why) => this.fail(why, cx),
            });
        })
        .detach();
    }

    /// `root` is the person's vault from now on.
    pub fn show_vault(&mut self, root: &Path, cx: &mut Context<Self>) {
        self.docs = None;
        self.hub.update(cx, |it, cx| it.choose(root, cx));
        self.choose_book(cx);
    }

    /// The `docs/` of a checkout in the vault's place; none: the vault again.
    pub fn show_docs(&mut self, checkout: Option<PathBuf>, cx: &mut Context<Self>) {
        self.docs = checkout;
        self.choose_book(cx);
    }

    // Menus.

    fn item(
        label: impl Into<SharedString>,
        does: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &Context<Self>,
    ) -> MenuItem {
        let (this, does) = (cx.weak_entity(), Box::new(does) as Does);
        MenuItem::new(label, move |window: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| does(this, window, cx));
        })
    }

    fn open_menu(
        &self,
        entries: Vec<Entry>,
        at: Point<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        self.ask(window, cx, move |it, window, cx| it.open_menu(entries, at, window, cx));
    }

    /// The vaults there are to choose from. Obsidian's own list is read only now
    /// that it is asked for, and in an isolated run never.
    pub fn vault_menu(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let platform = self.hub.read(cx).platform.clone();
        let known = cx.background_executor().spawn(async move {
            let list = obsidian::vault_list(&platform);
            list.map(|it| obsidian::known_vaults(&it)).unwrap_or_default()
        });
        let docs = self.docs_offered(cx);
        cx.spawn_in(window, async move |this, cx| {
            let (known, docs) = (known.await, docs.await);
            here::update(&this, cx, |this, window, cx| {
                let entries = this.vaults(known, docs, cx);
                this.open_menu(entries, at, window, cx);
            });
        })
        .detach();
    }

    fn vaults(&self, known: Vec<PathBuf>, docs: Option<PathBuf>, cx: &Context<Self>) -> Vec<Entry> {
        let name = |path: &Path| match path.file_name() {
            Some(name) => name.to_string_lossy().into_owned(),
            None => path.to_string_lossy().into_owned(),
        };
        let own = self.hub.read(cx).vault().map(|it| it.read(cx).root().to_owned());
        let mut vaults: Vec<PathBuf> = own.iter().cloned().collect();
        vaults.extend(known.into_iter().filter(|it| Some(it) != own.as_ref()));
        let mut entries: Vec<Entry> = Vec::new();
        for root in vaults {
            let is_it = self.docs.is_none() && own.as_ref() == Some(&root);
            let folder = root.parent().map(|it| it.to_string_lossy().into_owned().into());
            let is_own = own.as_ref() == Some(&root);
            let line = Self::item(
                name(&root),
                move |it, _, cx| match is_own {
                    true => it.show_docs(None, cx),
                    false => it.show_vault(&root, cx),
                },
                cx,
            );
            entries.push(line.detail(folder).checked(is_it).into());
        }
        // A checkout's docs beside the vault, never in its place.
        if let Some(checkout) = self.docs.clone().or(docs) {
            if !entries.is_empty() {
                entries.push(Entry::Line);
            }
            let label = format!("{}/docs", name(&checkout));
            let line =
                Self::item(label, move |it, _, cx| it.show_docs(Some(checkout.clone()), cx), cx);
            entries.push(line.checked(self.docs.is_some()).into());
        }
        if !entries.is_empty() {
            entries.push(Entry::Line);
        }
        let choose = Self::item("Open Folder as Vault…", |it, w, cx| it.choose_vault(w, cx), cx);
        entries.push(choose.into());
        if own.is_none() && obsidian::in_icloud(&self.hub.read(cx).platform).is_some() {
            entries.push(Self::item(IN_ICLOUD, |it, _, cx| it.use_icloud(cx), cx).into());
        }
        if let Some(book) = self.book() {
            let root = book.read(cx).root().to_owned();
            entries.push(Self::item(REVEAL, move |_, _, cx| cx.reveal_path(&root), cx).into());
        }
        entries
    }

    /// A new note, or one from a template of the vault.
    pub fn new_menu(&self, at: Point<Pixels>, window: &Window, cx: &mut Context<Self>) {
        let new = Self::item("New Note…", |it, w, cx| it.ask_new_note(None, None, w, cx), cx);
        let mut entries: Vec<Entry> = vec![new.into()];
        if let Some(book) = self.book() {
            let book = book.read(cx);
            let templates = book.vault.as_ref().map(|vault| {
                let all = template::templates(book.index.notes(), vault.settings());
                all.into_iter().map(ToOwned::to_owned).collect::<Vec<String>>()
            });
            let templates = templates.unwrap_or_default();
            if !templates.is_empty() {
                let line = |path: String| {
                    let label = vault::title(&path).to_owned();
                    let does = move |it: &mut Self, w: &mut Window, cx: &mut Context<Self>| {
                        it.ask_new_note(None, Some(path.clone()), w, cx);
                    };
                    Entry::from(Self::item(label, does, cx))
                };
                let lines = templates.into_iter().map(line).collect();
                entries.push(MenuItem::open("New Note from Template", lines).into());
            }
        }
        let folder =
            Self::item("New Folder…", |it, w, cx| it.ask_new_folder(String::new(), w, cx), cx);
        entries.push(folder.into());
        if crate::can_draw() {
            entries.insert(
                1,
                Self::item("New Drawing", |it, w, cx| it.new_drawing(None, w, cx), cx).into(),
            );
        }
        self.open_menu(entries, at, window, cx);
    }

    /// The menu of a line, or of the vault under all of them.
    pub fn row_menu(
        &mut self,
        line: Option<&Line>,
        at: Point<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some(book) = self.book() else { return };
        let entries = self.entries(line, &book, cx);
        self.open_menu(entries, at, window, cx);
    }

    fn entries(&self, line: Option<&Line>, book: &Entity<Book>, cx: &Context<Self>) -> Vec<Entry> {
        let folder = match line {
            Some(line) if line.is_folder() => line.path.clone(),
            Some(line) => names::folder(&line.path).to_owned(),
            None => String::new(),
        };
        let (note, new, drawing) = (folder.clone(), folder.clone(), folder);
        let mut entries: Vec<Entry> = vec![
            Self::item(
                "New Note…",
                move |it, w, cx| it.ask_new_note(Some(note.clone()), None, w, cx),
                cx,
            )
            .into(),
            Self::item("New Folder…", move |it, w, cx| it.ask_new_folder(new.clone(), w, cx), cx)
                .into(),
        ];
        if crate::can_draw() {
            let new = move |it: &mut Self, w: &mut Window, cx: &mut Context<Self>| {
                it.new_drawing(Some(drawing.clone()), w, cx);
            };
            entries.insert(1, Self::item("New Drawing", new, cx).into());
        }
        let Some(line) = line else { return entries };
        entries.push(Entry::Line);
        #[cfg(target_os = "macos")]
        {
            let place = book.read(cx).root().join(&line.path);
            let shows = move |it: &mut Self, w: &mut Window, cx: &mut Context<Self>| {
                it.quick_look(place.clone(), w, cx);
            };
            entries.push(Self::item("Quick Look", shows, cx).key(Some("Space".into())).into());
        }
        let book = book.read(cx);
        let (path, place) = (line.path.clone(), book.root().join(&line.path));
        if line.is_folder() {
            let there = place.clone();
            let tab = move |it: &mut Self, w: &mut Window, cx: &mut Context<Self>| {
                let there = there.clone();
                it.ask(w, cx, move |it, window, cx| {
                    let after = it.tabs().selected_id();
                    it.open_terminal(Some(there), Opening::Here, after, window, cx);
                });
            };
            entries.push(Self::item("New Terminal Tab Here", tab, cx).into());
        } else {
            let opened = path.clone();
            entries.push(Self::item("Open", move |it, w, cx| it.open(&opened, w, cx), cx).into());
            if let Some(vault) = &book.vault {
                let source = self.current.as_deref().unwrap_or_default();
                let format = vault.settings().link_format;
                let text = book.index.resolver().link_text(&path, source, format);
                entries.push(Self::copies("Copy Link", linked(line.kind, &text), cx).into());
            }
        }
        let has_terminal =
            self.window.upgrade().is_some_and(|it| it.read(cx).front_terminal().is_some());
        let (typed, shown) = (place.clone(), place.clone());
        let insert = move |it: &mut Self, w: &mut Window, cx: &mut Context<Self>| {
            it.insert(typed.clone(), w, cx);
        };
        let (again, gone) = (path.clone(), line.clone());
        entries.extend([
            Self::item("Insert Path in Terminal", insert, cx).enabled(has_terminal).into(),
            Self::item(REVEAL, move |_, _, cx| cx.reveal_path(&shown), cx).into(),
            Entry::Line,
            Self::copies("Copy Path", place.to_string_lossy().into_owned(), cx).into(),
            Self::copies("Copy Relative Path", path, cx).into(),
            Entry::Line,
            Self::item("Rename…", move |it, w, cx| it.ask_rename(&again, w, cx), cx)
                .key(Some("F2".into()))
                .into(),
            Self::item(
                if cfg!(windows) { "Move to Recycle Bin…" } else { "Move to Trash…" },
                move |it, w, cx| it.ask_to_trash(&gone, w, cx),
                cx,
            )
            .key(Some(if cfg!(target_os = "macos") { "⌘⌫" } else { "Delete" }.into()))
            .into(),
        ]);
        entries
    }

    fn copies(label: &'static str, text: String, cx: &Context<Self>) -> MenuItem {
        let copy = move |it: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            let text = text.clone();
            it.ask(window, cx, move |it, _, cx| it.copy(text, cx));
        };
        Self::item(label, copy, cx)
    }

    /// Types a path in the terminal in front, quoted as its shell wants it.
    pub fn insert(&self, place: PathBuf, window: &Window, cx: &mut Context<Self>) {
        self.ask(window, cx, move |it, window, cx| {
            if let Some(terminal) = it.front_terminal().cloned() {
                terminal.update(cx, |it, cx| it.drop_files(&[place], window, cx));
            }
        });
    }

    // Names.

    /// A new note's name, `Untitled` offered; in the folder that Obsidian's
    /// settings say, unless one is given.
    pub fn ask_new_note(
        &mut self,
        folder: Option<String>,
        template: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(vault) = self.vault(window, cx) else { return };
        let current = self.current.clone();
        let offered = cx.background_executor().spawn(async move {
            let vault = vault();
            let folder = folder.unwrap_or_else(|| vault.folder_for_new_note(current.as_deref()));
            let free = vault.free_name("Untitled", "md", &folder);
            (folder, vault::title(&free).to_owned())
        });
        self.name_when(offered, window, cx, move |folder, name, title| {
            let about = place_words(&folder, title);
            let wanted = Wanted { title: "New Note", about, name, button: "Create" };
            (Naming::Note { folder, template }, wanted)
        });
    }

    /// Makes an empty one and opens it: in `folder`, or where Excalidraw's plugin is told to
    /// put them, called as it calls them. Its name isn't asked for, for the plugin has one.
    pub fn new_drawing(
        &mut self,
        folder: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(vault) = self.vault(window, cx) else { return };
        let made = cx
            .background_executor()
            .spawn(async move { vault().make_drawing(folder.as_deref(), &ZonedDateTime::now()) });
        cx.spawn_in(window, async move |this, cx| {
            let made = made.await;
            here::update(&this, cx, |this, window, cx| match made {
                Ok(path) => {
                    this.read_again(cx);
                    this.open(&path, window, cx);
                }
                Err(why) => this.fail(why, cx),
            });
        })
        .detach();
    }

    pub fn ask_new_folder(&mut self, folder: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(vault) = self.vault(window, cx) else { return };
        let offered = cx.background_executor().spawn(async move {
            let free = vault().free_name("Untitled", "", &folder);
            (folder, names::name(&free).to_owned())
        });
        self.name_when(offered, window, cx, |folder, name, title| {
            let about = place_words(&folder, title);
            let wanted = Wanted { title: "New Folder", about, name, button: "Create" };
            (Naming::Folder { folder }, wanted)
        });
    }

    fn name_when(
        &mut self,
        offered: Task<(String, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
        asks: impl FnOnce(String, String, &str) -> (Naming, Wanted) + 'static,
    ) {
        cx.spawn_in(window, async move |this, cx| {
            let (folder, name) = offered.await;
            here::update(&this, cx, |this, window, cx| {
                let title = this.book().map(|it| it.read(cx).title()).unwrap_or_default();
                let (naming, wanted) = asks(folder, name, &title);
                this.ask_name(naming, wanted, window, cx);
            });
        })
        .detach();
    }

    pub fn ask_rename(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        let name = shown_name(path).to_owned();
        let about = format!("“{name}” — the links to it are written again.");
        let wanted = Wanted { title: "Rename", about, name, button: "Rename" };
        self.ask_name(Naming::Rename { path: path.to_owned() }, wanted, window, cx);
    }

    fn ask_name(
        &mut self,
        naming: Naming,
        wanted: Wanted,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.failed = None;
        let theme = self.theme;
        let sheet = cx.new(|cx| Sheet::new(wanted, &theme, window, cx));
        let hears =
            here::subscribe(&sheet, window, cx, move |this, _, event, window, cx| match event {
                SheetEvent::Named(name) => this.named(&naming, name, window, cx),
                SheetEvent::Cancelled => this.leave_naming(window, cx),
                SheetEvent::Said(field, event) => this.field_said(field, event, cx),
            });
        let (view, first) = (sheet.clone(), sheet.focus_handle(cx));
        self.sheet = Some((sheet, hears));
        self.ask(window, cx, move |it, window, cx| it.show_sheet(view, first, window, cx));
    }

    fn leave_naming(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.sheet = None;
        self.ask(window, cx, Workspace::hide_sheet);
    }

    fn named(&mut self, naming: &Naming, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let refuse = |this: &Self, why: String, cx: &mut Context<Self>| {
            if let Some((sheet, _)) = &this.sheet {
                sheet.update(cx, |it, cx| it.refuse(why, cx));
            }
        };
        let Some(vault) = self.vault(window, cx) else { return };
        let work: Task<Result<Option<String>, Problem>> = match naming.clone() {
            Naming::Note { folder, template } => {
                let name = name.to_owned();
                cx.background_executor().spawn(async move {
                    let made = vault().make_note(
                        &name,
                        &folder,
                        template.as_deref(),
                        &ZonedDateTime::now(),
                    )?;
                    Ok(Some(made))
                })
            }
            Naming::Folder { folder } => {
                if let Some(why) = vault::name_problem(name, cfg!(windows)) {
                    return refuse(self, why, cx);
                }
                let path = within(&folder, name);
                cx.background_executor()
                    .spawn(async move { vault().add_folder(&path).map(|()| None) })
            }
            Naming::Rename { path } => {
                let to = match renamed(&path, name) {
                    None => return self.leave_naming(window, cx),
                    Some(Err(why)) => return refuse(self, why.to_string(), cx),
                    Some(Ok(to)) => to,
                };
                return match self.move_to(&path, &to, window, cx) {
                    Ok(()) => self.leave_naming(window, cx),
                    Err(why) => refuse(self, why, cx),
                };
            }
        };
        if let Some((sheet, _)) = &self.sheet {
            sheet.update(cx, |it, _| it.is_busy = true);
        }
        let folder = match naming {
            Naming::Folder { folder } => Some(within(folder, name)),
            _ => None,
        };
        cx.spawn_in(window, async move |this, cx| {
            let made = work.await;
            here::update(&this, cx, |this, window, cx| match made {
                Err(why) => refuse(this, why.to_string(), cx),
                Ok(note) => {
                    this.leave_naming(window, cx);
                    this.read_again(cx);
                    if let Some(path) = note.as_ref().or(folder.as_ref()) {
                        this.reveal(path, cx);
                    }
                    if let Some(path) = note {
                        this.open(&path, window, cx);
                    }
                }
            });
        })
        .detach();
    }

    // Days.

    pub fn open_daily(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A checkout's docs have no days: they are the vault's.
        self.docs = None;
        self.choose_book(cx);
        let Some(vault) = self.vault(window, cx) else { return };
        let made = cx
            .background_executor()
            .spawn(async move { vault().daily_note(&ZonedDateTime::now()) });
        cx.spawn_in(window, async move |this, cx| {
            let made = made.await;
            here::update(&this, cx, |this, window, cx| match made {
                Ok(made) => {
                    if made.is_new {
                        this.read_again(cx);
                    }
                    this.open(&made.path, window, cx);
                }
                Err(why) => this.fail(why, cx),
            });
        })
        .detach();
    }

    /// The daily note before or after the one in front, or today's place.
    pub fn step_daily(&mut self, is_after: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.docs = None;
        self.choose_book(cx);
        let Some(vault) = self.vault(window, cx) else { return };
        let file = self.front.file.clone();
        let today = ZonedDateTime::now().date();
        let found = cx.background_executor().spawn(async move {
            let vault = vault();
            let tree = vault.tree();
            beside(&vault, &tree.root.notes(), file.as_deref(), today, is_after)
        });
        cx.spawn_in(window, async move |this, cx| {
            let found = found.await;
            here::update(&this, cx, |this, window, cx| match found {
                Some(path) => this.open(&path, window, cx),
                None => {
                    let which = if is_after { "later" } else { "earlier" };
                    this.fail(format!("There is no {which} daily note in the vault."), cx);
                }
            });
        })
        .detach();
    }

    /// A name that a note links to and no note has: made where the link finds it.
    pub fn write_linked(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let source = self.current.clone().or(self.subject.clone());
        let Some((vault, source)) = self.vault(window, cx).zip(source) else { return };
        let named = name.to_owned();
        let made =
            cx.background_executor().spawn(async move { vault().linked_note(&named, &source) });
        let name = name.to_owned();
        cx.spawn_in(window, async move |this, cx| {
            let made = made.await;
            here::update(&this, cx, |this, window, cx| match made {
                Ok(made) => {
                    this.read_again(cx);
                    this.open(&made.path, window, cx);
                }
                Err(why) => this.fail(format!("“{name}” couldn’t be made: {why}"), cx),
            });
        })
        .detach();
    }

    // Moving.

    /// What of the vault is open at `path` or below it, in every window.
    fn open_files(&self, place: &Path, window: &Window, cx: &App) -> Vec<OpenFile> {
        // This window can't be read by way of its handle while it is at work.
        let own = window.window_handle().window_id();
        let others = overterm_window::windows(cx).into_iter().filter(|it| it.window_id() != own);
        let others = others.filter_map(|it| it.entity(cx).ok());
        let all = self.window.upgrade().into_iter().chain(others);
        all.flat_map(|it| it.read(cx).open_files(place, cx)).collect()
    }

    /// Something let go over the tree: only what is in the vault is moved in it.
    pub fn dropped(
        &mut self,
        dropped: &ExternalPaths,
        folder: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(vault) = self.book().and_then(|it| it.read(cx).vault.clone()) else { return };
        match dropped.paths() {
            [one] => match vault.path_of(one) {
                Some(path) => self.drop_on(&path, folder, window, cx),
                None => self.fail("Only what is in the vault already can be moved here.", cx),
            },
            _ => self.fail("One at a time is moved here.", cx),
        }
    }

    /// Dropped on a folder; nothing at the vault's top.
    pub fn drop_on(
        &mut self,
        path: &str,
        folder: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.failed = None;
        let Some(to) = dropped(path, folder) else { return cx.notify() };
        if let Err(why) = self.move_to(path, &to, window, cx) {
            self.fail(why, cx);
        }
    }

    /// Has the disk move it, the links to it written again: in the text of a note
    /// that is open with changes nobody saved, for the person to save or undo,
    /// and in the file of any other. Refused while what moves has such changes
    /// itself: its tab begins anew at the other place.
    fn move_to(
        &mut self,
        from: &str,
        to: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let Some(book) = self.book() else { return Ok(()) };
        let shown = book.read(cx);
        let Some(vault) = shown.vault.clone() else {
            return Err("The vault is still being read.".into());
        };
        let rename = Rename::new(&shown.index, from, to, vault.settings().link_format);
        let place = vault.root().join(from);
        let moved = self.open_files(&place, window, cx);
        if let Some(open) = moved.iter().find(|it| it.is_unsaved) {
            let path = vault.path_of(&open.file).unwrap_or_default();
            return Err(format!("“{}” has unsaved changes: save it first.", vault::title(&path)));
        }
        if vault.exists(to) && !vault.is_same_file(from, to) {
            return Err(Problem::Taken(vault::title(to).to_owned()).to_string());
        }
        // Each of them, for a link may be in one that nobody saved yet.
        let all = self.open_files(vault.root(), window, cx).into_iter();
        let unsaved = all.filter(|it| it.is_unsaved).filter_map(|it| vault.path_of(&it.file));
        let unsaved: BTreeSet<String> =
            unsaved.filter(|it| matches!(Kind::of(it), Kind::Note | Kind::Drawing)).collect();
        let canvases = rename.canvases().len();
        let (from, to) = (from.to_owned(), to.to_owned());
        let (kept, changes) = (self.kept(cx), self.files.changes.clone());
        cx.spawn_in(window, async move |this, cx| {
            let ran = cx.background_executor().spawn({
                let (vault, unsaved) = (vault.clone(), unsaved.clone());
                async move {
                    let open: Vec<&str> = unsaved.iter().map(String::as_str).collect();
                    rename.run(&vault, &open).map(|done| (rename, done))
                }
            });
            let (rename, mut done) = match ran.await {
                Ok(ran) => ran,
                Err(why) => {
                    here::update(&this, cx, |this, _, cx| this.fail(why, cx));
                    return;
                }
            };
            let mut edited = Vec::new();
            let mut closed = Vec::new();
            for path in unsaved {
                let is_edited = Cell::new(false);
                // As its text is now, wherever the links are in it.
                let change = |text: &str| {
                    let changes = rename.changes(&path, text);
                    is_edited.set(is_edited.get() || !changes.is_empty());
                    applied(text, &changes)
                };
                let file = vault.root().join(&path);
                let is_open = cx.update(|_, cx| changes(&file, &change, cx)).unwrap_or(false);
                match is_open {
                    true if is_edited.get() => edited.push(path),
                    true => {}
                    // Closed meanwhile: its file is as any other's.
                    false => closed.push(path),
                }
            }
            let done = cx.background_executor().spawn({
                let (vault, from, to) = (vault.clone(), from.clone(), to.clone());
                async move {
                    for path in closed {
                        let change = |text: &str| {
                            Ok::<_, Infallible>(applied(text, &rename.changes(&path, text)))
                        };
                        match vault.edit(&path, change) {
                            Ok(Ok((before, after))) if before != after => {
                                done.written.push(Rewritten { path, before, after });
                            }
                            Ok(_) => {}
                            Err(why) => done.failed.push((path, why)),
                        }
                    }
                    if let Some(kept) = kept {
                        let label = format!("Moved “{}” to {to}", vault::title(&from));
                        let written = done.written.iter().map(Written::from).collect();
                        let now = Timestamp::now();
                        let it = Done::new(&label, &vault, now, written).moving(&from, &to);
                        // Without it the move stands: it only can't be put back.
                        let _ = kept.keep(&it, now);
                    }
                    done
                }
            });
            let done = done.await;
            here::update(&this, cx, |this, window, cx| {
                let folders: Vec<String> = this
                    .open
                    .iter()
                    .filter(|it| names::is_within(it, &from))
                    .map(|it| format!("{to}{}", &it[from.len()..]))
                    .collect();
                this.open.extend(folders);
                this.reveal(&to, cx);
                this.read_again(cx);
                let places = [vault.root().join(&from), vault.root().join(&to)];
                follow(moved, places, window, cx);
                let written = done.written.iter().map(|it| &*it.path);
                let written: Vec<&str> = written.chain(edited.iter().map(String::as_str)).collect();
                if let Some(why) = half_written(&written, &done.failed) {
                    this.fail(why, cx);
                } else if canvases > 0 {
                    let (it, they) = match canvases {
                        1 => ("1 canvas".to_owned(), "its card loses it"),
                        number => (format!("{number} canvases"), "their cards lose it"),
                    };
                    this.fail(format!("{it} showed it: Overterm writes no canvas, so {they}."), cx);
                }
            });
        })
        .detach();
        Ok(())
    }

    // The trash.

    pub fn ask_to_trash(&mut self, line: &Line, window: &mut Window, cx: &mut Context<Self>) {
        self.failed = None;
        let Some(book) = self.book() else { return };
        let shown = book.read(cx);
        let Some(vault) = shown.vault.clone() else { return };
        let place = vault.root().join(&line.path);
        let open = self.open_files(&place, window, cx);
        let unsaved: Vec<String> = open
            .iter()
            .filter(|it| it.is_unsaved)
            .map(|it| format!("“{}”", it.file.file_name().unwrap_or_default().to_string_lossy()))
            .collect();
        let links = book.read(cx).index.trash_warning(&line.path, NAMED);
        let (question, detail) = question(line, &unsaved, links.as_deref());
        let answers =
            [if cfg!(windows) { "Move to Recycle Bin" } else { "Move to Trash" }, "Cancel"];
        let answer = window.prompt(PromptLevel::Warning, &question, Some(&detail), &answers, cx);
        let (path, trash) = (line.path.clone(), self.hub.read(cx).platform.trash());
        cx.spawn_in(window, async move |this, cx| {
            if !matches!(answer.await, Ok(0)) {
                return;
            }
            let put =
                cx.background_executor().spawn(async move { vault.put_away(&path, &trash) }).await;
            here::update(&this, cx, |this, window, cx| {
                match put {
                    Ok(_) => gone(open, window, cx),
                    Err(why) => this.fail(why, cx),
                }
                this.read_again(cx);
            });
        })
        .detach();
    }

    // Tasks.

    /// Ticks a task of a list where it is written. In a note with changes nobody
    /// saved it is the person's to tick: it is opened there.
    pub fn tick(&mut self, task: &TaskLine, window: &mut Window, cx: &mut Context<Self>) {
        self.failed = None;
        let Some(vault) = self.book().and_then(|it| it.read(cx).vault.clone()) else { return };
        let place = vault.root().join(&task.path);
        if self.open_files(&place, window, cx).iter().any(|it| it.is_unsaved) {
            let name = vault::title(&task.path);
            self.fail(format!("“{name}” has unsaved changes: tick it there."), cx);
            return self.open_at(&task.path, task.line, window, cx);
        }
        let (kept, task) = (self.kept(cx), task.clone());
        let ticked = cx.background_executor().spawn(async move {
            let name = vault::title(&task.path).to_owned();
            let moved = || {
                format!(
                    "“{}” is no longer in “{name}” as it was: the note changed since it was read. Open the note to tick it there.",
                    task.words
                )
            };
            let done = vault.edit(&task.path, |text| {
                let change = writing::tick(text, task.line, Some(&task.words)).ok_or(())?;
                let mut text = text.to_owned();
                text.replace_range(change.range, &change.text);
                Ok(text)
            });
            let (before, after) =
                done.map_err(|why| why.to_string())?.map_err(|()| moved())?;
            if let Some(kept) = kept {
                let now = Timestamp::now();
                let written = vec![Written::new(&task.path, &before, &after)];
                let label = format!("Ticked a task in “{name}”");
                let _ = kept.keep(&Done::new(&label, &vault, now, written), now);
            }
            Ok::<_, String>(())
        });
        cx.spawn_in(window, async move |this, cx| {
            let ticked = ticked.await;
            here::update(&this, cx, |this, _, cx| {
                if let Err(why) = ticked {
                    this.fail(why, cx);
                }
                this.read_again(cx);
            });
        })
        .detach();
    }

    // What was written before.

    /// Where a changed note's text from before goes; none when the person wants
    /// none kept.
    pub(crate) fn kept(&self, cx: &App) -> Option<Kept> {
        let hub = self.hub.read(cx);
        hub.wishes.keeps.then(|| hub.kept())
    }

    /// Asks, then puts back the last thing Overterm wrote into closed notes.
    pub fn ask_to_revert(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.failed = None;
        let Some(kept) = self.kept(cx) else {
            return self.fail(
                "Overterm keeps no copy of what it writes into notes — Settings ▸ Notes ▸ Keep a copy before Overterm changes a closed note.",
                cx,
            );
        };
        let found = cx.background_executor().spawn({
            let kept = kept.clone();
            async move {
                let done = kept.last(Timestamp::now())?;
                let vault = Vault::new(&done.root);
                let refusal = done.refusal(&vault);
                Some((done, vault, refusal))
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let Some((done, vault, refusal)) = found.await else {
                let says = "Overterm hasn’t changed a closed note lately.";
                here::update(&this, cx, |this, _, cx| this.fail(says, cx));
                return;
            };
            if let Some(why) = refusal {
                here::update(&this, cx, |this, _, cx| this.fail(why, cx));
                return;
            }
            // One with changes nobody saved would be written over them.
            let paths = done.written.iter().map(|it| &it.path);
            let paths = paths.chain(done.moved.as_ref().map(|it| &it.1));
            let paths: Vec<PathBuf> = paths.map(|it| done.root.join(it)).collect();
            let is_free = here::update(&this, cx, |this, window, cx| {
                let open = paths.iter().flat_map(|it| this.open_files(it, window, cx));
                let Some(open) = open.into_iter().find(|it| it.is_unsaved) else { return true };
                let name = open.file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                this.fail(format!("“{name}” is open with edits not saved."), cx);
                false
            });
            if is_free != Some(true) {
                return;
            }
            let detail = done.question(Timestamp::now());
            let answer = here::update(&this, cx, |_, window, cx| {
                let question = "Undo Overterm’s last change to your notes?";
                let answers = ["Put Back", "Cancel"];
                window.prompt(PromptLevel::Warning, question, Some(&detail), &answers, cx)
            });
            let Some(answer) = answer else { return };
            if !matches!(answer.await, Ok(0)) {
                return;
            }
            let put = cx
                .background_executor()
                .spawn(async move { kept.put_back(&done, &vault, Timestamp::now()) })
                .await;
            here::update(&this, cx, |this, _, cx| {
                if let Err(why) = put {
                    this.fail(why, cx);
                }
                this.read_again(cx);
            });
        })
        .detach();
    }
}

/// Where a new one comes, as its sheet says it.
pub(crate) fn place_words(folder: &str, vault: &str) -> String {
    format!("In {}", if folder.is_empty() { vault } else { folder })
}

/// The daily note nearest to `file`'s day, or to today, on one side of it.
fn beside(
    vault: &Vault,
    notes: &[&vault::Item],
    file: Option<&Path>,
    today: Date,
    is_after: bool,
) -> Option<String> {
    let settings = vault.settings();
    let days = template::daily_notes(notes.iter().map(|it| &*it.path), settings);
    let open = file.and_then(|it| vault.path_of(it));
    let day = open.and_then(|it| template::day_of(&it, settings)).unwrap_or(today);
    template::beside(day, is_after, &days).map(ToOwned::to_owned)
}

/// Tells every window that has one of them open where they are now.
fn follow(open: Vec<OpenFile>, places: [PathBuf; 2], window: &Window, cx: &mut App) {
    in_their_windows(open, window, cx, move |it, open, window, cx| {
        it.moved(open, [&places[0], &places[1]], window, cx);
    });
}

fn gone(open: Vec<OpenFile>, window: &Window, cx: &mut App) {
    in_their_windows(open, window, cx, |it, open, window, cx| it.gone(open, window, cx));
}

fn in_their_windows(
    open: Vec<OpenFile>,
    window: &Window,
    cx: &mut App,
    does: impl Fn(&mut Workspace, &[OpenFile], &mut Window, &mut Context<Workspace>) + 'static,
) {
    if open.is_empty() {
        return;
    }
    // Once this window is done with what it does: it may be one of them.
    window.defer(cx, move |_, cx| {
        cx.defer(move |cx| {
            for handle in overterm_window::windows(cx) {
                let _ = handle.update(cx, |it, window, cx| {
                    let has = |file: &&OpenFile| it.items().any(|(pane, _)| pane == file.pane);
                    let own: Vec<OpenFile> = open.iter().filter(has).cloned().collect();
                    if !own.is_empty() {
                        does(it, &own, window, cx);
                    }
                });
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_keeps_the_kind_of_file_it_is() {
        let to =
            |path: &str, name: &str| renamed(path, name).map(|it| it.map_err(|it| it.to_string()));
        assert_eq!(to("a/Plan.md", "Plan"), None);
        assert_eq!(to("a/Plan.md", "Idea"), Some(Ok("a/Idea.md".into())));
        assert_eq!(to("a/Plan.md", "Idea.md"), Some(Ok("a/Idea.md".into())));
        assert_eq!(to("photo.png", "sea.png"), Some(Ok("sea.png".into())));
        assert_eq!(to("a/b", "c"), Some(Ok("a/c".into())));
        assert!(matches!(to("a/Plan.md", "../out"), Some(Err(_))));
        assert!(matches!(to("a/Plan.md", ""), Some(Err(_))));
    }

    #[test]
    fn what_is_lost_is_said() {
        let line = Line {
            path: "a/Plan.md".into(),
            kind: Kind::Note,
            title: "Plan".into(),
            depth: 1,
            is_open: false,
            is_away: false,
            folder: None,
        };
        let (asks, says) = question(&line, &["“Plan.md”".into()], Some("1 note links to it."));
        assert_eq!(asks, format!("Move “Plan.md” to the {TRASH}?"));
        assert_eq!(
            says,
            format!(
                "You can put it back from the {TRASH}. Unsaved changes to “Plan.md” will be lost. 1 note links to it."
            )
        );
    }
}
