//! The search as it lies over the window: the field and its switches, the scopes with
//! their counts, the line that says why nothing shows, the rows and the keys.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use gpui::accesskit::Role;
use gpui::{
    App, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, FontWeight,
    KeyDownEvent, MouseDownEvent, Pixels, Render, ScrollHandle, SharedString, Stateful,
    Subscription, Task, WeakEntity, Window, deferred, div, prelude::*, px,
};
use overterm_e2e::Node;
use overterm_field::{Field, FieldColors, FieldEvent, here};
use overterm_layout::FilePlace;
use overterm_search::checkout::{ContentMatch, Options, ranked};
use overterm_search::panes::{PaneMatch, Source, matches};
use overterm_search::spotlight::{
    FILE_KEYS_HINT, REFINE_TITLE, Results, Row, Scope, count_label, insertion, rows, status,
};
use overterm_terminal::TerminalPane;
use overterm_window::{ChromeTheme, Workspace, over_card, over_field, over_ground, over_keys};

use crate::notes::{InNotes, most};
use crate::read::{Listing, Reader, count_in, limits_for};
use crate::{Asked, LINES, Opening, Other};

const WIDE: Pixels = px(680.0);
const HIGH: Pixels = px(460.0);
const ROW: Pixels = px(40.0);
/// Typing settles before git is asked.
const SETTLE: Duration = Duration::from_millis(150);
/// The scopes in ⇥'s order, where there are no notes to look in.
const WITHOUT_NOTES: [Scope; 4] = [Scope::All, Scope::Files, Scope::Terminal, Scope::Tabs];

pub(crate) const LISTING_FAILED: &str = "Couldn't list the files (git failed)";
pub(crate) const SEARCH_FAILED: &str = "Couldn't search the files (git failed)";

const MAC: bool = cfg!(target_os = "macos");

/// How far the checkout's file list got.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Files {
    NoRoot,
    Reading,
    NotACheckout,
    Failed,
    Read,
}

/// A pane's text, to be read beside the interface.
type Printed = Box<dyn FnOnce() -> Option<String> + Send>;
/// What a row does once the search is gone.
type Done = Box<dyn FnOnce(&mut Window, &mut App)>;

/// How a row is taken: ↩, ⌥↩ or ⌘↩.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Choice {
    Open,
    InsertPath,
    OpenElsewhere,
}

pub struct Spotlight {
    workspace: WeakEntity<Workspace>,
    theme: ChromeTheme,
    reader: Option<Reader>,
    notes: Option<InNotes>,
    field: Entity<Field>,
    root: Option<PathBuf>,
    folder: Option<PathBuf>,
    terminal: Option<Entity<TerminalPane>>,
    others: Vec<Other>,
    scope: Scope,
    options: Options,
    listing: Files,
    files: Arc<Vec<String>>,
    /// What the terminal in front printed, once read.
    front: Option<Arc<String>>,
    /// The other panes' text, read on the first query long enough to look for.
    sources: Option<Arc<Vec<Source>>>,
    results: Results,
    names_cut: bool,
    contents_cut: bool,
    contents_failed: bool,
    contents_refused: Option<String>,
    notes_cut: bool,
    /// Notes that only the cloud has.
    notes_away: usize,
    /// The scopes still looked in for this query.
    searching: Vec<Scope>,
    rows: Vec<Row>,
    at: usize,
    status: Option<String>,
    scroll: ScrollHandle,
    pending: Option<Task<()>>,
    in_notes: Option<Task<()>>,
    _reading: Vec<Task<()>>,
    _hearing: Subscription,
}

impl EventEmitter<DismissEvent> for Spotlight {}

impl Focusable for Spotlight {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.field.focus_handle(cx)
    }
}

