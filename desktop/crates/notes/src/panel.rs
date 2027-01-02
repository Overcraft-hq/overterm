//! The panel while it is on screen: which vault it shows, what of it, and what
//! the person picked in it.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui::{
    AnyView, App, Context, Entity, FocusHandle, ScrollStrategy, Subscription,
    UniformListScrollHandle, WeakEntity, Window, prelude::*,
};
use jiff::ZonedDateTime;
use overterm_field::{Field, FieldColors, FieldEvent, here};
use overterm_git::review::Source;
use overterm_platform::{Folder, checkout_of};
use overterm_window::{
    About, BranchNote, ChromeTheme, Front, Icon, Node, Panel, PanelCommand, Selected, Stands,
    Workspace,
};

use crate::about::Reviews;
use crate::book::{Book, lets_go};
use crate::diagrams::{Diagrams, Of};
use crate::drawn::{Format, Picture};
use crate::hub::{Notes, TagAsked};
use crate::inside::Inside;
use crate::quick::{Choice, Quick};
use crate::reviewed::Pulls;
use crate::rows::{self, Line};
use crate::sides::{self, Asked, Side, SideLine};

pub static NOTES: About = About {
    id: "notes",
    name: "Notes",
    icon: Icon::NOTES,
    key: Some(("alt-cmd-n", "ctrl-shift-x n")),
    stands: Stands::Beside,
    commands: &[
        PanelCommand {
            id: DAILY,
            title: "Today’s Note",
            key: Some(("alt-cmd-t", "ctrl-shift-x shift-t")),
        },
        PanelCommand { id: BEFORE, title: "Previous Daily Note", key: None },
        PanelCommand { id: AFTER, title: "Next Daily Note", key: None },
        PanelCommand { id: NEW, title: "New Note…", key: None },
        PanelCommand { id: QUICK, title: "Quick Note…", key: None },
        PanelCommand { id: BRANCH, title: "Note for This Branch", key: None },
        PanelCommand { id: REVIEW, title: "Review Note for This Pull Request", key: None },
        PanelCommand { id: POST, title: "Post Review Note as a Comment…", key: None },
        PanelCommand { id: OUTPUT, title: "Last Command’s Output to Today’s Note", key: None },
        PanelCommand { id: ASK, title: "Ask an Agent About This Note…", key: None },
        PanelCommand { id: HISTORY, title: "This Note’s Git History", key: None },
        PanelCommand { id: LIVE, title: "Live Preview", key: None },
        PanelCommand { id: PRINT, title: "Print Note…", key: None },
        PanelCommand { id: EXPORT, title: "Export Note as PDF…", key: None },
        PanelCommand { id: COPY_PNG, title: "Copy Drawing as PNG", key: None },
        PanelCommand { id: COPY_SVG, title: "Copy Drawing as SVG", key: None },
        PanelCommand { id: EXPORT_DRAWING, title: "Export Drawing…", key: None },
        PanelCommand { id: DRAW_STACK, title: "Draw This Compose Stack", key: None },
        PanelCommand { id: DRAW_PLAN, title: "Draw This Terraform Plan", key: None },
        PanelCommand { id: DRAW_TREE, title: "Draw This Kubernetes Tree", key: None },
        PanelCommand { id: REVERT, title: "Undo Overterm’s Last Note Change…", key: None },
    ],
};

const DAILY: &str = "notes.daily";
const BEFORE: &str = "notes.previousDaily";
const AFTER: &str = "notes.nextDaily";
const NEW: &str = "notes.new";
const QUICK: &str = "notes.quickNote";
const BRANCH: &str = "notes.branchNote";
const REVIEW: &str = "notes.reviewNote";
const POST: &str = "notes.postReviewNote";
const OUTPUT: &str = "notes.outputToDaily";
const ASK: &str = "notes.askAgent";
const HISTORY: &str = "notes.gitHistory";
const PRINT: &str = "notes.print";
const EXPORT: &str = "notes.exportPDF";
const COPY_PNG: &str = "notes.copyDrawingPNG";
const COPY_SVG: &str = "notes.copyDrawingSVG";
const EXPORT_DRAWING: &str = "notes.exportDrawing";
const DRAW_STACK: &str = "notes.drawCompose";
const DRAW_PLAN: &str = "notes.drawPlan";
const DRAW_TREE: &str = "notes.drawKubeTree";
const LIVE: &str = "notes.livePreview";
const REVERT: &str = "notes.revertLastChange";

