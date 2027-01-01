//! The pane while it is on screen: which checkout it shows, what it read of
//! it, that it goes on being true, and what the person does to it.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use futures::channel::mpsc;
use futures::{FutureExt as _, StreamExt as _};
use gpui::{
    App, AppContext as _, Context, Entity, FocusHandle, Focusable as _, Subscription, Task,
    UniformListScrollHandle, WeakEntity, Window,
};
use overterm_agents::brief::Brief;
use overterm_field::{Field, FieldColors, FieldEvent, here};
use overterm_files::{Files, Marks};
use overterm_git::conflict::{MergeConflict, Side};
use overterm_git::push_remote::{self, Choice};
use overterm_git::status::{ChangedFile, Kind};
use overterm_platform::watch::{Change, Following, Reach};
use overterm_platform::{Folder, Platform, checkout_of};
use overterm_window::{ChromeTheme, Confirmation, Question, Workspace};

use crate::CHANGES;
use crate::card::{self, Action, Card, Hunk, Picks};
use crate::marks::TreeMarks;
use crate::read::{self, Failure, Read, Reader};
use crate::rows::{self, Row};
use crate::scope::{self, Badge, Scope};
use crate::why::{Agents, ByReason, Why};

/// A burst of changes is read once this long after it stops…
const QUIET: Duration = Duration::from_millis(400);
/// …but no later than this after it began: a build that writes all the time
/// would keep a plain wait waiting.
const AT_MOST: Duration = Duration::from_secs(2);
/// Where only git's own folders are followed (Linux: a watch for every folder
/// of a checkout is too many), what is written in the files is read this often.
const EVERY: Duration = Duration::from_secs(5);
/// More files than this, and cards start folded: the pane reads as a list.
pub const FOLDED_ABOVE: usize = 8;

/// What a card holds while it is open.
#[derive(Default)]
pub(crate) struct Open {
    /// `None` until it was read once; what stood there stays meanwhile.
    pub card: Option<Card>,
    reading: Option<Task<()>>,
}

/// The message being written, a checkout's own.
#[derive(Clone, Debug, Default)]
struct Draft {
    message: String,
    amend: bool,
}

pub(crate) struct ChangesPane {
    pub(crate) reader: Option<Reader>,
    platform: Platform,
    pub workspace: WeakEntity<Workspace>,
    pub theme: ChromeTheme,
    pub focus: FocusHandle,
    pub scroll: UniformListScrollHandle,
    /// The checkout of the tab in front.
    pub front: Option<PathBuf>,
    is_shown: bool,
    pub scope: Scope,
    /// Of `front`; `None` until it was read once.
    pub read: Option<Result<Read, Failure>>,
    pub open: HashMap<String, Open>,
    folded: HashMap<String, bool>,
    all_folded: Option<bool>,
    pub picks: HashMap<String, Picks>,
    /// The rows of the list, made again whenever what they show changes.
    pub rows: Vec<Row>,
    /// The file the keyboard is at.
    pub marked: Option<String>,
    /// What didn't work, until something else is done.
    pub failed: Option<String>,
    pub composing: bool,
    pub message: Entity<Field>,
    pub amend: bool,
    pub committing: bool,
    drafts: HashMap<PathBuf, Draft>,
    reading: Option<Task<()>>,
    is_due: bool,
    /// Bumped as the checkout or the scope changes: what was read of another
    /// is dropped when it comes.
    generation: u64,
    hearing: Option<Task<()>>,
    pub(crate) doing: Option<Task<()>>,
    /// The files' panel's checkout while it is on screen, and who draws its marks.
    files_root: Option<PathBuf>,
    files: Option<Files>,
    /// Its marks read where the pane doesn't read that checkout itself.
    marking: Option<Marking>,
    /// What the pane's button says; none where nothing is read.
    pub badge: Option<Badge>,
    /// The branch's commits listed above its files.
    pub commits_open: bool,
    /// A push under way.
    pub pushing: bool,
    /// The agents' logs, and what they say of the checkout shown.
    pub agents: Option<Agents>,
    pub why: Why,
    /// Files whose every reason shows, not the newest alone.
    pub why_open: HashSet<String>,
    pub reasoning: Option<Task<()>>,
    pub reason_again: bool,
    /// By Reason: the uncommitted list as the reasons that made its hunks.
    pub by_reason: bool,
    /// What By Reason read last; none until it did.
    pub grouped: Option<ByReason>,
    pub grouping: Option<Task<()>>,
    /// The message Draft or Commit Alone wrote, while nobody changed it.
    pub prefilled: Option<String>,
    /// `?`'s sheet of the pane's keys: any key closes it.
    pub shows_keys: bool,
    _message: Subscription,
    /// How often the checkout was read.
    #[cfg(test)]
    pub reads: usize,
    /// The files' marks as they were given last.
    #[cfg(test)]
    pub given: Option<Marks>,
}

/// The files' marks of a checkout the pane doesn't show: its status alone.
struct Marking {
    root: PathBuf,
    _hearing: Option<Task<()>>,
    reading: Option<Task<()>>,
    is_due: bool,
}