impl Spotlight {
    pub(crate) fn new(
        workspace: WeakEntity<Workspace>,
        theme: ChromeTheme,
        opening: Opening,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let Opening { root, folder, terminal, others, asked } = opening;
        let Asked { reader, notes, needle, scope } = asked;
        let placeholder = match root.as_deref().and_then(Path::file_name) {
            Some(name) => format!("Search the terminal and {}…", name.to_string_lossy()),
            None => "Search the terminal…".to_owned(),
        };
        let field = cx.new(|cx| Field::new(placeholder, cx));
        let colors = FieldColors {
            text: theme.text,
            dim: theme.text3,
            selection: theme.accent.opacity(0.4),
        };
        field.update(cx, |it, _| it.colors = colors);
        let hearing =
            here::subscribe(&field, window, cx, |this, field, event, _, cx| match event {
                FieldEvent::Changed => this.search(cx),
                FieldEvent::Copied(_) | FieldEvent::Pasted => {
                    let _ = this.workspace.update(cx, |it, cx| it.field_said(field, event, cx));
                }
                FieldEvent::Entered(_) | FieldEvent::Escaped => {}
            });
        let mut reading = Vec::new();
        if let Some(terminal) = &terminal {
            let printed = terminal.read(cx).printed(LINES);
            reading.push(cx.spawn(async move |this, cx| {
                let read = cx.background_spawn(async move { plain(printed()) }).await;
                let _ = this.update(cx, |this, cx| {
                    this.front = Some(Arc::new(read));
                    this.rebuild(cx);
                });
            }));
        }
        if let (Some(root), Some(reader)) = (root.clone(), reader.clone()) {
            reading.push(cx.spawn(async move |this, cx| {
                let listing = reader.listing(&root).await;
                let _ = this.update(cx, |this, cx| {
                    (this.files, this.listing) = match listing {
                        Listing::Files(files) => (Arc::new(files), Files::Read),
                        Listing::NotACheckout => (Arc::default(), Files::NotACheckout),
                        Listing::Failed => (Arc::default(), Files::Failed),
                    };
                    this.search(cx);
                });
            }));
        }
        let listing = match (&root, &reader) {
            (Some(_), Some(_)) => Files::Reading,
            (Some(_), None) => Files::Failed,
            (None, _) => Files::NoRoot,
        };
        let mut this = Self {
            workspace,
            theme,
            reader,
            notes,
            field,
            root,
            folder,
            terminal,
            others,
            scope: scope.unwrap_or(Scope::All),
            options: Options::default(),
            listing,
            files: Arc::default(),
            front: None,
            sources: None,
            results: Results::default(),
            names_cut: false,
            contents_cut: false,
            contents_failed: false,
            contents_refused: None,
            notes_cut: false,
            notes_away: 0,
            searching: Vec::new(),
            rows: Vec::new(),
            at: 0,
            status: None,
            scroll: ScrollHandle::new(),
            pending: None,
            in_notes: None,
            _reading: reading,
            _hearing: hearing,
        };
        if let Some(needle) = needle {
            // Its own Changed searches.
            this.field.update(cx, |field, cx| {
                field.insert(&needle, cx);
                field.select_all(cx);
            });
        }
        this.rebuild(cx);
        this
    }

    fn query(&self, cx: &App) -> String {
        self.field.read(cx).text().to_owned()
    }

