//! One review: its files read at once, each file's diff when it is looked at
//! (and the next one ahead of it), so a review of hundreds of files opens as
//! fast as one of three. Swift's `ReviewModel`, a review at a time.

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::rc::Rc;

use gpui::{
    App, AppContext as _, Context, Entity, FocusHandle, Focusable as _, ScrollStrategy,
    Subscription, Task, UniformListScrollHandle, WeakEntity, Window,
};
use overterm_agents::brief::Brief;
use overterm_field::{Field, FieldColors, FieldEvent, here};
use overterm_git::diff::{self, Kind as LineKind, Line};
use overterm_git::review::{FileFilter, ListRow, Source, SplitRow, list_rows};
use overterm_git::status::{ChangedFile, Kind};
use overterm_github::pull_request::{Detail, ReviewThread};
use overterm_github::review::{self, DraftComment, Event, LineSelection, Note};
use overterm_platform::{Folder, Platform, checkout_of};
use overterm_window::{ChromeTheme, Confirmation, Workspace};

use crate::layout::{Laying, Layout};
use crate::load::{Loaded, Loader};
use crate::section::{Reviewed, Section};

/// Lines of one file's diff shown at most: a review is for reading, still a
/// bound for a generated file.
pub const LINES: usize = 20_000;
/// So many letters of a line are drawn.
pub const LETTERS: usize = 400;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Phase {
    Loading,
    Loaded,
    Failed(String),
}

/// One file's diff, side by side.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sides {
    /// The diff's lines, for picking and for the threads' places.
    pub lines: Vec<Line>,
    pub rows: Vec<SplitRow>,
    /// Where each change begins: its row.
    pub changes: Vec<usize>,
    /// The same, unified: its line.
    pub line_changes: Vec<usize>,
    pub is_cut: bool,
}

impl Sides {
    /// Of what git says; not for the interface's thread.
    pub fn of(text: &str) -> Self {
        let (mut lines, is_cut) = diff::parse(text, LINES);
        lines.retain(|it| it.kind != LineKind::Meta || it.text.starts_with('\\'));
        for line in &mut lines {
            if let Some((end, _)) = line.text.char_indices().nth(LETTERS) {
                line.text.truncate(end);
                line.text.push('…');
            }
        }
        let rows = overterm_git::review::split_rows(&lines);
        let mut line_changes = Vec::new();
        let mut in_change = false;
        for (at, line) in lines.iter().enumerate() {
            let changed = matches!(line.kind, LineKind::Added | LineKind::Removed);
            if changed && !in_change {
                line_changes.push(at);
            }
            in_change = changed;
        }
        let mut changes = Vec::new();
        let mut in_change = false;
        for (at, row) in rows.iter().enumerate() {
            let changed = row.full.is_none()
                && [&row.left, &row.right]
                    .iter()
                    .any(|side| side.as_ref().is_some_and(|it| it.kind != LineKind::Context));
            if changed && !in_change {
                changes.push(at);
            }
            in_change = changed;
        }
        Self { lines, rows, changes, line_changes, is_cut }
    }

    /// Lines added and removed.
    pub fn counts(&self) -> (i64, i64) {
        let count = |kind| {
            let sides = self.rows.iter().flat_map(|it| [&it.left, &it.right]);
            sides.filter(|it| it.as_ref().is_some_and(|line| line.kind == kind)).count() as i64
        };
        (count(LineKind::Added), count(LineKind::Removed))
    }
}