/// Opens a file at a line, from 0, wherever it is open already.
pub type OpensAt = Rc<dyn Fn(&Path, usize, &mut Window, &mut App)>;

/// Changes the text of a file as an edit of it where it is open, in whatever window:
/// each that has changes not saved, or else one. False when it is open in none. Asked
/// while no window is at work.
pub type ChangesOpen = Rc<dyn Fn(&Path, &dyn Fn(&str) -> String, &mut App) -> bool>;

/// What is open in front of a window, as it is there now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Written {
    pub text: String,
    /// What is selected of it; empty where nothing is.
    pub selected: String,
}

/// The text of the file in front, saved or not. None where it isn't one with a text, or
/// that isn't read yet.
pub type ReadsFront = Rc<dyn Fn(&Workspace, &App) -> Option<Written>>;

/// Prints the note in front, from its reading view: as the person says in the system's own
/// sheet, or into a file as a PDF.
pub type Prints = Rc<dyn Fn(&Workspace, Option<PathBuf>, &mut Window, &mut Context<Workspace>)>;

/// Makes a picture of the drawing in front, for the clipboard or a file.
pub type Pictures = Rc<dyn Fn(&Workspace, Picture, &mut Window, &mut Context<Workspace>)>;

/// Has the text of the note in front drawn as what it says, or as it is written again.
pub type TurnsLive = Rc<dyn Fn(&Workspace, &mut Window, &mut Context<Workspace>)>;

/// Lays the window's search over it, for what the notes of a vault say of some words.
pub type Searches =
    Rc<dyn Fn(&mut Workspace, Inside, String, &mut Window, &mut Context<Workspace>)>;

/// What only the app can do with the files that are open, and with its window.
#[derive(Clone)]
pub struct OpenFiles {
    pub opens: OpensAt,
    pub changes: ChangesOpen,
    pub reads: ReadsFront,
    pub prints: Prints,
    pub pictures: Pictures,
    pub turns_live: TurnsLive,
    pub searches: Searches,
}

/// The panel as a window has it.
#[derive(Clone)]
pub struct NotesPanel(pub(crate) Entity<Shown>);

impl NotesPanel {
    pub fn new(
        hub: Entity<Notes>,
        files: OpenFiles,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Self {
        let workspace = cx.weak_entity();
        Self(cx.new(|cx| Shown::new(hub, files, workspace, window, cx)))
    }

    /// Who shows what changed in a note's repository: the review page.
    pub fn on_review(
        &self,
        opens: impl Fn(PathBuf, Source, &mut Window, &mut App) + 'static,
        cx: &mut App,
    ) {
        self.0.update(cx, |it, _| it.reviews = Some(Rc::new(opens)));
    }

    /// The window's pane of a pull request, for the review notes.
    pub fn on_pull_request(&self, pulls: Pulls, cx: &mut App) {
        self.0.update(cx, |it, _| it.pulls = Some(pulls));
    }

    /// What the window's other pages hold that can be drawn.
    pub fn on_diagrams(&self, diagrams: Diagrams, cx: &mut App) {
        self.0.update(cx, |it, _| it.diagrams = Some(diagrams));
    }
}

impl Panel for NotesPanel {
    fn about(&self) -> &'static About {
        &NOTES
    }