    /// The query again, from the start: the search before it is stopped.
    fn search(&mut self, cx: &mut Context<Self>) {
        let query = self.query(cx);
        let long = query.chars().count() >= 2;
        if !long {
            self.results.contents.clear();
            self.results.panes.clear();
            (self.contents_cut, self.contents_failed, self.contents_refused) = (false, false, None);
        }
        self.searching.clear();
        if self.root.is_some() && !query.is_empty() {
            self.searching.push(Scope::Files);
        }
        self.search_notes(&query, cx);
        let limits = limits_for(self.scope.reads_wide());
        let (files, options, root, reader) =
            (self.files.clone(), self.options, self.root.clone(), self.reader.clone());
        // Read once, on the first query long enough to look for.
        let unread: Option<Vec<(Other, Printed)>> = (long && self.sources.is_none()).then(|| {
            let printed = |it: &Other| -> Printed { Box::new(it.terminal.read(cx).printed(LINES)) };
            self.others.iter().map(|it| (it.clone(), printed(it))).collect()
        });
        let known = self.sources.clone();
        self.rebuild(cx);
        self.pending = Some(cx.spawn(async move |this, cx| {
            let wanted = query.clone();
            let found = cx
                .background_spawn(async move { ranked(&files, &wanted, limits.names, &[]) })
                .await;
            let still = this.update(cx, |this, cx| {
                (this.results.names, this.names_cut) = (found.items, found.cut);
                if !long {
                    this.searching.retain(|it| *it != Scope::Files);
                }
                this.rebuild(cx);
            });
            if still.is_err() || !long {
                return;
            }
            cx.background_executor().timer(SETTLE).await;
            let sources = match (known, unread) {
                (Some(known), _) => known,
                (None, Some(unread)) => {
                    let read = cx.background_spawn(async move { sources_of(unread) }).await;
                    let read = Arc::new(read);
                    let kept = read.clone();
                    let _ = this.update(cx, |this, _| this.sources = Some(kept));
                    read
                }
                (None, None) => Arc::default(),
            };
            let wanted = query.clone();
            let panes = cx.background_spawn(async move { matches(&wanted, &sources) }).await;
            let still = this.update(cx, |this, cx| {
                this.results.panes = panes;
                this.rebuild(cx);
            });
            if still.is_err() {
                return;
            }
            let (Some(root), Some(reader)) = (root, reader) else { return };
            let found = reader.search(&root, &query, limits, options).await;
            let _ = this.update(cx, |this, cx| {
                this.results.contents = found.items;
                this.contents_cut = found.cut;
                this.contents_failed = found.failed;
                this.contents_refused = found.refused;
                this.searching.retain(|it| *it != Scope::Files);
                this.rebuild(cx);
            });
        }));
    }

    /// The same of the notes: whose name it could be, then what they say. The names that were
    /// found stay until there are others.
    fn search_notes(&mut self, query: &str, cx: &mut Context<Self>) {
        self.in_notes = None;
        let notes = self.notes.clone().filter(|_| !query.is_empty());
        let Some(notes) = notes else {
            self.results.notes.clear();
            (self.notes_cut, self.notes_away) = (false, 0);
            return;
        };
        self.searching.push(Scope::Notes);
        let (most_names, most_lines) = most(self.scope == Scope::Notes);
        let names = (notes.names)(query, most_names, cx);
        let query = query.to_owned();
        self.in_notes = Some(cx.spawn(async move |this, cx| {
            let names = names.await;
            let is_long = query.chars().count() >= 2;
            let still = this.update(cx, |this, cx| {
                let name = |path| ContentMatch { path, line: 0, text: String::new() };
                this.results.notes = names.items.into_iter().map(name).collect();
                (this.notes_cut, this.notes_away) = (names.cut, 0);
                if !is_long {
                    this.searching.retain(|it| *it != Scope::Notes);
                }
                this.rebuild(cx);
            });
            if still.is_err() || !is_long {
                return;
            }
            cx.background_executor().timer(SETTLE).await;
            let (found, away) = cx.update(|cx| (notes.lines)(&query, most_lines, cx)).await;
            let _ = this.update(cx, |this, cx| {
                this.results.notes.extend(found.items);
                this.notes_cut |= found.cut;
                this.notes_away = away;
                this.searching.retain(|it| *it != Scope::Notes);
                this.rebuild(cx);
            });
        }));
    }