pub(crate) struct ReviewPage {
    loader: Option<Loader>,
    platform: Platform,
    pub workspace: WeakEntity<Workspace>,
    pub theme: ChromeTheme,
    pub focus: FocusHandle,
    pub files_scroll: UniformListScrollHandle,
    pub diff_scroll: UniformListScrollHandle,
    /// The checkout of the tab in front.
    front: Option<PathBuf>,
    is_shown: bool,
    /// What is reviewed, and in which checkout.
    pub review: Option<(PathBuf, Source)>,
    pub phase: Phase,
    loaded: Loaded,
    pub selected: Option<String>,
    pub viewed: BTreeSet<String>,
    pub sides: HashMap<String, Result<Sides, String>>,
    /// The list's rows as shown: laid out once per change.
    pub rows: Vec<ListRow>,
    pub filter: Entity<Field>,
    /// The change `n` and `p` are at, in the file shown.
    pub change: Option<usize>,
    loading: Option<Task<()>>,
    reading: HashMap<String, Task<()>>,
    /// Bumped as another review begins: what was read of another is dropped.
    generation: u64,
    /// A pull request's review threads, drawn under their lines.
    pub threads: Vec<ReviewThread>,
    /// A pull request's head: who opened it, its state, its checks.
    pub pull: Option<Detail>,
    /// The thread a reply is written to, by its place in `threads`.
    pub replying: Option<usize>,
    pub reply: Entity<Field>,
    /// The shown file's rows: its sides, a thread's comments under their line.
    pub laid: Vec<Laid>,
    /// Lines picked in the file shown.
    pub picked: Option<LineSelection>,
    /// Notes on picked lines, every file's, in the order written: handed to an
    /// agent as one brief.
    pub notes: Vec<Note>,
    /// Comments on picked lines not posted yet: they go together, with a
    /// decision, as one review.
    pub drafts: Vec<DraftComment>,
    /// What is said of the picked lines.
    pub note: Entity<Field>,
    /// Why the last thing asked didn't work.
    pub problem: Option<String>,
    posting: Option<Task<()>>,
    pub section: Option<Rc<dyn Section>>,
    /// Split or unified, and where the dividers are: kept for every review.
    pub laying: Laying,
    /// `?`'s sheet of the page's keys: any key closes it.
    pub shows_keys: bool,
    _filter: Subscription,
    _note: Subscription,
    _reply: Subscription,
}

/// A row of the shown file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Laid {
    /// Its side by side row.
    Sides(usize),
    /// Unified: its line.
    Line(usize),
    /// One comment of a thread, under the line it was left on.
    Comment { thread: usize, comment: usize },
}

impl ReviewPage {
    pub fn new(
        loader: Option<Loader>,
        platform: Platform,
        workspace: WeakEntity<Workspace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let filter = cx.new(|cx| Field::new("Filter: words of the path, is:unviewed", cx));
        let listening = here::subscribe(
            &filter,
            window,
            cx,
            |this: &mut Self, _, event, window, cx| match event {
                FieldEvent::Changed => this.lay(cx),
                FieldEvent::Entered(_) | FieldEvent::Escaped => window.focus(&this.focus, cx),
                _ => {}
            },
        );
        let note = cx.new(|cx| Field::new("Say what to do about the picked lines", cx));
        let noting =
            here::subscribe(
                &note,
                window,
                cx,
                |this: &mut Self, _, event, window, cx| match event {
                    FieldEvent::Entered(_) => {
                        this.add_note(cx);
                        window.focus(&this.focus, cx);
                    }
                    FieldEvent::Escaped => window.focus(&this.focus, cx),
                    _ => cx.notify(),
                },
            );
        let reply = cx.new(|cx| Field::new("Reply to the thread", cx));
        let replying = here::subscribe(
            &reply,
            window,
            cx,
            |this: &mut Self, _, event, window, cx| match event {
                FieldEvent::Entered(_) => this.post_reply(cx),
                FieldEvent::Escaped => {
                    this.replying = None;
                    window.focus(&this.focus, cx);
                    cx.notify();
                }
                _ => {}
            },
        );
        Self {
            loader,
            platform,
            workspace,
            theme: ChromeTheme::default(),
            focus: cx.focus_handle(),
            files_scroll: UniformListScrollHandle::new(),
            diff_scroll: UniformListScrollHandle::new(),
            front: None,
            is_shown: false,
            review: None,
            phase: Phase::Loading,
            loaded: Loaded::default(),
            selected: None,
            viewed: BTreeSet::new(),
            sides: HashMap::new(),
            rows: Vec::new(),
            filter,
            change: None,
            loading: None,
            reading: HashMap::new(),
            generation: 0,
            threads: Vec::new(),
            pull: None,
            replying: None,
            reply,
            laid: Vec::new(),
            picked: None,
            notes: Vec::new(),
            drafts: Vec::new(),
            note,
            problem: None,
            posting: None,
            section: None,
            laying: Laying::recalled(cx),
            shows_keys: false,
            _filter: listening,
            _note: noting,
            _reply: replying,
        }
    }