    fn view(&self) -> AnyView {
        self.0.clone().into()
    }

    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.0.read(cx).focus.clone()
    }

    fn set_shown(&self, shown: bool, _: &mut Window, cx: &mut App) {
        self.0.update(cx, |it, cx| it.set_shown(shown, cx));
    }

    fn look_at(&self, front: &Front, _: &mut Window, cx: &mut App) {
        self.0.update(cx, |it, cx| it.look_at(front, cx));
    }

    fn apply(&self, theme: &ChromeTheme, cx: &mut App) {
        self.0.update(cx, |it, cx| it.apply(theme, cx));
    }

    fn run(&self, command: &'static str, window: &mut Window, cx: &mut App) {
        // The window is at work: what is asked of it waits until it is done.
        let panel = self.0.downgrade();
        window.defer(cx, move |window, cx| {
            let _ = panel.update(cx, |it, cx| {
                it.look_at_window(cx);
                match command {
                    DAILY => it.open_daily(window, cx),
                    BEFORE => it.step_daily(false, window, cx),
                    AFTER => it.step_daily(true, window, cx),
                    QUICK => it.ask_quick(window, cx),
                    BRANCH => it.open_branch_note(window, cx),
                    REVIEW => it.open_review_note(window, cx),
                    POST => it.post_review_note(window, cx),
                    OUTPUT => it.keep_output(window, cx),
                    ASK => it.ask_about_note(window, cx),
                    HISTORY => it.show_history(window, cx),
                    LIVE => it.turn_live(window, cx),
                    PRINT => it.print(window, cx),
                    EXPORT => it.export(window, cx),
                    COPY_PNG => it.copy_drawing(Format::Png, window, cx),
                    COPY_SVG => it.copy_drawing(Format::Svg, window, cx),
                    EXPORT_DRAWING => it.export_drawing(window, cx),
                    DRAW_STACK => it.draw(Of::Stack, window, cx),
                    DRAW_PLAN => it.draw(Of::Plan, window, cx),
                    DRAW_TREE => it.draw(Of::Tree, window, cx),
                    NEW => it.ask_new_note(None, None, window, cx),
                    REVERT => it.ask_to_revert(window, cx),
                    _ => {}
                }
            });
        });
    }

    /// A line of the tree each, `note.<its path in the vault>`.
    fn nodes(&self, cx: &App) -> Vec<Node> {
        let panel = self.0.read(cx);
        let node = |line: &Line| {
            let kind = format!("{:?}", line.kind).to_lowercase();
            let node = Node::new("row").id(&node_id(line)).state(&kind).text(&line.title);
            let is_current = panel.current.as_ref() == Some(&line.path);
            if is_current { node.state("current") } else { node }
        };
        panel.lines.iter().map(node).collect()
    }

    fn press(&self, id: &str, window: &mut Window, cx: &mut App) -> Option<Result<(), String>> {
        let line = self.0.read(cx).lines.iter().find(|it| node_id(it) == id).cloned()?;
        let panel = self.0.downgrade();
        window.defer(cx, move |window, cx| {
            let _ = panel.update(cx, |it, cx| it.press(&line, window, cx));
        });
        Some(Ok(()))
    }

    fn branch_note(&self, repository: &str, branch: &str, cx: &App) -> Option<BranchNote> {
        self.0.read(cx).hub.read(cx).branch_note(repository, branch, cx)
    }

    fn takes_text(&self, cx: &App) -> Option<&'static str> {
        let hub = self.0.read(cx).hub.read(cx);
        hub.vault().map(|_| "To Note")
    }

    fn take_text(&self, selected: Selected, window: &mut Window, cx: &mut App) {
        let panel = self.0.downgrade();
        window.defer(cx, move |window, cx| {
            let _ = panel.update(cx, |it, cx| it.keep(selected, window, cx));
        });
    }
}

fn node_id(line: &Line) -> String {
    format!("note.{}", line.path)
}

/// The vault shown, and that it is listened to.
struct Showing {
    book: Entity<Book>,
    _hears: Subscription,
}

pub(crate) struct Shown {
    pub hub: Entity<Notes>,
    pub window: WeakEntity<Workspace>,
    pub files: OpenFiles,
    pub reviews: Option<Reviews>,
    pub pulls: Option<Pulls>,
    pub diagrams: Option<Diagrams>,
    /// One of them is being made.
    pub is_drawing: bool,
    pub theme: ChromeTheme,
    pub focus: FocusHandle,
    pub scroll: UniformListScrollHandle,
    is_shown: bool,
    pub front: Front,
    /// A checkout's `docs/` in the vault's place.
    pub docs: Option<PathBuf>,
    showing: Option<Showing>,
    /// The notes of the branches, and which one is in front.
    branches: Option<Showing>,
    branch: Option<(String, String)>,
    /// The tree as it is drawn.
    pub lines: Vec<Line>,
    pub open: HashSet<String>,
    pub selected: Option<String>,
    pub filter: Entity<Field>,
    /// Only a tag's notes.
    pub tag: Option<String>,
    /// The note in front, by the vault's path, and the last that was.
    pub current: Option<String>,
    pub subject: Option<String>,
    pub side: Option<Side>,
    pub side_lines: Vec<SideLine>,
    pub is_vaults: bool,
    pub task_filter: Entity<Field>,
    pub folded: HashSet<String>,
    pub all_tasks: bool,
    /// What didn't work, until something else is done.
    pub failed: Option<String>,
    /// The name asked for over the window.
    pub sheet: Option<(Entity<crate::sheet::Sheet>, Subscription)>,
    /// The field of a quick line, and what was chosen for the last one.
    pub quick: Option<(Entity<Quick>, Subscription)>,
    pub quick_choice: Choice,
    #[cfg(target_os = "macos")]
    pub quick_look: Option<crate::quick_look::QuickLook>,
    _hears: Vec<Subscription>,
}