    fn scopes(&self) -> &'static [Scope] {
        if self.notes.is_some() { &Scope::ALL } else { &WITHOUT_NOTES }
    }

    fn cut(&self) -> Vec<Scope> {
        let kinds =
            [(Scope::Files, self.names_cut || self.contents_cut), (Scope::Notes, self.notes_cut)];
        kinds.into_iter().filter(|it| it.1).map(|it| it.0).collect()
    }

    fn rebuild(&mut self, cx: &mut Context<Self>) {
        let query = self.query(cx);
        let before = self.rows.get(self.at).map(Row::id);
        self.results.terminal_total = self
            .front
            .as_ref()
            .filter(|_| !query.is_empty())
            .and_then(|it| i64::try_from(count_in(it, &query)).ok());
        self.results.cut = self.cut();
        self.rows = if self.terminal.is_none() {
            let mut rows = rows(self.scope, &query, &self.results);
            rows.retain(|it| !matches!(it, Row::Terminal { .. }));
            rows
        } else {
            rows(self.scope, &query, &self.results)
        };
        self.at = before.and_then(|id| self.rows.iter().position(|it| it.id() == id)).unwrap_or(0);
        let unavailable = self.scope == Scope::Files
            && matches!(self.listing, Files::NoRoot | Files::NotACheckout);
        let looking = self.searching.contains(&self.scope)
            || (self.scope == Scope::Files && self.listing == Files::Reading);
        let failure = match self.scope {
            Scope::Files if self.listing == Files::Failed => Some(LISTING_FAILED),
            Scope::Files if self.contents_failed => Some(SEARCH_FAILED),
            _ => None,
        };
        self.status = status(
            self.scope,
            &query,
            &self.rows,
            looking,
            unavailable,
            failure,
            self.contents_refused.as_deref(),
            self.notes_away,
        );
        cx.notify();
    }

    /// Each scope's count, for its chip: none while it is not known.
    fn count(&self, scope: Scope, query: &str) -> Option<usize> {
        match scope {
            Scope::All => None,
            Scope::Notes => {
                (self.notes.is_some() && !query.is_empty()).then_some(self.results.notes.len())
            }
            Scope::Files => {
                self.root.as_ref().map(|_| self.results.names.len() + self.results.contents.len())
            }
            Scope::Terminal => self
                .results
                .terminal_total
                .filter(|_| !query.is_empty())
                .and_then(|it| usize::try_from(it).ok()),
            Scope::Tabs => (self.sources.is_some() && query.chars().count() >= 2)
                .then_some(self.results.panes.len()),
        }
    }

    fn set_scope(&mut self, scope: Scope, cx: &mut Context<Self>) {
        if scope == self.scope {
            return;
        }
        let wider = scope.reads_wide() || self.scope.reads_wide();
        self.scope = scope;
        self.at = 0;
        self.scroll.scroll_to_item(0);
        if wider {
            self.search(cx);
        } else {
            self.rebuild(cx);
        }
    }

    fn step_scope(&mut self, by: isize, cx: &mut Context<Self>) {
        let scopes = self.scopes();
        let now = scopes.iter().position(|it| *it == self.scope).unwrap_or(0);
        let count = scopes.len().cast_signed();
        let next = (now.cast_signed() + by).rem_euclid(count);
        self.set_scope(scopes[next.cast_unsigned()], cx);
    }

    fn set_options(&mut self, options: Options, cx: &mut Context<Self>) {
        if options != self.options {
            self.options = options;
            self.search(cx);
        }
    }

    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        if self.rows.is_empty() {
            return;
        }
        let count = self.rows.len().cast_signed();
        self.at = (self.at.cast_signed() + by).rem_euclid(count).cast_unsigned();
        self.scroll.scroll_to_item(self.at);
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.field.read(cx).is_composing() {
            return;
        }
        let held = event.keystroke.modifiers;
        match event.keystroke.key.as_str() {
            "up" => self.step(-1, cx),
            "down" => self.step(1, cx),
            "enter" if held.shift => self.open_results(window, cx),
            "tab" if held.shift => self.step_scope(-1, cx),
            "tab" => self.step_scope(1, cx),
            "enter" => {
                let choice = if held.alt {
                    Choice::InsertPath
                } else if held.platform || (!MAC && held.control) {
                    Choice::OpenElsewhere
                } else {
                    Choice::Open
                };
                self.choose(self.at, choice, window, cx);
            }
            "escape" => cx.emit(DismissEvent),
            _ => return,
        }
        window.prevent_default();
        cx.stop_propagation();
    }

    /// Open Results in a Tab: the file contents' search kept open at the right, the overlay
    /// gone.
    pub fn open_results(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else { return };
        let query = self.query(cx);
        if query.chars().count() < 2 {
            return;
        }
        let (options, workspace) = (self.options, self.workspace.clone());
        cx.emit(DismissEvent);
        window.defer(cx, move |window, cx| {
            let Some(workspace) = workspace.upgrade() else { return };
            workspace.update(cx, |it, cx| {
                let view = it.view_of(crate::results::RESULTS.id);
                let view = view.and_then(|it| it.downcast::<crate::results::ResultsView>().ok());
                let Some(view) = view else { return };
                view.update(cx, |it, cx| it.open(query, options, root, cx));
                it.show_aside(crate::results::RESULTS.id, window, cx);
            });
        });
    }

    /// What a row does: a more row opens its scope, the refine row nothing; the rest are
    /// done once the search is gone, to what had the keyboard.
    pub(crate) fn choose(
        &mut self,
        at: usize,
        choice: Choice,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(row) = self.rows.get(at).cloned() else { return };
        let query = self.query(cx);
        let workspace = self.workspace.clone();
        let (root, folder, terminal) =
            (self.root.clone(), self.folder.clone(), self.terminal.clone());
        let choice = if row.file_target().is_some() { choice } else { Choice::Open };
        let run: Done = match row {
            Row::More { scope, .. } => return self.set_scope(scope, cx),
            Row::Refine(_) => return,
            Row::Note(ContentMatch { path, line, .. }) => {
                let file = self.notes.as_ref().and_then(|it| (it.file)(&path, cx));
                let Some(file) = file else { return };
                Box::new(move |window, cx| match line {
                    0 => {
                        let _ =
                            workspace.update(cx, |it, cx| drop(it.open_file(&file, window, cx)));
                    }
                    line => open_at(&workspace, &file, line, window, cx),
                })
            }
            Row::File(_) | Row::Content(_) if choice != Choice::Open => {
                let Some((path, line)) = row.file_target() else { return };
                let Some(root) = root else { return };
                let file = root.join(&path);
                match choice {
                    Choice::InsertPath => Box::new(move |_, cx| {
                        let typed = insertion(&relative(&file, folder.as_deref()), line);
                        let terminal = terminal.or_else(|| {
                            workspace.upgrade().and_then(|it| it.read(cx).front_terminal().cloned())
                        });
                        if let Some(terminal) = terminal {
                            terminal.update(cx, |it, cx| it.paste_text(&typed, cx));
                        }
                    }),
                    _ => Box::new(move |window, cx| {
                        let _ = workspace
                            .update(cx, |it, cx| it.open_elsewhere(&file, false, window, cx));
                    }),
                }
            }
            Row::Terminal { .. } => {
                let Some(terminal) = terminal else { return };
                Box::new(move |window, cx| {
                    terminal.update(cx, |it, cx| it.find_text(&query, window, cx));
                })
            }
            Row::File(path) => {
                let Some(root) = root else { return };
                Box::new(move |window, cx| {
                    let _ = workspace
                        .update(cx, |it, cx| drop(it.open_file(&root.join(&path), window, cx)));
                })
            }
            Row::Content(ContentMatch { path, line, .. }) => {
                let Some(root) = root else { return };
                Box::new(move |window, cx| open_at(&workspace, &root.join(&path), line, window, cx))
            }
            Row::Pane(found) => {
                let Some(other) = self.other_of(&found) else { return };
                Box::new(move |window, cx| {
                    let _ = workspace.update(cx, |it, cx| it.go_to_pane(other.pane, window, cx));
                    other.terminal.update(cx, |it, cx| it.find_text(&query, window, cx));
                })
            }
        };
        cx.emit(DismissEvent);
        window.defer(cx, run);
    }

    fn other_of(&self, found: &PaneMatch) -> Option<Other> {
        let is_it =
            |it: &&Other| it.tab_number.to_string() == found.tab_id && it.index == found.pane_index;
        self.others.iter().find(is_it).cloned()
    }

    fn row_words(&self, row: &Row, query: &str) -> (String, String, String) {
        match row {
            Row::Terminal { total } => {
                let total = match total {
                    Some(1) => "1 match".to_owned(),
                    Some(it) => format!("{it} matches"),
                    None => "searching…".to_owned(),
                };
                (format!("Find “{query}” in the terminal"), total, "Terminal".into())
            }
            Row::File(path) => {
                let (folder, name) = path.rsplit_once('/').unwrap_or(("", path.as_str()));
                (name.to_owned(), folder.to_owned(), "File".into())
            }
            Row::Content(found) => {
                (format!("{}:{}", found.path, found.line), found.text.clone(), "In file".into())
            }
            Row::Note(found) => {
                let path = found.path.strip_suffix(".md").unwrap_or(&found.path);
                let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
                match found.line {
                    0 => (name.to_owned(), folder.to_owned(), "Note".into()),
                    line => (format!("{path}:{line}"), found.text.clone(), "In note".into()),
                }
            }
            Row::Pane(found) => {
                let lines = if found.lines == 1 {
                    "1 line".into()
                } else {
                    format!("{} lines", found.lines)
                };
                (found.title(), found.context.clone().unwrap_or_default(), lines)
            }
            Row::More { scope, count, cut } => {
                let title = if *cut {
                    format!("{count}+ in {}", scope.title())
                } else {
                    format!("All {count} in {}", scope.title())
                };
                (title, String::new(), String::new())
            }
            Row::Refine(_) => (REFINE_TITLE.to_owned(), String::new(), String::new()),
        }
    }

    /// As a scenario reads it: the field, the scopes, the line under them and the rows.
    pub(crate) fn describe(&self, window: &Window, cx: &App) -> Node {
        let query = self.query(cx);
        let mut field = Node::new("field").id("spotlight.field").text(&query);
        if self.field.focus_handle(cx).contains_focused(window, cx) {
            field = field.state("focused");
        }
        let mut node = Node::new("spotlight").id("spotlight").child(field);
        for &scope in self.scopes() {
            let count = count_label(self.count(scope, &query), self.cut().contains(&scope));
            let words = count
                .map_or_else(|| scope.title().to_owned(), |it| format!("{} {it}", scope.title()));
            let mut chip =
                Node::new("tab").id(&format!("spotlight.scope.{}", scope.name())).text(&words);
            if scope == self.scope {
                chip = chip.state("selected");
            }
            node = node.child(chip);
        }
        for (name, on) in [
            ("matchCase", self.options.match_case),
            ("wholeWord", self.options.whole_word),
            ("regex", self.options.regex),
        ] {
            let mut switch = Node::new("switch").id(&format!("spotlight.{name}"));
            if on {
                switch = switch.state("on");
            }
            node = node.child(switch);
        }
        if let Some(status) = &self.status {
            node = node.child(Node::new("status").id("spotlight.status").text(status));
        }
        for (at, row) in self.rows.iter().enumerate() {
            let (title, detail, tag) = self.row_words(row, &query);
            let words = [title, detail, tag].into_iter().filter(|it| !it.is_empty());
            let words = words.collect::<Vec<_>>().join(" · ");
            let mut line = Node::new("row").id(&format!("spotlight.row.{}", row.id())).text(&words);
            if at == self.at {
                line = line.state("selected");
            }
            node = node.child(line);
        }
        node
    }

    /// The rows as lines, the marked one with `> `.
    #[cfg(all(test, unix))]
    pub(crate) fn lines(&self, cx: &App) -> Vec<String> {
        let query = self.query(cx);
        let sign = |at| if at == self.at { "> " } else { "" };
        let line = |(at, row)| {
            let (title, detail, _) = self.row_words(row, &query);
            let detail = if detail.is_empty() { String::new() } else { format!(" — {detail}") };
            format!("{}{title}{detail}", sign(at))
        };
        self.rows.iter().enumerate().map(line).collect()
    }

    #[cfg(all(test, unix))]
    pub(crate) fn status_line(&self) -> Option<&str> {
        self.status.as_deref()
    }

    #[cfg(all(test, unix))]
    pub(crate) fn set_options_for_test(&mut self, options: Options, cx: &mut Context<Self>) {
        self.set_options(options, cx);
    }

    // Drawing.

    fn switch(
        &self,
        name: &'static str,
        words: &'static str,
        says: &'static str,
        on: bool,
        cx: &Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = self.theme;
        div()
            .id(name)
            .role(Role::CheckBox)
            .aria_label(says)
            .aria_toggled(on.into())
            .flex_none()
            .w(px(26.0))
            .h(px(22.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(5.0))
            .text_size(px(12.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(if on { theme.text } else { theme.text3 })
            .when(on, |it| it.bg(theme.row_selected))
            .child(words)
            .on_click(cx.listener(move |this, _, _, cx| {
                let mut options = this.options;
                match name {
                    "matchCase" => options.match_case = !options.match_case,
                    "wholeWord" => options.whole_word = !options.whole_word,
                    _ => options.regex = !options.regex,
                }
                this.set_options(options, cx);
            }))
    }

    fn chips(&self, cx: &Context<Self>) -> Stateful<gpui::Div> {
        let theme = self.theme;
        let query = self.query(cx);
        let chips = self.scopes().iter().map(|&scope| {
            let is_it = scope == self.scope;
            let count = count_label(self.count(scope, &query), self.cut().contains(&scope));
            let says = count
                .clone()
                .map_or_else(|| scope.title().to_owned(), |it| format!("{}, {it}", scope.title()));
            div()
                .id(scope.name())
                .role(Role::Tab)
                .aria_label(says)
                .aria_selected(is_it)
                .flex()
                .flex_none()
                .gap(px(4.0))
                .px(px(8.0))
                .py(px(3.0))
                .rounded(px(5.0))
                .text_size(px(11.0))
                .when(is_it, |it| it.bg(theme.row_selected).font_weight(FontWeight::SEMIBOLD))
                .child(scope.title())
                .children(count.map(|it| div().text_color(theme.text3).child(it)))
                .on_click(cx.listener(move |this, _, _, cx| this.set_scope(scope, cx)))
        });
        div()
            .id("scopes")
            .role(Role::TabList)
            .flex()
            .flex_none()
            .gap(px(4.0))
            .px(px(8.0))
            .py(px(5.0))
            .border_b_1()
            .border_color(theme.border)
            .children(chips)
    }

    fn row(&self, at: usize, row: &Row, query: &str, cx: &Context<Self>) -> Stateful<gpui::Div> {
        let (theme, is_it) = (self.theme, at == self.at);
        let (title, detail, tag) = self.row_words(row, query);
        let says = [title.clone(), detail.clone(), tag.clone()];
        let says = says.into_iter().filter(|it| !it.is_empty()).collect::<Vec<_>>().join(", ");
        let detail = (!detail.is_empty())
            .then(|| div().truncate().text_size(px(11.0)).text_color(theme.text3).child(detail));
        div()
            .id(("row", at))
            .role(Role::ListBoxOption)
            .aria_label(says)
            .aria_selected(is_it)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.0))
            .h(ROW)
            .px(px(10.0))
            .rounded(px(6.0))
            .when(is_it, |it| it.bg(theme.row_selected))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().child(title))
                    .children(detail),
            )
            .child(div().flex_none().text_size(px(10.5)).text_color(theme.text3).child(tag))
            .on_mouse_move(cx.listener(move |this, _, _, cx| {
                if this.at != at {
                    this.at = at;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.choose(at, Choice::Open, window, cx);
            }))
    }

    fn keys(&self) -> Vec<(&'static str, SharedString)> {
        let [enter, tab, escape] = match MAC {
            true => ["↩", "⇥", "esc"],
            false => ["Enter", "Tab", "Esc"],
        };
        let mut keys = Vec::new();
        if let Some(row) = self.rows.get(self.at) {
            keys.push((enter, "Open".into()));
            if row.file_target().is_some() {
                let hint = if MAC {
                    FILE_KEYS_HINT
                } else {
                    "Alt+Enter Insert Path · Ctrl+Enter Open in App"
                };
                keys.push(("", hint.into()));
            }
        }
        if self.root.is_some() {
            let shift_enter = if MAC { "⇧↩" } else { "Shift+Enter" };
            keys.push((shift_enter, crate::results::OPEN_RESULTS.into()));
        }
        keys.push((tab, "Next Scope".into()));
        keys.push((escape, "Close".into()));
        keys
    }
}