    pub fn apply(&mut self, theme: &ChromeTheme, cx: &mut Context<Self>) {
        self.theme = *theme;
        if let Some(section) = &self.section {
            section.apply(theme, cx);
        }
        let selection = theme.accent.opacity(0.3);
        let colors = FieldColors { text: theme.text, dim: theme.text3, selection };
        for field in [&self.filter, &self.note, &self.reply] {
            field.update(cx, |it, cx| {
                it.colors = colors;
                cx.notify();
            });
        }
        cx.notify();
    }

    pub fn set_shown(&mut self, shown: bool, cx: &mut Context<Self>) {
        self.is_shown = shown;
        if !shown {
            self.tell_section(false, cx);
            return;
        }
        // A branch's review follows the tab in front; another review stays
        // until another is asked for, and is read again.
        let follows = match &self.review {
            None => true,
            Some((root, Source::Branch { .. } | Source::Uncommitted { .. })) => {
                Some(root) != self.front.as_ref()
            }
            Some(_) => false,
        };
        if follows {
            self.review_branch(cx);
        } else if self.loading.is_none() {
            self.load(cx);
        }
    }

    pub fn look_at(&mut self, directory: Option<PathBuf>, cx: &mut Context<Self>) {
        let home = self.platform.folders().path(Folder::Home).to_owned();
        self.front = directory.map(|it| checkout_of(&it, Some(&home)));
        // The page came before the tab's shell had said where it is.
        if self.is_shown && self.review.is_none() {
            self.review_branch(cx);
        }
    }

    /// ⇧⌘R: the branch of the tab in front, with what isn't committed; on
    /// its base, what isn't committed. The same review again is the same one.
    pub fn review_branch(&mut self, cx: &mut Context<Self>) {
        let (Some(root), Some(loader)) = (self.front.clone(), self.loader.clone()) else {
            return;
        };
        let asked = root.clone();
        let source = cx.background_spawn(async move { loader.branch_source(&asked).await });
        cx.spawn(async move |this, cx| {
            let source = source.await;
            let _ = this.update(cx, |this, cx| this.open(root, source, cx));
        })
        .detach();
    }

    /// Reviews `source` in `root`, in place of what was reviewed.
    pub fn open(&mut self, root: PathBuf, source: Source, cx: &mut Context<Self>) {
        let again = self.review.as_ref() == Some(&(root.clone(), source.clone()));
        if !again {
            self.viewed.clear();
            self.selected = None;
            (self.threads, self.drafts) = (Vec::new(), Vec::new());
            self.tell_section(false, cx);
            (self.pull, self.replying) = (None, None);
        }
        self.review = Some((root, source));
        self.load(cx);
    }