impl Shown {
    fn new(
        hub: Entity<Notes>,
        files: OpenFiles,
        workspace: WeakEntity<Workspace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let filter = cx.new(|cx| Field::new("Filter by name", cx));
        let task_filter = cx.new(|cx| Field::new("Filter tasks", cx));
        lets_go(cx, Self::book);
        lets_go(cx, |it| it.branches.as_ref().map(|it| it.book.clone()));
        let of_window = workspace.upgrade().map(|it| {
            // Of the vault too: what its settings say has come by then.
            cx.observe(&it, |this, _, cx| this.follow_branch(cx))
        });
        let mut hears = vec![
            cx.observe(&hub, |this, _, cx| {
                this.choose_book(cx);
                this.follow_branch(cx);
            }),
            here::subscribe(&hub, window, cx, |this, _, asked: &TagAsked, window, cx| {
                if asked.window == window.window_handle().window_id() {
                    this.tag = Some(asked.tag.clone());
                    this.lay(cx);
                }
            }),
            here::subscribe(&filter, window, cx, Self::filter_said),
            here::subscribe(&task_filter, window, cx, Self::task_filter_said),
        ];
        hears.extend(of_window);
        Self {
            hub,
            window: workspace,
            files,
            reviews: None,
            pulls: None,
            diagrams: None,
            is_drawing: false,
            theme: ChromeTheme::default(),
            focus: cx.focus_handle(),
            scroll: UniformListScrollHandle::new(),
            is_shown: false,
            front: Front::default(),
            docs: None,
            showing: None,
            branches: None,
            branch: None,
            lines: Vec::new(),
            open: HashSet::new(),
            selected: None,
            filter,
            tag: None,
            current: None,
            subject: None,
            side: Some(Side::Links),
            side_lines: Vec::new(),
            is_vaults: false,
            task_filter,
            folded: HashSet::new(),
            all_tasks: false,
            failed: None,
            sheet: None,
            quick: None,
            quick_choice: Choice::default(),
            #[cfg(target_os = "macos")]
            quick_look: None,
            _hears: hears,
        }
    }

    fn apply(&mut self, theme: &ChromeTheme, cx: &mut Context<Self>) {
        self.theme = *theme;
        let selection = theme.accent.opacity(0.4);
        let colors = FieldColors { text: theme.text, dim: theme.text3, selection };
        for field in [&self.filter, &self.task_filter] {
            field.update(cx, |it, _| it.colors = colors);
        }
        cx.notify();
    }

    fn set_shown(&mut self, shown: bool, cx: &mut Context<Self>) {
        self.is_shown = shown;
        let id = cx.entity_id();
        if shown {
            self.choose_book(cx);
            if let Some(book) = self.book() {
                book.update(cx, |it, cx| it.show(id, true, cx));
            }
            self.find_current(cx);
        } else {
            self.failed = None;
            #[cfg(target_os = "macos")]
            self.close_quick_look(cx);
            if let Some(book) = self.book() {
                book.update(cx, |it, cx| it.show(id, false, cx));
            }
        }
    }

    pub fn is_shown(&self) -> bool {
        self.is_shown
    }

    pub fn book(&self) -> Option<Entity<Book>> {
        self.showing.as_ref().map(|it| it.book.clone())
    }