impl Render for Spotlight {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let query = self.query(cx);
        let cx: &Context<Self> = cx;
        let rows: Vec<_> =
            self.rows.iter().enumerate().map(|(at, row)| self.row(at, row, &query, cx)).collect();
        let status = self.status.clone().map(|it| {
            div().px(px(16.0)).py(px(10.0)).text_size(px(12.0)).text_color(theme.text3).child(it)
        });
        let switches = self.root.is_some().then(|| {
            div()
                .flex()
                .flex_none()
                .gap(px(2.0))
                .px(px(10.0))
                .pb(px(4.0))
                .child(self.switch(
                    "matchCase",
                    "Aa",
                    "Match Case (file contents)",
                    self.options.match_case,
                    cx,
                ))
                .child(self.switch(
                    "wholeWord",
                    "ab",
                    "Whole Word (file contents)",
                    self.options.whole_word,
                    cx,
                ))
                .child(self.switch(
                    "regex",
                    ".*",
                    "Regular Expression (file contents)",
                    self.options.regex,
                    cx,
                ))
        });
        let list = div()
            .id("rows")
            .role(Role::ListBox)
            .aria_label("Results")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .p(px(6.0))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .children(rows);
        let scopes = (!query.is_empty()).then(|| self.chips(cx));
        let card = over_card("Search Terminal & Files", (WIDE, HIGH), window, &theme)
            .text_size(px(12.5))
            .child(over_field(&self.field, &theme))
            .children(switches)
            .children(scopes)
            .children(status)
            .child(list)
            .child(over_keys(self.keys(), &theme));
        let ground = over_ground(card).capture_key_down(cx.listener(Self::key)).on_any_mouse_down(
            cx.listener(|_, _: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                cx.emit(DismissEvent);
            }),
        );
        deferred(ground).with_priority(1)
    }
}