impl ChangesPane {
    pub fn new(
        reader: Option<Reader>,
        platform: Platform,
        workspace: WeakEntity<Workspace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let message = cx.new(|cx| Field::area("Message", 2, 8, cx).stops());
        let listening =
            here::subscribe(&message, window, cx, |this: &mut Self, _, event, window, cx| {
                match event {
                    FieldEvent::Entered(_) => this.commit(window, cx),
                    FieldEvent::Escaped => {
                        this.composing = false;
                        window.focus(&this.focus, cx);
                        cx.notify();
                    }
                    FieldEvent::Changed => this.keep_draft(cx),
                    _ => {}
                }
            });
        Self {
            reader,
            platform,
            workspace,
            theme: ChromeTheme::default(),
            focus: cx.focus_handle(),
            scroll: UniformListScrollHandle::new(),
            front: None,
            is_shown: false,
            scope: Scope::default(),
            read: None,
            open: HashMap::new(),
            folded: HashMap::new(),
            all_folded: None,
            picks: HashMap::new(),
            rows: Vec::new(),
            marked: None,
            failed: None,
            composing: false,
            message,
            amend: false,
            committing: false,
            drafts: HashMap::new(),
            reading: None,
            is_due: false,
            generation: 0,
            hearing: None,
            doing: None,
            files_root: None,
            files: None,
            marking: None,
            badge: None,
            commits_open: false,
            pushing: false,
            agents: None,
            why: Why::default(),
            why_open: HashSet::new(),
            reasoning: None,
            reason_again: false,
            by_reason: false,
            grouped: None,
            grouping: None,
            prefilled: None,
            shows_keys: false,
            _message: listening,
            #[cfg(test)]
            reads: 0,
            #[cfg(test)]
            given: None,
        }
    }

    pub fn apply(&mut self, theme: &ChromeTheme, cx: &mut Context<Self>) {
        self.theme = *theme;
        let selection = theme.accent.opacity(0.3);
        let colors = FieldColors { text: theme.text, dim: theme.text3, selection };
        self.message.update(cx, |it, cx| {
            it.colors = colors;
            cx.notify();
        });
        cx.notify();
    }

    pub fn set_shown(&mut self, shown: bool, cx: &mut Context<Self>) {
        if self.is_shown == shown {
            return;
        }
        self.is_shown = shown;
        if !shown {
            // Nothing is read for a pane nobody sees: what stands stays.
            (self.hearing, self.reading, self.is_due) = (None, None, false);
            (self.reasoning, self.reason_again, self.grouping) = (None, false, None);
            for open in self.open.values_mut() {
                open.reading = None;
            }
            self.settle_marks(cx);
            return;
        }
        self.hearing = self.follow(self.front.clone(), Self::reads, cx);
        self.reads(cx);
        self.settle_marks(cx);
    }

    pub fn look_at(&mut self, directory: Option<PathBuf>, cx: &mut Context<Self>) {
        let home = self.platform.folders().path(Folder::Home).to_owned();
        let front = directory.map(|it| checkout_of(&it, Some(&home)));
        if self.front == front {
            return;
        }
        self.keep_draft(cx);
        self.front = front;
        self.generation += 1;
        (self.read, self.reading, self.is_due, self.hearing) = (None, None, false, None);
        (self.open, self.folded, self.all_folded, self.picks) =
            (HashMap::new(), HashMap::new(), None, HashMap::new());
        (self.marked, self.failed) = (None, None);
        (self.why, self.why_open, self.reasoning, self.reason_again) =
            (Why::default(), HashSet::new(), None, false);
        (self.grouped, self.grouping, self.prefilled) = (None, None, None);
        let draft = self.front.as_ref().and_then(|it| self.drafts.get(it)).cloned();
        let draft = draft.unwrap_or_default();
        self.amend = draft.amend;
        self.message.update(cx, |it, cx| it.set_text(&draft.message, cx));
        self.rows.clear();
        if self.is_shown {
            self.hearing = self.follow(self.front.clone(), Self::reads, cx);
            self.reads(cx);
        }
        self.settle_marks(cx);
        cx.notify();
    }

    fn keep_draft(&mut self, cx: &App) {
        let Some(front) = self.front.clone() else { return };
        let message = self.message.read(cx).text().to_owned();
        self.drafts.insert(front, Draft { message, amend: self.amend });
    }

    /// Follows a checkout, and git's state outside it — once git says it is
    /// a work tree: a tab in the home folder would follow all of it. `again`
    /// once a burst of changes is over.
    fn follow(
        &self,
        root: Option<PathBuf>,
        again: fn(&mut Self, &mut Context<Self>),
        cx: &mut Context<Self>,
    ) -> Option<Task<()>> {
        let (root, reader) = (root?, self.reader.clone()?);
        let watchers = self.platform.watchers().clone();
        let (tell, mut heard) = mpsc::unbounded::<()>();
        Some(cx.spawn(async move |this, cx| {
            if !reader.is_work_tree(&root).await {
                return;
            }
            let mut folders = reader.outside(&root).await;
            let whole = !cfg!(target_os = "linux");
            if whole {
                folders.insert(0, root.clone());
            } else {
                folders.push(root.join(".git"));
            }
            // Followed for as long as this task lives.
            let _following: Vec<Following> = folders
                .iter()
                .filter_map(|folder| {
                    let tell = tell.clone();
                    let hear = move |changes: &[Change]| {
                        if changes.iter().any(counts) {
                            let _ = tell.unbounded_send(());
                        }
                    };
                    watchers.follow(folder, Reach::All, hear).ok()
                })
                .collect();
            drop(tell);
            let executor = cx.background_executor().clone();
            let timer = |it| executor.timer(it);
            loop {
                let first = if whole {
                    heard.next().await
                } else {
                    futures::select! {
                        it = heard.next() => it,
                        _ = timer(EVERY).fuse() => Some(()),
                    }
                };
                if first.is_none() {
                    return;
                }
                let began = Instant::now();
                loop {
                    let left = AT_MOST.saturating_sub(began.elapsed());
                    futures::select! {
                        it = heard.next() => if it.is_none() { return },
                        _ = timer(QUIET.min(left)).fuse() => break,
                    }
                    if began.elapsed() >= AT_MOST {
                        break;
                    }
                }
                if this.update(cx, again).is_err() {
                    return;
                }
            }
        }))
    }