    /// The vault to show, by the settings and what was picked; the one that was
    /// shown before reads no more for this window.
    pub fn choose_book(&mut self, cx: &mut Context<Self>) {
        let is_on = self.hub.read(cx).wishes.is_on;
        let wanted = match &self.docs {
            _ if !is_on => None,
            Some(checkout) => {
                let checkout = checkout.clone();
                Some(self.hub.update(cx, |it, cx| it.docs(&checkout, cx)))
            }
            None => self.hub.read(cx).vault(),
        };
        if self.book() == wanted {
            return cx.notify();
        }
        let id = cx.entity_id();
        if let Some(before) = self.showing.take() {
            before.book.update(cx, |it, cx| it.show(id, false, cx));
        }
        self.open.clear();
        self.folded.clear();
        (self.selected, self.tag, self.current, self.subject) = (None, None, None, None);
        (self.failed, self.all_tasks) = (None, false);
        self.showing = wanted.map(|book| {
            let hears = cx.observe(&book, |this, _, cx| {
                this.find_current(cx);
                this.lay(cx);
            });
            Showing { book, _hears: hears }
        });
        if let Some(book) = self.book().filter(|_| self.is_shown) {
            book.update(cx, |it, cx| it.show(id, true, cx));
        }
        self.find_current(cx);
        self.lay(cx);
    }

    fn look_at(&mut self, front: &Front, cx: &mut Context<Self>) {
        self.front = front.clone();
        self.find_current(cx);
        self.lay(cx);
    }

    /// The branches' notes are read as long as the tab in front is on a branch: the strip
    /// says that it has one, whichever panel is shown.
    fn follow_branch(&mut self, cx: &mut Context<Self>) {
        let Some(window) = self.window.upgrade() else { return };
        let front = window.read(cx).front_branch();
        let front = front.map(|(it, branch)| (it.to_owned(), branch.to_owned()));
        let wanted = self.hub.read(cx).branches().filter(|_| front.is_some());
        let is_other = std::mem::replace(&mut self.branch, front) != self.branch;
        let id = cx.entity_id();
        if self.branches.as_ref().map(|it| &it.book) == wanted.as_ref() {
            // Its folder wasn't there to be followed: it may be by now.
            if let Some(book) = wanted.filter(|it| is_other && it.read(cx).problem.is_some()) {
                book.update(cx, |it, cx| it.read(cx));
            }
            return;
        }
        if let Some(before) = self.branches.take() {
            before.book.update(cx, |it, cx| it.show(id, false, cx));
        }
        self.branches = wanted.map(|book| {
            let hears = cx.observe(&book, |this, _, cx| this.tell_branch(cx));
            book.update(cx, |it, cx| it.show(id, true, cx));
            Showing { book, _hears: hears }
        });
        self.tell_branch(cx);
    }

    fn tell_branch(&self, cx: &mut Context<Self>) {
        let _ = self.window.update(cx, |_, cx| cx.notify());
    }

    /// What is in front, asked of the window: it tells the panel only while that is on
    /// screen.
    fn look_at_window(&mut self, cx: &mut Context<Self>) {
        let Some(window) = self.window.upgrade() else { return };
        let window = window.read(cx);
        let front = Front {
            directory: window.directory().map(Path::to_owned),
            file: window.front_item().map(|it| it.file(cx)),
        };
        if front != self.front {
            self.look_at(&front, cx);
        }
    }

    /// Which note of the vault is in front; a new one is shown in the tree.
    fn find_current(&mut self, cx: &mut Context<Self>) {
        let vault = self.book().and_then(|it| it.read(cx).vault.clone());
        let file = self.front.file.as_ref();
        let current = vault.zip(file).and_then(|(vault, file)| vault.path_of(file));
        let current = current.filter(|it| !it.is_empty());
        if current == self.current {
            return;
        }
        self.current = current;
        if let Some(path) = self.current.clone() {
            self.subject = Some(path.clone());
            self.reveal(&path, cx);
        }
    }

    /// Opens the folders on the way to it, and selects it.
    pub fn reveal(&mut self, path: &str, cx: &mut Context<Self>) {
        self.open.extend(rows::above(path).map(ToOwned::to_owned));
        self.selected = Some(path.to_owned());
        self.lay(cx);
        self.show_selection();
    }