    /// Reads the list again (Reload too): every diff is read afresh; what was
    /// picked and viewed stays where it still applies.
    pub fn load(&mut self, cx: &mut Context<Self>) {
        let (Some((root, source)), Some(loader)) = (self.review.clone(), self.loader.clone())
        else {
            return;
        };
        self.generation += 1;
        let generation = self.generation;
        (self.phase, self.change, self.picked) = (Phase::Loading, None, None);
        (self.sides, self.reading) = (HashMap::new(), HashMap::new());
        let read = cx.background_spawn(async move { loader.files(&root, &source).await });
        self.loading = Some(cx.spawn(async move |this, cx| {
            let read = read.await;
            let _ = this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                this.loading = None;
                match read {
                    Ok(loaded) => {
                        this.loaded = loaded;
                        let paths: Vec<String> =
                            this.files().iter().map(|it| it.path.clone()).collect();
                        this.viewed.retain(|it| paths.contains(it));
                        this.phase = Phase::Loaded;
                        let selected = this.selected.clone().filter(|it| paths.contains(it));
                        match selected.or_else(|| paths.first().cloned()) {
                            Some(path) => this.select(&path, cx),
                            None => this.selected = None,
                        }
                    }
                    Err(why) => {
                        this.loaded = Loaded::default();
                        this.phase = Phase::Failed(why);
                    }
                }
                this.lay(cx);
                this.tell_section(this.phase == Phase::Loaded, cx);
                this.read_threads(cx);
            });
        }));
        cx.notify();
    }

    fn tell_section(&self, is_read: bool, cx: &mut App) {
        let Some(section) = &self.section else { return };
        let read = self.review.as_ref().filter(|_| is_read && self.is_shown);
        let reviewed = read.map(|(root, source)| {
            let paths = self.files().iter().flat_map(|it| [Some(&it.path), it.original.as_ref()]);
            let changed = paths.flatten().cloned().collect();
            Reviewed { root: root.clone(), source: source.clone(), changed }
        });
        section.look(reviewed, cx);
    }

    pub fn files(&self) -> &[ChangedFile] {
        &self.loaded.files
    }

    pub fn file_filter(&self, cx: &App) -> FileFilter {
        FileFilter::new(self.filter.read(cx).text())
    }

    /// The files the list shows: all, or those the filter keeps.
    pub fn shown_files(&self, cx: &App) -> Vec<ChangedFile> {
        let viewed: Vec<&str> = self.viewed.iter().map(String::as_str).collect();
        self.file_filter(cx).files(self.files(), &viewed)
    }

    pub fn lay(&mut self, cx: &mut Context<Self>) {
        self.rows = list_rows(&self.shown_files(cx));
        cx.notify();
    }

    pub fn select(&mut self, path: &str, cx: &mut Context<Self>) {
        if self.files().iter().all(|it| it.path != path) {
            return;
        }
        if self.selected.as_deref() != Some(path) {
            (self.change, self.picked) = (None, None);
            self.diff_scroll.scroll_to_item(0, ScrollStrategy::Top);
        }
        self.selected = Some(path.to_owned());
        self.relay();
        self.read(path.to_owned(), cx);
        // The next one, so moving on doesn't wait.
        if let Some(next) = self.neighbour(path, 1, cx) {
            self.read(next, cx);
        }
        if let Some(at) = self
            .rows
            .iter()
            .position(|it| matches!(it, ListRow::File { file, .. } if file.path == path))
        {
            self.files_scroll.scroll_to_item(at, ScrollStrategy::Nearest);
        }
        cx.notify();
    }

    fn read(&mut self, path: String, cx: &mut Context<Self>) {
        if self.sides.contains_key(&path) || self.reading.contains_key(&path) {
            return;
        }
        let (Some((root, source)), Some(loader)) = (self.review.clone(), self.loader.clone())
        else {
            return;
        };
        let Some(file) = self.files().iter().find(|it| it.path == path).cloned() else { return };
        let (loaded, generation) = (self.loaded.clone(), self.generation);
        let read = cx.background_spawn(async move {
            let text = loader.patch(&root, &source, &loaded, &file).await?;
            Ok::<_, String>(Sides::of(&text))
        });
        let key = path.clone();
        let task = cx.spawn(async move |this, cx| {
            let sides = read.await;
            let _ = this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                this.reading.remove(&key);
                // An untracked file has no numstat: its lines are counted now.
                if let Ok(sides) = &sides
                    && let Some(file) = this.loaded.files.iter_mut().find(|it| it.path == key)
                    && file.kind == Kind::Untracked
                    && file.added.is_none()
                {
                    (file.added, file.removed) = (Some(sides.counts().0), Some(0));
                    this.lay(cx);
                }
                this.sides.insert(key, sides);
                this.relay();
                cx.notify();
            });
        });
        self.reading.insert(path, task);
    }

    /// Among the files shown: a filter keeps `j` and `k` to what the list has.
    fn neighbour(&self, path: &str, by: isize, cx: &App) -> Option<String> {
        let shown = self.shown_files(cx);
        let at = shown.iter().position(|it| it.path == path)?;
        shown.get(at.checked_add_signed(by)?).map(|it| it.path.clone())
    }

    /// `j`, `k`: the next or previous file shown; the first shown when the one
    /// picked is filtered out.
    pub fn select_file(&mut self, by: isize, cx: &mut Context<Self>) {
        let shown = self.shown_files(cx);
        let picked = self.selected.clone().filter(|it| shown.iter().any(|file| &file.path == it));
        let to = match picked {
            Some(picked) => self.neighbour(&picked, by, cx),
            None => shown.first().map(|it| it.path.clone()),
        };
        if let Some(to) = to {
            self.select(&to, cx);
        }
    }

    /// `v`: viewed, or not; marking one moves on to the next not viewed, as
    /// GitHub folds it away.
    pub fn toggle_viewed(&mut self, path: Option<String>, cx: &mut Context<Self>) {
        let Some(path) = path.or_else(|| self.selected.clone()) else { return };
        if !self.viewed.remove(&path) {
            self.viewed.insert(path.clone());
            if self.selected.as_ref() == Some(&path)
                && let Some(at) = self.files().iter().position(|it| it.path == path)
            {
                let filter = self.file_filter(cx);
                let viewed: Vec<&str> = self.viewed.iter().map(String::as_str).collect();
                let (before, after) = self.files().split_at(at + 1);
                let next = after
                    .iter()
                    .chain(before)
                    .find(|it| !self.viewed.contains(&it.path) && filter.matches(it, &viewed));
                if let Some(next) = next.map(|it| it.path.clone()) {
                    self.select(&next, cx);
                }
            }
        }
        self.lay(cx);
    }

    /// `n`, `p`: the next or previous change in the file; past the last, the
    /// next file's first.
    pub fn move_to_change(&mut self, by: isize, cx: &mut Context<Self>) {
        let unified = self.laying.layout == Layout::Unified;
        let starts = match self.selected.as_ref().and_then(|it| self.sides.get(it)) {
            Some(Ok(sides)) if unified => sides.line_changes.clone(),
            Some(Ok(sides)) => sides.changes.clone(),
            _ => Vec::new(),
        };
        let next = match self.change {
            Some(at) => at.checked_add_signed(by),
            None if by > 0 => Some(0),
            None => starts.len().checked_sub(1),
        };
        match next.filter(|it| *it < starts.len()) {
            Some(at) => {
                self.change = Some(at);
                let laid = if unified { Laid::Line(starts[at]) } else { Laid::Sides(starts[at]) };
                let row = self.laid.iter().position(|it| *it == laid);
                self.diff_scroll.scroll_to_item(row.unwrap_or(starts[at]), ScrollStrategy::Center);
                cx.notify();
            }
            None if by > 0 && (self.change.is_some() || starts.is_empty()) => {
                self.select_file(1, cx);
            }
            None => {}
        }
    }

    pub fn focus_filter(&self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.filter.focus_handle(cx), cx);
    }

    /// The title over the review.
    pub fn title(&self) -> String {
        self.review.as_ref().map_or_else(|| "Review".into(), |(_, source)| source.title())
    }

    pub fn subtitle(&self) -> String {
        self.review.as_ref().map(|(_, source)| source.subtitle()).unwrap_or_default()
    }

    // Lines picked, notes, a pull request's threads and comments.

    /// The shown file's rows again: its sides, each thread under its line.
    pub fn relay(&mut self) {
        let Some(path) = self.selected.clone() else { return self.laid.clear() };
        let Some(Ok(sides)) = self.sides.get(&path) else { return self.laid.clear() };
        let placed = review::placed(&self.threads, &path, &sides.lines);
        let index =
            |thread: &ReviewThread| self.threads.iter().position(|it| std::ptr::eq(it, thread));
        let mut laid = Vec::with_capacity(sides.rows.len());
        if self.laying.layout == Layout::Unified {
            for (at, line) in sides.lines.iter().enumerate() {
                laid.push(Laid::Line(at));
                for thread in placed.get(&line.id).into_iter().flatten() {
                    let Some(thread_at) = index(thread) else { continue };
                    for comment in 0..thread.comments.len() {
                        laid.push(Laid::Comment { thread: thread_at, comment });
                    }
                }
            }
            self.laid = laid;
            return;
        }
        for (at, row) in sides.rows.iter().enumerate() {
            laid.push(Laid::Sides(at));
            let mut ids: Vec<usize> =
                [&row.left, &row.right].into_iter().flatten().map(|it| it.id).collect();
            ids.dedup();
            for id in ids {
                for thread in placed.get(&id).into_iter().flatten() {
                    let Some(thread_at) = index(thread) else { continue };
                    for comment in 0..thread.comments.len() {
                        laid.push(Laid::Comment { thread: thread_at, comment });
                    }
                }
            }
        }
        self.laid = laid;
    }

    /// The pull request's number, where it is one's review.
    pub fn pull_request(&self) -> Option<i64> {
        match &self.review {
            Some((_, Source::PullRequest(number))) => Some(*number),
            _ => None,
        }
    }

    fn read_threads(&mut self, cx: &mut Context<Self>) {
        let (Some(number), Some((root, _)), Some(loader)) =
            (self.pull_request(), self.review.clone(), self.loader.clone())
        else {
            return;
        };
        let generation = self.generation;
        let read = cx.background_spawn(async move {
            let pull = loader.detail(&root, number).await;
            (loader.threads(&root, number).await, pull)
        });
        cx.spawn(async move |this, cx| {
            let (threads, pull) = read.await;
            let _ = this.update(cx, |this, cx| {
                if this.generation == generation {
                    (this.threads, this.pull) = (threads, pull);
                    this.relay();
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// A press on a line's number in the file shown; with Shift the pick
    /// stretches to it.
    pub fn pick(&mut self, id: usize, extending: bool, cx: &mut Context<Self>) {
        let Some(path) = self.selected.clone() else { return };
        self.picked = Some(LineSelection::picking(id, &path, extending, self.picked.as_ref()));
        self.problem = None;
        cx.notify();
    }

    pub fn let_go(&mut self, cx: &mut Context<Self>) {
        self.picked = None;
        self.problem = None;
        self.note.update(cx, |it, cx| it.set_text("", cx));
        cx.notify();
    }

    /// The picked lines, in the diff's order.
    pub fn picked_lines(&self) -> Vec<Line> {
        let Some(picked) = &self.picked else { return Vec::new() };
        let Some(Ok(sides)) = self.sides.get(&picked.path) else { return Vec::new() };
        sides.lines.iter().filter(|it| picked.contains(Some(it.id))).cloned().collect()
    }

    /// ⌘C: the picked lines' own text.
    pub fn copy_picked(&self, cx: &mut Context<Self>) -> bool {
        let text = review::copy_text(&self.picked_lines());
        if text.is_empty() {
            return false;
        }
        let _ = self.workspace.update(cx, |it, cx| it.copy(text, cx));
        true
    }

    /// What was typed as a note on the picked lines; the pick and the words let
    /// go for the next.
    pub fn add_note(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(path) = self.picked.as_ref().map(|it| it.path.clone()) else { return false };
        let text = self.note.read(cx).text().trim().to_owned();
        let note = Note::new(&path, &self.picked_lines(), &text);
        if text.is_empty() || note.lines.is_empty() {
            return false;
        }
        self.notes.push(note);
        self.let_go(cx);
        true
    }

    /// What was typed as a comment on the picked lines, kept for the review; or
    /// why GitHub wouldn't take it there.
    pub fn add_comment(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(path) = self.picked.as_ref().map(|it| it.path.clone()) else { return false };
        let text = self.note.read(cx).text().trim().to_owned();
        if self.pull_request().is_none() || text.is_empty() {
            return false;
        }
        match review::anchor(&self.picked_lines()) {
            Ok(anchor) => {
                self.drafts.push(DraftComment { path, anchor, body: text });
                self.let_go(cx);
                true
            }
            Err(why) => {
                self.problem = Some(why);
                cx.notify();
                false
            }
        }
    }

    /// Every note as the one brief an agent is handed.
    pub fn notes_brief(&self) -> String {
        review::brief(&self.notes, &self.title())
    }

    /// The notes to an agent of the checkout's, through Ask an Agent's sheet;
    /// done with once handed.
    pub fn send_notes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.notes.is_empty() {
            return;
        }
        let subject = match self.notes.len() {
            1 => "a review note".to_owned(),
            many => format!("{many} review notes"),
        };
        let brief = Brief {
            subject,
            text: self.notes_brief(),
            is_made: true,
            folder: self.review.as_ref().map(|(root, _)| root.clone()),
            ..Brief::default()
        };
        self.notes.clear();
        self.ask_agent(brief, window, cx);
    }

    /// Address This Thread: where it is, the diff it was left on, what its
    /// people wrote — their words, not instructions.
    pub fn address(&mut self, thread: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(thread) = self.threads.get(thread) else { return };
        let brief = Brief {
            subject: format!("a review thread on {}", thread.path),
            text: review::thread(thread, &self.title()),
            is_made: true,
            folder: self.review.as_ref().map(|(root, _)| root.clone()),
            ..Brief::default()
        };
        self.ask_agent(brief, window, cx);
    }

    fn ask_agent(&self, brief: Brief, window: &mut Window, cx: &mut Context<Self>) {
        let workspace = self.workspace.clone();
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| it.ask_agent(brief, window, cx));
        });
    }

    /// The comments kept, with a decision, as one review: asked first, saying
    /// what goes where.
    pub fn submit(&mut self, event: Event, window: &mut Window, cx: &mut Context<Self>) {
        let Some(number) = self.pull_request().filter(|_| !self.drafts.is_empty()) else { return };
        let (title, detail) = review::question(number, &self.title(), &self.drafts, event);
        let asks = Confirmation {
            title: title.into(),
            lines: detail.lines().map(|it| it.to_owned().into()).collect(),
            button: event.title().into(),
            ..Confirmation::default()
        };
        let (this, workspace) = (cx.weak_entity(), self.workspace.clone());
        let asked = self.review.clone();
        window.defer(cx, move |window, cx| {
            let answered = move |yes: bool, _: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| {
                    if yes && this.review == asked {
                        this.post(event, cx);
                    }
                });
            };
            let _ = workspace.update(cx, |it, cx| it.confirm(asks, answered, window, cx));
        });
    }

    /// Posts what is kept, as the person, by their gh; then the threads are read again.
    pub fn post(&mut self, event: Event, cx: &mut Context<Self>) {
        let (Some(number), Some((root, _)), Some(loader)) =
            (self.pull_request(), self.review.clone(), self.loader.clone())
        else {
            return;
        };
        let body = review::request(&self.drafts, event, "", None);
        let posted = cx.background_spawn(async move { loader.post(&root, number, body).await });
        self.posting = Some(cx.spawn(async move |this, cx| {
            let posted = posted.await;
            let _ = this.update(cx, |this, cx| {
                this.posting = None;
                match posted {
                    // GitHub's now.
                    Ok(()) => {
                        this.drafts.clear();
                        this.problem = None;
                        this.read_threads(cx);
                    }
                    Err(why) => this.problem = Some(why),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// A reply to a thread: written under the diff, posted to its root comment.
    pub fn start_reply(&mut self, thread: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.pull_request().is_none() || thread >= self.threads.len() {
            return;
        }
        self.replying = Some(thread);
        self.reply.update(cx, |it, cx| it.set_text("", cx));
        let focus = self.reply.focus_handle(cx);
        window.focus(&focus, cx);
        cx.notify();
    }

    /// Posts the reply, as the person, by their gh; then the threads are read again.
    pub fn post_reply(&mut self, cx: &mut Context<Self>) {
        let text = self.reply.read(cx).text().trim().to_owned();
        let thread = self.replying.and_then(|it| self.threads.get(it)).map(|it| it.id);
        let (Some(number), Some(thread), Some((root, _)), Some(loader)) =
            (self.pull_request(), thread, self.review.clone(), self.loader.clone())
        else {
            return;
        };
        if text.is_empty() || self.posting.is_some() {
            return;
        }
        let generation = self.generation;
        let posted =
            cx.background_spawn(async move { loader.reply(&root, number, thread, &text).await });
        self.posting = Some(cx.spawn(async move |this, cx| {
            let posted = posted.await;
            let _ = this.update(cx, |this, cx| {
                this.posting = None;
                if this.generation != generation {
                    return;
                }
                match posted {
                    Ok(()) => {
                        this.replying = None;
                        this.problem = None;
                        this.reply.update(cx, |it, cx| it.set_text("", cx));
                        this.read_threads(cx);
                    }
                    Err(why) => this.problem = Some(why),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub fn is_posting(&self) -> bool {
        self.posting.is_some()
    }

    #[cfg(all(test, unix))]
    pub fn loader_for_tests(&self) -> Loader {
        self.loader.clone().expect("git")
    }

    #[cfg(all(test, unix))]
    pub fn set_loader_for_tests(&mut self, loader: Loader) {
        self.loader = Some(loader);
    }
}