    /// Reads it again, once for all that asked meanwhile.
    pub fn reads(&mut self, cx: &mut Context<Self>) {
        let (Some(root), Some(reader)) = (self.front.clone(), self.reader.clone()) else {
            return;
        };
        if !self.is_shown {
            return;
        }
        if self.reading.is_some() {
            self.is_due = true;
            return;
        }
        #[cfg(test)]
        {
            self.reads += 1;
        }
        let generation = self.generation;
        let ignored = self.files_root.as_ref() == Some(&root);
        let read = cx.background_spawn(async move { reader.read(&root, true, ignored).await });
        self.reading = Some(cx.spawn(async move |this, cx| {
            let read = read.await;
            let _ = this.update(cx, |this, cx| {
                this.reading = None;
                if this.generation == generation {
                    this.takes(read, cx);
                }
                if std::mem::take(&mut this.is_due) {
                    this.reads(cx);
                }
            });
        }));
    }

    fn takes(&mut self, read: Result<Read, Failure>, cx: &mut Context<Self>) {
        self.read = Some(read);
        if let (Some(root), Some(Ok(read))) = (self.front.clone(), &self.read) {
            let badge = Badge::of(&read.files, &read.branch_files);
            let read = read.clone();
            self.set_badge(Some(badge), cx);
            if self.files_root.as_ref() == Some(&root) {
                self.give_marks(&root, &read, cx);
            }
        }
        let paths: Vec<String> = self.files().iter().map(|it| it.path.clone()).collect();
        // A card not shown before starts as the list says; one shown stays as it was left.
        let starts = self.all_folded.unwrap_or(paths.len() > FOLDED_ABOVE);
        for path in &paths {
            self.folded.entry(path.clone()).or_insert(starts);
        }
        self.open.retain(|path, _| paths.contains(path));
        self.picks.retain(|path, _| paths.contains(path));
        if self.marked.as_ref().is_none_or(|it| !paths.contains(it)) {
            self.marked = paths.first().cloned();
        }
        // Every open card is read again: what changed may be in any.
        let open: Vec<String> = paths.into_iter().filter(|it| !self.is_folded(it)).collect();
        for path in open {
            self.read_card(path, cx);
        }
        if matches!(self.read, Some(Ok(_))) {
            self.read_why(cx);
            self.read_groups(cx);
        }
        self.lay(cx);
    }

    /// The scope shown: Branch only when there is something to compare with.
    pub fn shown_scope(&self) -> Scope {
        match &self.read {
            Some(Ok(read)) => read.shown_scope(self.scope),
            _ => Scope::Uncommitted,
        }
    }

    pub fn files(&self) -> &[ChangedFile] {
        match &self.read {
            Some(Ok(read)) => read.shown(self.scope),
            _ => &[],
        }
    }

    pub fn is_folded(&self, path: &str) -> bool {
        self.folded.get(path).copied().unwrap_or(true)
    }

    /// Every card shown is folded: the header offers Expand All.
    pub fn every_card_folded(&self) -> bool {
        self.files().iter().all(|it| self.is_folded(&it.path))
    }

    /// The rows again, from what is read and open.
    pub fn lay(&mut self, cx: &mut Context<Self>) {
        let uncommitted = self.shown_scope() == Scope::Uncommitted;
        self.rows = rows::lay(
            self.files(),
            |path| match self.is_folded(path) {
                true => None,
                false => Some(self.open.get(path).and_then(|it| it.card.as_ref())),
            },
            |path| self.why_rows(path),
            uncommitted,
        );
        cx.notify();
    }

