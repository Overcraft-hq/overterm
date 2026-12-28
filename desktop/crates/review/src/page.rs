//! One review: its files read at once, each file's diff when it is looked at
//! (and the next one ahead of it), so a review of hundreds of files opens as
//! fast as one of three. Swift's `ReviewModel`, a review at a time.

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;

use gpui::{
    App, AppContext as _, Context, Entity, FocusHandle, Focusable as _, ScrollStrategy,
    Subscription, Task, UniformListScrollHandle, WeakEntity, Window,
};
use overterm_field::{Field, FieldColors, FieldEvent, here};
use overterm_git::diff::{self, Kind as LineKind};
use overterm_git::review::{FileFilter, ListRow, Source, SplitRow, list_rows};
use overterm_git::status::{ChangedFile, Kind};
use overterm_platform::{Folder, Platform, checkout_of};
use overterm_window::{ChromeTheme, Workspace};

use crate::load::{Loaded, Loader};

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
    pub rows: Vec<SplitRow>,
    /// Where each change begins: its row.
    pub changes: Vec<usize>,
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
        Self { rows, changes, is_cut }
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
    _filter: Subscription,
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
            _filter: listening,
        }
    }

    pub fn apply(&mut self, theme: &ChromeTheme, cx: &mut Context<Self>) {
        self.theme = *theme;
        let selection = theme.accent.opacity(0.3);
        let colors = FieldColors { text: theme.text, dim: theme.text3, selection };
        self.filter.update(cx, |it, cx| {
            it.colors = colors;
            cx.notify();
        });
        cx.notify();
    }

    pub fn set_shown(&mut self, shown: bool, cx: &mut Context<Self>) {
        self.is_shown = shown;
        if !shown {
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

    pub fn look_at(&mut self, directory: Option<PathBuf>, _: &mut Context<Self>) {
        let home = self.platform.folders().path(Folder::Home).to_owned();
        self.front = directory.map(|it| checkout_of(&it, Some(&home)));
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
        (self.phase, self.change) = (Phase::Loading, None);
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
            });
        }));
        cx.notify();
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
            self.change = None;
            self.diff_scroll.scroll_to_item(0, ScrollStrategy::Top);
        }
        self.selected = Some(path.to_owned());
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
        let starts = match self.selected.as_ref().and_then(|it| self.sides.get(it)) {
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
                self.diff_scroll.scroll_to_item(starts[at], ScrollStrategy::Center);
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
}