    pub fn show_selection(&self) {
        if let Some(at) = self.at() {
            self.scroll.scroll_to_item(at, ScrollStrategy::Nearest);
        }
    }

    /// The selected line.
    pub fn at(&self) -> Option<usize> {
        let selected = self.selected.as_ref()?;
        self.lines.iter().position(|it| it.path == *selected)
    }

    pub fn query(&self, cx: &App) -> String {
        self.filter.read(cx).text().trim().to_owned()
    }

    /// The lines anew, after whatever may have made others of them.
    pub fn lay(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        let Some(book) = self.book() else {
            (self.lines, self.side_lines) = (Vec::new(), Vec::new());
            return;
        };
        let query = self.query(cx);
        let book = book.read(cx);
        let tagged: Option<HashSet<String>> = self
            .tag
            .as_ref()
            .map(|tag| book.index.tagged(tag).into_iter().map(ToOwned::to_owned).collect());
        let tree = book.tree.as_ref();
        self.lines = tree
            .map(|it| rows::lines(&it.root, &query, &self.open, tagged.as_ref()))
            .unwrap_or_default();
        let Some(side) = self.side.filter(|_| tree.is_some()) else {
            self.side_lines = Vec::new();
            return;
        };
        let asked = Asked {
            subject: self.current.as_deref().or(self.subject.as_deref()),
            is_in_front: self.current.is_some(),
            tag: self.tag.as_deref(),
            is_vaults: self.is_vaults,
            query: self.task_filter.read(cx).text(),
            folded: Some(&self.folded),
            all: self.all_tasks,
        };
        self.side_lines = sides::lines(side, &book.index, &asked, ZonedDateTime::now().date());
    }

    /// The checkout in front that has a `docs/`, found on the disk.
    pub fn docs_offered(&self, cx: &Context<Self>) -> gpui::Task<Option<PathBuf>> {
        let Some(directory) = self.front.directory.clone() else {
            return gpui::Task::ready(None);
        };
        let platform = self.hub.read(cx).platform.clone();
        cx.background_executor().spawn(async move {
            let home = platform.folders().path(Folder::Home);
            let checkout = checkout_of(&directory, Some(home));
            let is_one = checkout.join(".git").exists() && checkout.join("docs").is_dir();
            is_one.then_some(checkout)
        })
    }

    fn filter_said(
        &mut self,
        field: &Entity<Field>,
        event: &FieldEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            FieldEvent::Changed => {
                // Another list: nobody stands on a line of it yet.
                let is_free = self.query(cx).is_empty();
                self.selected = self.current.clone().filter(|_| is_free);
                self.lay(cx);
            }
            // The line stood on, else the first that isn't a folder: a match has those
            // it is in above it.
            FieldEvent::Entered(_) => {
                let first = || self.lines.iter().position(|it| !it.is_folder());
                let at = self.at().or_else(first).or((!self.lines.is_empty()).then_some(0));
                if let Some(line) = at.and_then(|at| self.lines.get(at)).cloned() {
                    self.selected = Some(line.path.clone());
                    self.press(&line, window, cx);
                }
            }
            FieldEvent::Escaped => {
                if self.query(cx).is_empty() {
                    window.focus(&self.focus, cx);
                }
                field.update(cx, |it, cx| it.set_text("", cx));
                self.lay(cx);
            }
            event => self.field_said(field, event, cx),
        }
    }

    fn task_filter_said(
        &mut self,
        field: &Entity<Field>,
        event: &FieldEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            FieldEvent::Changed => self.lay(cx),
            FieldEvent::Entered(_) => {}
            FieldEvent::Escaped => {
                window.focus(&self.focus, cx);
                field.update(cx, |it, cx| it.set_text("", cx));
                self.lay(cx);
            }
            event => self.field_said(field, event, cx),
        }
    }

    /// A field's clipboard is the window's.
    pub fn field_said(&self, field: &Entity<Field>, event: &FieldEvent, cx: &mut Context<Self>) {
        let _ = self.window.update(cx, |it, cx| it.field_said(field, event, cx));
    }

    /// The window that this is in, once this is done being changed: what is
    /// asked of it may come back here.
    pub fn ask(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
        does: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static,
    ) {
        let workspace = self.window.clone();
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| does(it, window, cx));
        });
    }
}