    fn read_card(&mut self, path: String, cx: &mut Context<Self>) {
        let (Some(root), Some(reader)) = (self.front.clone(), self.reader.clone()) else { return };
        let Some(file) = self.files().iter().find(|it| it.path == path).cloned() else { return };
        let merge_base = match (&self.read, self.shown_scope()) {
            (Some(Ok(read)), Scope::Branch) => read.comparison.merge_base().map(str::to_owned),
            _ => None,
        };
        let generation = self.generation;
        let read = cx.background_spawn(async move {
            reader.card(&root, &file, merge_base.as_deref(), card::LINES).await
        });
        let key = path.clone();
        let reading = cx.spawn(async move |this, cx| {
            let card = read.await;
            let _ = this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                if let Some(open) = this.open.get_mut(&key) {
                    if open.card.as_ref().is_some_and(|it| it.lines != card.lines) {
                        // A pick is a line's id: gone once the lines are others.
                        this.picks.remove(&key);
                    }
                    open.card = Some(card);
                    open.reading = None;
                }
                this.lay(cx);
            });
        });
        self.open.entry(path).or_default().reading = Some(reading);
    }

    /// A press on a card's head: opened, its diff is read.
    pub fn toggle_fold(&mut self, path: &str, cx: &mut Context<Self>) {
        let folded = !self.is_folded(path);
        self.folded.insert(path.to_owned(), folded);
        self.marked = Some(path.to_owned());
        if folded {
            self.open.remove(path);
            self.picks.remove(path);
        } else {
            self.read_card(path.to_owned(), cx);
        }
        self.lay(cx);
    }

    /// Collapse All, Expand All: every card, and those that come after.
    pub fn fold_all(&mut self, fold: bool, cx: &mut Context<Self>) {
        self.all_folded = Some(fold);
        let paths: Vec<String> = self.files().iter().map(|it| it.path.clone()).collect();
        for path in paths {
            self.folded.insert(path.clone(), fold);
            match fold {
                true => drop(self.open.remove(&path)),
                false => self.read_card(path, cx),
            }
        }
        if fold {
            self.picks.clear();
        }
        self.lay(cx);
    }

    pub fn choose(&mut self, scope: Scope, cx: &mut Context<Self>) {
        if self.scope == scope {
            return;
        }
        self.scope = scope;
        self.generation += 1;
        (self.open, self.picks) = (HashMap::new(), HashMap::new());
        self.reading = None;
        if let Some(Ok(read)) = self.read.clone() {
            // What was read holds both lists: shown at once, then read again.
            self.takes(Ok(read), cx);
        }
        self.reads(cx);
    }

    pub fn pick(&mut self, path: &str, line: usize, extend: bool, cx: &mut Context<Self>) {
        let Some(card) = self.open.get(path).and_then(|it| it.card.as_ref()) else { return };
        let picks = self.picks.entry(path.to_owned()).or_default();
        card.pick(picks, line, extend);
        if picks.lines.is_empty() {
            self.picks.remove(path);
        }
        cx.notify();
    }

    pub fn clear_picks(&mut self, cx: &mut Context<Self>) {
        if !self.picks.is_empty() {
            self.picks.clear();
            cx.notify();
        }
    }

    pub fn walk(&mut self, by: isize, cx: &mut Context<Self>) {
        let files = self.files();
        let at = files.iter().position(|it| Some(&it.path) == self.marked.as_ref());
        let last = files.len().saturating_sub(1);
        let to = at.map_or(0, |it| it.saturating_add_signed(by).min(last));
        self.marked = files.get(to).map(|it| it.path.clone());
        let row = self.rows.iter().position(|it| match it {
            Row::File(at) => *at == to,
            _ => false,
        });
        if let Some(row) = row {
            self.scroll.scroll_to_item(row, gpui::ScrollStrategy::Center);
        }
        cx.notify();
    }

    // The files' marks, and the button's counts.

    pub fn mark_files(&mut self, files: Files) {
        self.files = Some(files);
    }

    /// The files' panel shows this checkout from now on, or none while it isn't on screen.
    pub fn files_look(&mut self, root: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.files_root == root {
            return;
        }
        self.files_root = root;
        if self.is_shown && self.front.is_some() && self.front == self.files_root {
            // What the pane read has no ignored files: read again with them.
            self.reads(cx);
        }
        self.settle_marks(cx);
    }

    /// Who reads the files' marks: the pane where it shows that checkout, else
    /// a status of its own, else nobody.
    fn settle_marks(&mut self, cx: &mut Context<Self>) {
        let pane_reads = self.is_shown && self.front.is_some() && self.front == self.files_root;
        let Some(root) = self.files_root.clone().filter(|_| !pane_reads) else {
            self.marking = None;
            if !self.is_shown && self.files_root.is_none() {
                self.set_badge(None, cx);
            }
            return;
        };
        if self.marking.as_ref().is_some_and(|it| it.root == root) {
            return;
        }
        let hearing = self.follow(Some(root.clone()), Self::read_marks, cx);
        self.marking = Some(Marking { root, _hearing: hearing, reading: None, is_due: false });
        self.read_marks(cx);
    }

    fn read_marks(&mut self, cx: &mut Context<Self>) {
        let Some(reader) = self.reader.clone() else { return };
        let Some(marking) = &mut self.marking else { return };
        if marking.reading.is_some() {
            marking.is_due = true;
            return;
        }
        let root = marking.root.clone();
        let asked = root.clone();
        let read = cx.background_spawn(async move { reader.read(&asked, false, true).await });
        marking.reading = Some(cx.spawn(async move |this, cx| {
            let read = read.await;
            let _ = this.update(cx, |this, cx| {
                let Some(marking) = this.marking.as_mut().filter(|it| it.root == root) else {
                    return;
                };
                marking.reading = None;
                let again = std::mem::take(&mut marking.is_due);
                match read {
                    Ok(read) => {
                        if !this.is_shown {
                            this.set_badge(Some(Badge::of(&read.files, &[])), cx);
                        }
                        this.give_marks(&root, &read, cx);
                    }
                    Err(_) => this.give(Marks::new(), cx),
                }
                if again {
                    this.read_marks(cx);
                }
            });
        }));
    }

    #[cfg(test)]
    pub fn marking_root(&self) -> Option<&Path> {
        self.marking.as_ref().map(|it| it.root.as_path())
    }

    fn give_marks(&mut self, root: &Path, read: &Read, cx: &mut Context<Self>) {
        self.give(TreeMarks::of(&read.files).marks(root, &read.ignored), cx);
    }

    fn give(&mut self, marks: Marks, cx: &mut Context<Self>) {
        #[cfg(test)]
        {
            self.given = Some(marks.clone());
        }
        if let Some(files) = &self.files {
            files.set_marks(marks, cx);
        }
    }

    fn set_badge(&mut self, badge: Option<Badge>, cx: &mut Context<Self>) {
        if self.badge != badge {
            self.badge = badge;
            // The strip draws it.
            let _ = self.workspace.update(cx, |_, cx| cx.notify());
        }
    }

    // What is done.

    /// Runs `does` in the checkout shown, then reads it again; what it said
    /// when it didn't work stands in the pane.
    pub(crate) fn doing<F>(
        &mut self,
        cx: &mut Context<Self>,
        does: impl FnOnce(Reader, PathBuf) -> F + 'static,
    ) where
        F: Future<Output = Result<(), String>> + Send + 'static,
    {
        let (Some(root), Some(reader)) = (self.front.clone(), self.reader.clone()) else { return };
        let done = cx.background_spawn(does(reader, root));
        self.doing = Some(cx.spawn(async move |this, cx| {
            let done = done.await;
            let _ = this.update(cx, |this, cx| {
                this.failed = done.err();
                this.doing = None;
                this.reads(cx);
                cx.notify();
            });
        }));
    }

    /// Stages the whole file, or unstages it when it is all staged.
    pub fn toggle_staged(&mut self, file: &ChangedFile, cx: &mut Context<Self>) {
        let file = file.clone();
        let staged_whole = file.staged && !file.unstaged;
        self.doing(cx, move |reader, root| async move {
            let arguments = match staged_whole {
                true => read::unstage_arguments(&file),
                false => read::stage_arguments(&file),
            };
            reader.does(&root, &arguments, None).await
        });
    }

    pub fn stage_all(&mut self, cx: &mut Context<Self>) {
        self.doing(
            cx,
            |reader, root| async move { reader.does(&root, &["add", "--all"], None).await },
        );
    }

    /// Everything out of the index, the files left as they are.
    pub fn unstage_all(&mut self, cx: &mut Context<Self>) {
        let has_head = matches!(&self.read, Some(Ok(read)) if read.head.is_some());
        self.doing(cx, move |reader, root| async move {
            let arguments: &[&str] = match has_head {
                true => &["restore", "--staged", "--", "."],
                // Before the first commit there is no HEAD to restore from.
                false => &["rm", "-r", "--cached", "--quiet", "--", "."],
            };
            reader.does(&root, arguments, None).await
        });
    }

    /// A hunk, or the lines picked in it, into the index or out of it; a
    /// Discard is asked first.
    pub fn act(
        &mut self,
        path: &str,
        hunk: usize,
        action: Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(card) = self.open.get(path).and_then(|it| it.card.as_ref()) else { return };
        let picks = self.picks.get(path).filter(|it| {
            it.lines.first().is_some_and(|line| card.hunk_of.get(line) == Some(&hunk))
        });
        let made: Result<Hunk, String> = match picks {
            Some(picks) => card.picked_hunk(picks, action),
            None => card.hunks.get(&hunk).cloned().ok_or_else(|| "That hunk is gone.".into()),
        };
        let lines = picks.map(|it| it.lines.len());
        let hunk = match made {
            Ok(it) => it,
            Err(why) => {
                self.failed = Some(why);
                cx.notify();
                return;
            }
        };
        self.picks.remove(path);
        if action != Action::Discard {
            self.apply_now(hunk, action, cx);
            return;
        }
        let what = match lines {
            Some(1) => "1 line".to_owned(),
            Some(many) => format!("{many} lines"),
            None => "this hunk".to_owned(),
        };
        let asks = Confirmation {
            title: format!("Discard {what} of {path}?").into(),
            scope: self.front.as_ref().map(|it| it.display().to_string().into()),
            lines: vec!["The file loses those changes: git can't give them back.".into()],
            button: "Discard".into(),
            is_destructive: true,
            ..Confirmation::default()
        };
        let (this, asked_in) = (cx.weak_entity(), self.front.clone());
        self.confirm(asks, window, cx, move |yes, _, cx| {
            let _ = this.update(cx, |this, cx| {
                // Asked in one checkout, never done in another the pane moved to.
                if !yes || this.front != asked_in {
                    return;
                }
                this.apply_now(hunk, action, cx);
            });
        });
    }

    pub fn apply_now(&mut self, hunk: Hunk, action: Action, cx: &mut Context<Self>) {
        self.doing(cx, move |reader, root| async move { reader.apply(&root, &hunk, action).await });
    }

    /// A file's changes thrown away, asked first: back to HEAD, or, where HEAD
    /// doesn't have it, to the Trash.
    pub fn discard(&mut self, file: &ChangedFile, window: &mut Window, cx: &mut Context<Self>) {
        let goes = matches!(file.kind, Kind::Untracked | Kind::Added);
        let line = match goes {
            true => "It goes to the Trash.",
            false => "Staged and unstaged changes go: git can't give them back.",
        };
        let asks = Confirmation {
            title: format!("Discard the changes to {}?", file.path).into(),
            scope: self.front.as_ref().map(|it| it.display().to_string().into()),
            lines: vec![line.into()],
            button: "Discard".into(),
            is_destructive: true,
            ..Confirmation::default()
        };
        let (this, asked_in, file) = (cx.weak_entity(), self.front.clone(), file.clone());
        self.confirm(asks, window, cx, move |yes, _, cx| {
            let _ = this.update(cx, |this, cx| {
                if yes && this.front == asked_in {
                    this.discard_now(file, cx);
                }
            });
        });
    }

    pub fn discard_now(&mut self, file: ChangedFile, cx: &mut Context<Self>) {
        let trash = self.platform.trash();
        self.doing(cx, move |reader, root| async move {
            if !matches!(file.kind, Kind::Untracked | Kind::Added) {
                return reader.does(&root, &read::discard_arguments(&file), None).await;
            }
            if file.kind == Kind::Added {
                let out = ["rm", "--cached", "--force", "--quiet", "--", &file.path];
                reader.does(&root, &out, None).await?;
            }
            trash.put(&root.join(&file.path)).map(|_| ()).map_err(|it| it.to_string())
        });
    }

    fn confirm(
        &self,
        asks: Confirmation,
        window: &mut Window,
        cx: &mut Context<Self>,
        answered: impl FnOnce(bool, &mut Window, &mut App) + 'static,
    ) {
        let workspace = self.workspace.clone();
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| it.confirm(asks, answered, window, cx));
        });
    }

    pub fn compose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.composing = true;
        let focus = self.message.focus_handle(cx);
        window.focus(&focus, cx);
        cx.notify();
    }

    /// Amend on: an empty message starts from the last one, as git's editor would.
    pub fn set_amend(&mut self, amend: bool, cx: &mut Context<Self>) {
        self.amend = amend;
        self.keep_draft(cx);
        cx.notify();
        let empty = self.message.read(cx).text().trim().is_empty();
        let (Some(root), Some(reader)) = (self.front.clone(), self.reader.clone()) else { return };
        if !amend || !empty {
            return;
        }
        let last = cx.background_spawn(async move { reader.last_message(&root).await });
        let asked_in = self.front.clone();
        cx.spawn(async move |this, cx| {
            let Some(last) = last.await else { return };
            let _ = this.update(cx, |this, cx| {
                let still = this.message.read(cx).text().is_empty();
                if this.amend && still && this.front == asked_in {
                    this.message.update(cx, |it, cx| it.set_text(&last, cx));
                    this.keep_draft(cx);
                }
            });
        })
        .detach();
    }

    /// What is staged — or, nothing staged and not amending, everything — with
    /// the message. The message goes when it worked.
    pub fn commit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let message = self.message.read(cx).text().trim().to_owned();
        if message.is_empty() || self.committing {
            return;
        }
        let staged = self.read.as_ref().and_then(|it| it.as_ref().ok());
        let staged = staged.is_some_and(|it| it.files.iter().any(|file| file.staged));
        let (all, amend) = (!staged && !self.amend, self.amend);
        let (Some(root), Some(reader)) = (self.front.clone(), self.reader.clone()) else { return };
        self.committing = true;
        cx.notify();
        let done = cx.background_spawn(async move {
            if all {
                reader.does(&root, &["add", "--all"], None).await?;
            }
            let mut arguments = vec!["commit", "-m", &message];
            if amend {
                arguments.push("--amend");
            }
            reader.does(&root, &arguments, None).await
        });
        let focus = self.focus.clone();
        cx.spawn_in(window, async move |this, cx| {
            let done = done.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.committing = false;
                match done {
                    Ok(()) => {
                        this.failed = None;
                        (this.composing, this.amend) = (false, false);
                        this.message.update(cx, |it, cx| it.set_text("", cx));
                        this.keep_draft(cx);
                        window.focus(&focus, cx);
                    }
                    Err(why) => this.failed = Some(why),
                }
                this.reads(cx);
                cx.notify();
            });
        })
        .detach();
    }

    // A merge, rebase, cherry-pick or revert that stopped on conflicts.

    fn read_now(&self) -> Option<&Read> {
        self.read.as_ref()?.as_ref().ok()
    }

    /// Takes one side's version of a conflicted file, asked first: the other's
    /// changes to it are gone.
    pub fn take_side(
        &mut self,
        path: &str,
        side: Side,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(read) = self.read_now() else { return };
        let Some(progress) = read.conflicts.as_ref() else { return };
        let Some(file) = progress.unresolved.iter().find(|it| it.path == path) else { return };
        let Some(conflict) = MergeConflict::of(file) else { return };
        let operation = progress.operation.unwrap_or(overterm_git::state::InProgress::Merge);
        let titles = operation.side_titles(read.branch.as_deref());
        let title = MergeConflict::take_title(side, Some(&conflict), (&titles.0, &titles.1));
        let asks = Confirmation {
            title: format!("{} {path}", title.trim_end_matches('…')).into(),
            scope: self.front.as_ref().map(|it| it.display().to_string().into()),
            lines: vec![
                "The other side's changes to it are gone; it is staged as resolved.".into(),
            ],
            button: "Take It".into(),
            is_destructive: true,
            ..Confirmation::default()
        };
        let commands = conflict.arguments(side, path);
        let (this, asked_in) = (cx.weak_entity(), self.front.clone());
        self.confirm(asks, window, cx, move |yes, _, cx| {
            let _ = this.update(cx, |this, cx| {
                if !yes || this.front != asked_in {
                    return;
                }
                this.doing(cx, move |reader, root| async move {
                    for command in commands {
                        let words: Vec<&str> = command.iter().map(String::as_str).collect();
                        reader.does(&root, &words, None).await?;
                    }
                    Ok(())
                });
            });
        });
    }

    /// `git add`: the file is resolved as it stands. Markers left in it are asked about.
    pub fn mark_resolved(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        let left = self.read_now().and_then(|it| it.conflicts.as_ref());
        let left = left.and_then(|it| it.markers.get(path)).map_or(0, |it| it.conflicts);
        let path = path.to_owned();
        let add = move |this: &mut Self, cx: &mut Context<Self>| {
            this.doing(cx, move |reader, root| async move {
                reader.does(&root, &["add", "--", &path], None).await
            });
        };
        if left == 0 {
            return add(self, cx);
        }
        let asks = Confirmation {
            title: "Mark it resolved with markers left?".into(),
            scope: self.front.as_ref().map(|it| it.display().to_string().into()),
            lines: vec![match left {
                1 => "1 conflict still has its markers in the file.".into(),
                many => format!("{many} conflicts still have their markers in the file.").into(),
            }],
            button: "Mark Resolved".into(),
            ..Confirmation::default()
        };
        let (this, asked_in) = (cx.weak_entity(), self.front.clone());
        self.confirm(asks, window, cx, move |yes, _, cx| {
            let _ = this.update(cx, |this, cx| {
                if yes && this.front == asked_in {
                    add(this, cx);
                }
            });
        });
    }

    /// Continued with the message git prepared: once nothing is in conflict.
    pub fn continue_operation(&mut self, cx: &mut Context<Self>) {
        let progress = self.read_now().and_then(|it| it.conflicts.clone());
        let Some(operation) = progress.as_ref().and_then(|it| it.operation) else { return };
        if progress.is_some_and(|it| !it.unresolved.is_empty()) {
            self.failed = Some("Resolve every file first.".into());
            return cx.notify();
        }
        self.doing(cx, move |reader, root| async move {
            let words = operation.continue_arguments();
            let words: Vec<&str> = words.iter().map(String::as_str).collect();
            reader.does(&root, &words, None).await
        });
    }

    pub fn abort_operation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let progress = self.read_now().and_then(|it| it.conflicts.clone());
        let Some(operation) = progress.and_then(|it| it.operation) else { return };
        let asks = Confirmation {
            title: format!("Abort the {}?", operation.command()).into(),
            scope: self.front.as_ref().map(|it| it.display().to_string().into()),
            lines: vec![
                "The checkout goes back to where it was before it began.".into(),
                "What was resolved so far is lost.".into(),
            ],
            button: "Abort".into(),
            is_destructive: true,
            ..Confirmation::default()
        };
        let (this, asked_in) = (cx.weak_entity(), self.front.clone());
        self.confirm(asks, window, cx, move |yes, _, cx| {
            let _ = this.update(cx, |this, cx| {
                if !yes || this.front != asked_in {
                    return;
                }
                this.doing(cx, move |reader, root| async move {
                    let words = operation.abort_arguments();
                    let words: Vec<&str> = words.iter().map(String::as_str).collect();
                    reader.does(&root, &words, None).await
                });
            });
        });
    }

    /// The conflicts handed to an agent of the checkout's: each file and what
    /// each side did; the continue stays the person's.
    pub fn conflicts_brief(&self) -> Option<String> {
        let read = self.read_now()?;
        let progress = read.conflicts.as_ref().filter(|it| !it.unresolved.is_empty())?;
        Some(progress.brief(read.branch.as_deref()))
    }

    pub fn ask_agent_about_conflicts(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = self.conflicts_brief() else { return };
        let brief = Brief {
            subject: "the conflicts".into(),
            text,
            is_made: true,
            folder: self.front.clone(),
            ..Brief::default()
        };
        let workspace = self.workspace.clone();
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| it.ask_agent(brief, window, cx));
        });
    }

    // Push.

    /// Whether Push is offered, and what it says: commits not on the upstream,
    /// or a branch not pushed yet.
    pub fn push_words(&self) -> Option<String> {
        let read = self.read_now()?;
        read.branch.as_ref()?;
        read.head.as_ref()?;
        let tracking = &read.tracking;
        match &tracking.upstream {
            Some(upstream) if tracking.ahead > 0 => {
                Some(format!("↑{} to {upstream}", tracking.ahead))
            }
            Some(_) => None,
            None => Some("Not pushed yet".into()),
        }
    }

    /// To its upstream; the first time to the remote git's settings name, or
    /// the one the person picks where there are several — it becomes the upstream.
    pub fn push(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(read) = self.read_now().cloned() else { return };
        let (Some(branch), Some(root), Some(reader)) =
            (read.branch.clone(), self.front.clone(), self.reader.clone())
        else {
            return;
        };
        if self.pushing {
            return;
        }
        if read.tracking.upstream.is_some() {
            return self.push_to(None, branch, cx);
        }
        let choice = cx.background_spawn({
            let branch = branch.clone();
            async move { reader.push_remote(&root, &branch).await }
        });
        let (workspace, asked_in) = (self.workspace.clone(), self.front.clone());
        cx.spawn_in(window, async move |this, cx| {
            let choice = choice.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if this.front != asked_in {
                    return;
                }
                match choice {
                    Choice::Remote(remote) => this.push_to(Some(remote), branch, cx),
                    Choice::None => {
                        this.failed = Some("There is no remote to push to.".into());
                        cx.notify();
                    }
                    Choice::Ask { mut remotes, suggested } => {
                        if let Some(at) =
                            suggested.and_then(|it| remotes.iter().position(|r| *r == it))
                        {
                            let first = remotes.remove(at);
                            remotes.insert(0, first);
                        }
                        let question = Question {
                            title: format!("Push {branch} to which remote?").into(),
                            words: "It becomes the branch's upstream.".into(),
                            answers: remotes.iter().map(|it| it.clone().into()).collect(),
                        };
                        let pane = cx.weak_entity();
                        window.defer(cx, move |window, cx| {
                            let _ = workspace.update(cx, |it, cx| {
                                let answered = move |_: &mut Workspace,
                                                     answer: Option<usize>,
                                                     _: &mut Window,
                                                     cx: &mut Context<Workspace>| {
                                    let Some(remote) = answer.and_then(|it| remotes.get(it)) else {
                                        return;
                                    };
                                    let remote = remote.clone();
                                    let _ = pane.update(cx, |it, cx| {
                                        if it.front == asked_in {
                                            it.push_to(Some(remote), branch, cx);
                                        }
                                    });
                                };
                                it.ask_corner(question, answered, window, cx);
                            });
                        });
                    }
                }
            });
        })
        .detach();
    }

    fn push_to(&mut self, remote: Option<String>, branch: String, cx: &mut Context<Self>) {
        let (Some(root), Some(reader)) = (self.front.clone(), self.reader.clone()) else { return };
        let arguments = match &remote {
            Some(remote) => push_remote::push_arguments(remote, &branch, true),
            None => vec!["push".to_owned()],
        };
        self.pushing = true;
        let done = cx.background_spawn(async move {
            let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
            reader.does(&root, &words, None).await
        });
        cx.spawn(async move |this, cx| {
            let done = done.await;
            let _ = this.update(cx, |this, cx| {
                this.pushing = false;
                this.failed = done.err();
                this.reads(cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn toggle_commits(&mut self, cx: &mut Context<Self>) {
        self.commits_open = !self.commits_open;
        cx.notify();
    }

    pub fn close(&self, window: &mut Window, cx: &mut Context<Self>) {
        let workspace = self.workspace.clone();
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| it.close_aside(CHANGES.id, window, cx));
        });
    }

    /// The review page (`overterm-review`), of the branch of the tab in front.
    pub fn review(&self, window: &mut Window, cx: &mut Context<Self>) {
        let workspace = self.workspace.clone();
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| drop(it.show_page("review", window, cx)));
        });
    }

    pub fn open_file(&self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(root), workspace) = (self.front.clone(), self.workspace.clone()) else { return };
        let file = root.join(path);
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| drop(it.open_file(&file, window, cx)));
        });
    }

    pub fn copy(&self, text: String, cx: &mut Context<Self>) {
        let _ = self.workspace.update(cx, |it, cx| it.copy(text, cx));
    }

    /// What stands there instead of files.
    pub fn empty(&self) -> Option<String> {
        if self.reader.is_none() {
            return Some("There is no git on this computer’s PATH.".into());
        }
        let Some(read) = &self.read else {
            return Some(match self.front {
                Some(_) => "Reading…".into(),
                None => "This tab is in no folder.".into(),
            });
        };
        match read {
            Err(Failure::NotARepository) => Some("Not a git repository".into()),
            Err(Failure::Other(why)) => Some(why.clone()),
            Ok(_) if self.files().is_empty() => Some(match self.shown_scope() {
                Scope::Uncommitted => "Nothing to commit: the checkout is as HEAD has it.".into(),
                Scope::Branch => "Nothing changed since the branch left its base.".into(),
            }),
            Ok(_) => None,
        }
    }

    /// Under the switch with Branch picked: what it compares with, or why it can't.
    pub fn scope_note(&self) -> Option<String> {
        let Some(Ok(read)) = &self.read else { return None };
        if self.scope != Scope::Branch {
            return None;
        }
        match &read.comparison {
            scope::Comparison::Since { base, .. } => Some(format!(
                "Since {base} · {}",
                scope::commit_count(read.commits.len(), read.more_commits)
            )),
            other => other.unavailable(),
        }
    }

    /// The picked lines' text, as the file has them.
    pub fn picked_text(&self) -> Option<String> {
        let (path, picks) = self.picks.iter().next()?;
        let card = self.open.get(path)?.card.as_ref()?;
        let lines = card.lines.iter().filter(|it| picks.lines.contains(&it.id));
        Some(lines.map(|it| it.text.as_str()).collect::<Vec<_>>().join("\n"))
    }
}

/// Whether a change says something of the checkout.
fn counts(change: &Change) -> bool {
    let path = match change {
        Change::Item(item) => &item.path,
        Change::In(folder) | Change::Rescan(folder) => folder,
        Change::Unwatched { .. } | Change::RootGone(_) => return true,
    };
    !scope::is_noise(&path.to_string_lossy())
}