/// What a pane printed, colours out.
fn plain(printed: Option<String>) -> String {
    printed.map(|it| overterm_blocks::export::plain(&it)).unwrap_or_default()
}

fn sources_of(unread: Vec<(Other, Printed)>) -> Vec<Source> {
    unread
        .into_iter()
        .map(|(other, printed)| Source {
            tab_id: other.tab_number.to_string(),
            pane_index: other.index,
            tab_title: other.tab_title,
            pane_count: other.count,
            text: plain(printed()),
            hides_text: false,
        })
        .collect()
}

/// A path as the terminal's folder reaches it: below it, from there; else whole.
fn relative(file: &Path, folder: Option<&Path>) -> String {
    let below = folder.and_then(|it| file.strip_prefix(it).ok());
    below.unwrap_or(file).to_string_lossy().into_owned()
}

/// Opens a file in the editor, at a line from 1.
pub(crate) fn open_at(
    workspace: &WeakEntity<Workspace>,
    file: &Path,
    line: i64,
    window: &mut Window,
    cx: &mut App,
) {
    let Ok(item) = workspace.update(cx, |it, cx| it.open_file(file, window, cx)) else { return };
    let line = usize::try_from(line).unwrap_or(1).max(1);
    let place = FilePlace { from: [line, 1], to: [line, 1], top: line.saturating_sub(8).max(1) };
    item.go_back_to(place, window, cx);
}
