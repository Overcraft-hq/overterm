//! The panel while it is on screen: which checkout it shows, what it read of
//! it and goes on reading as git's own folders change, and what the person
//! has git do there.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use futures::channel::mpsc;
use futures::{FutureExt as _, StreamExt as _};
use gpui::{
    App, AppContext as _, Context, Entity, FocusHandle, Focusable as _, Subscription, Task,
    UniformListScrollHandle, WeakEntity, Window,
};
use overterm_field::{Field, FieldColors, FieldEvent, here};
use overterm_git::push_remote::Choice;
use overterm_git::refs::Branch;
use overterm_git::show::CommitDetail;
use overterm_git::stash::Stash;
use overterm_github::lists::PullLists;
use overterm_layout::Opening;
use overterm_platform::watch::{Change, Following, Reach};
use overterm_platform::{Folder, Platform, checkout_of};
use overterm_window::{BranchNote, ChromeTheme, Confirmation, Question, Workspace};

use crate::read::{self, Overview, Reader, Work};
use crate::section::{History, Row, Section, Sections};

/// A burst of changes in git's folders is read once this long after it stops…
const QUIET: Duration = Duration::from_millis(400);
/// …but no later than this after it began.
const AT_MOST: Duration = Duration::from_secs(2);

/// Who opens a commit for review: its checkout, its sha.
pub type Opens = Rc<dyn Fn(PathBuf, String, &mut Window, &mut App)>;
/// Who shows a pull request of the checkout's repository: its number.
pub type OpensPull = Rc<dyn Fn(i64, &mut Window, &mut App)>;

pub(crate) struct OvergitPanel {
    pub(crate) reader: Option<Reader>,
    platform: Platform,
    pub workspace: WeakEntity<Workspace>,
    pub theme: ChromeTheme,
    pub focus: FocusHandle,
    pub scroll: UniformListScrollHandle,
    /// The checkout of the tab in front.
    pub front: Option<PathBuf>,
    is_shown: bool,
    /// `None` until read; `Some(None)`: not a repository.
    pub overview: Option<Option<Overview>>,
    pub sections: Sections,
    /// The notes of the worktrees' branches, by the worktrees' folders.
    pub notes: HashMap<String, BranchNote>,
    /// The window, which is told of the notes; as long as this is on screen.
    following: Option<Subscription>,
    pub open: BTreeSet<Section>,
    /// The branch folders open.
    pub folders: HashSet<String>,
    pub query: Entity<Field>,
    /// The list, made again whenever what it shows changes.
    pub rows: Vec<Row>,
    /// The row the keyboard is at.
    pub marked: Option<usize>,
    /// Commits listed: a page, and as many more as were asked for.
    limit: usize,
    /// The commit opened below the list, and what was read of it.
    pub selected: Option<String>,
    pub detail: Option<CommitDetail>,
    detail_reading: Option<Task<()>>,
    /// What a command is doing while it runs: "Pushing…".
    pub running: Option<&'static str>,
    /// What git said when it refused, until something else is done.
    pub failed: Option<String>,
    reading: Option<Task<()>>,
    is_due: bool,
    pub(crate) generation: u64,
    hearing: Option<Task<()>>,
    pub(crate) doing: Option<Task<()>>,
    opens: Option<Opens>,
    opens_pull: Option<OpensPull>,
    /// Whether the next read asks gh even where the app's list is under a minute old: a
    /// pressed Refresh, or something written to GitHub.
    pub(crate) pulls_due: bool,
    /// The app's pull request lists, one a repository (`overterm_github::lists`).
    pub(crate) lists: PullLists,
    /// Who marks the tabs whose CI went red: told of every list read here.
    pub(crate) ci: Option<WeakEntity<crate::ci::CiPoll>>,
    /// A commit's message being written again, below the list.
    pub(crate) rewording: Option<crate::editing::Rewording>,
    /// Fix Up's older commits are listed.
    pub fixup_open: bool,
    /// What a stack's verb said when it was done, or why it wasn't.
    pub said: Option<String>,
    _query: Subscription,
    /// Which sections were read, in order: the tests' check that a closed one never is.
    #[cfg(test)]
    pub read_log: Vec<Section>,
}

impl OvergitPanel {
    pub fn new(
        reader: Option<Reader>,
        platform: Platform,
        workspace: WeakEntity<Workspace>,
        open: BTreeSet<Section>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let query = cx.new(|cx| Field::new("Filter branches", cx));
        let listening = here::subscribe(
            &query,
            window,
            cx,
            |this: &mut Self, _, event, window, cx| match event {
                FieldEvent::Changed => this.lay(cx),
                FieldEvent::Escaped | FieldEvent::Entered(_) => {
                    window.focus(&this.focus, cx);
                    cx.notify();
                }
                _ => {}
            },
        );
        let mut it = Self {
            reader,
            platform,
            workspace,
            theme: ChromeTheme::default(),
            focus: cx.focus_handle(),
            scroll: UniformListScrollHandle::new(),
            front: None,
            is_shown: false,
            overview: None,
            sections: Sections::default(),
            notes: HashMap::new(),
            following: None,
            open,
            folders: HashSet::new(),
            query,
            rows: Vec::new(),
            marked: None,
            limit: read::PAGE,
            selected: None,
            detail: None,
            detail_reading: None,
            running: None,
            failed: None,
            reading: None,
            is_due: false,
            generation: 0,
            hearing: None,
            doing: None,
            opens: None,
            opens_pull: None,
            pulls_due: false,
            lists: PullLists::default(),
            ci: None,
            rewording: None,
            fixup_open: false,
            said: None,
            _query: listening,
            #[cfg(test)]
            read_log: Vec::new(),
        };
        it.lay(cx);
        it
    }

    pub fn set_opens(&mut self, opens: Opens) {
        self.opens = Some(opens);
    }

    #[cfg(all(test, unix))]
    pub fn set_reader(&mut self, reader: Reader) {
        self.reader = Some(reader);
    }

    pub fn set_opens_pull(&mut self, opens: OpensPull) {
        self.opens_pull = Some(opens);
    }

    /// The pull request pane, on one of the list's.
    pub fn open_pull(&self, number: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(opens) = self.opens_pull.clone() else { return };
        window.defer(cx, move |window, cx| opens(number, window, cx));
    }

    /// Everything read again, gh too.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.pulls_due = true;
        self.reads(cx);
    }

    pub fn apply(&mut self, theme: &ChromeTheme, cx: &mut Context<Self>) {
        self.theme = *theme;
        let colors = FieldColors {
            text: theme.text,
            dim: theme.text3,
            selection: theme.accent.opacity(0.3),
        };
        self.query.update(cx, |it, cx| {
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
            // Nothing is read for a panel nobody sees: what stands stays.
            (self.hearing, self.reading, self.is_due, self.detail_reading) =
                (None, None, false, None);
            self.following = None;
            return;
        }
        let window = self.workspace.upgrade();
        self.following = window.map(|it| cx.observe(&it, |this, _, cx| this.find_notes(cx)));
        self.reads(cx);
    }

    pub fn look_at(&mut self, directory: Option<PathBuf>, cx: &mut Context<Self>) {
        let home = self.platform.folders().path(Folder::Home).to_owned();
        let front = directory.map(|it| checkout_of(&it, Some(&home)));
        // The same folder spelled another way (Windows' `\\?\` and case, a link) is no other
        // checkout: what was read and opened stays, and what was asked there goes on.
        if self.front == front || same_place(self.front.as_deref(), front.as_deref()) {
            return;
        }
        self.front = front;
        self.generation += 1;
        (self.overview, self.sections, self.reading, self.is_due, self.hearing) =
            (None, Sections::default(), None, false, None);
        (self.selected, self.detail, self.detail_reading) = (None, None, None);
        (self.marked, self.failed, self.limit, self.folders) =
            (None, None, read::PAGE, HashSet::new());
        self.pulls_due = false;
        self.lay(cx);
        if self.is_shown {
            self.reads(cx);
        }
        cx.notify();
    }

    /// The list again, from what was read.
    pub fn lay(&mut self, cx: &mut Context<Self>) {
        let query = self.query.read(cx).text().to_owned();
        self.rows = self.sections.rows(&self.open, &query, &self.folders);
        if self.marked.is_some_and(|it| it >= self.rows.len()) {
            self.marked = self.rows.len().checked_sub(1);
        }
        cx.notify();
    }

    pub fn is_open(&self, section: Section) -> bool {
        self.open.contains(&section)
    }

    /// Opens or closes a section; one opened is read then, and only then.
    pub fn toggle(&mut self, section: Section, cx: &mut Context<Self>) {
        if !self.open.remove(&section) {
            self.open.insert(section);
            self.reads(cx);
        }
        let open: Vec<&str> = self.open.iter().map(|it| it.id()).collect();
        overterm_window::keep_look("overgit", "sections", &open, cx);
        self.lay(cx);
    }

    pub fn toggle_folder(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.folders.remove(id) {
            self.folders.insert(id.to_owned());
        }
        self.lay(cx);
    }

    /// Follows git's own folders: whatever moves a ref, a stash or HEAD reads again.
    fn follow(&self, dirs: Vec<PathBuf>, cx: &mut Context<Self>) -> Option<Task<()>> {
        let watchers = self.platform.watchers().clone();
        let (tell, mut heard) = mpsc::unbounded::<()>();
        Some(cx.spawn(async move |this, cx| {
            let _following: Vec<Following> = dirs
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
            while heard.next().await.is_some() {
                let began = Instant::now();
                loop {
                    let left = AT_MOST.saturating_sub(began.elapsed());
                    futures::select! {
                        it = heard.next() => if it.is_none() { return },
                        _ = executor.timer(QUIET.min(left)).fuse() => break,
                    }
                    if began.elapsed() >= AT_MOST {
                        break;
                    }
                }
                if this.update(cx, |this, cx| this.reads(cx)).is_err() {
                    return;
                }
            }
        }))
    }

    /// Reads the overview and every open section again, once for all that
    /// asked meanwhile.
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
        let (generation, open, limit) = (self.generation, self.open.clone(), self.limit);
        // gh once a minute at most for the whole app, unless asked.
        let force = open.contains(&Section::PullRequests) && std::mem::take(&mut self.pulls_due);
        #[cfg(test)]
        self.read_log.extend(open.iter().copied());
        let asked = open.clone();
        let listed = self.sections.pulls.clone();
        let lists = self.lists.clone();
        let read = cx.background_spawn(async move {
            let overview = reader.overview(&root).await;
            let mut sections = Sections::default();
            let mut pulls = None;
            if let Some(overview) = &overview {
                for section in &asked {
                    if *section == Section::PullRequests {
                        let Some(repository) = overview.repository() else { continue };
                        let read = reader.pull_list(&lists, &root, &repository, force).await;
                        sections.pulls = Some(match &read.why {
                            Some(why) if read.list.is_empty() => Err(why.clone()),
                            _ => Ok(read.open()),
                        });
                        pulls = Some(read);
                        continue;
                    }
                    read_section(&reader, &root, *section, limit, &mut sections).await;
                }
            }
            // The stacks, with the branches: from the pull requests last listed.
            if let Some(Ok(branches)) = sections.branches.clone() {
                let pulls = sections.pulls.clone().or(listed).and_then(Result::ok);
                sections.stacks = reader.stacks(&root, branches, pulls.unwrap_or_default()).await;
            }
            (overview, sections, pulls)
        });
        self.reading = Some(cx.spawn(async move |this, cx| {
            let (overview, sections, pulls) = read.await;
            let _ = this.update(cx, |this, cx| {
                this.reading = None;
                if this.generation != generation {
                    return;
                }
                if this.hearing.is_none()
                    && let Some(dirs) = overview.as_ref().map(|it| it.git_dirs.clone())
                {
                    this.hearing = this.follow(dirs, cx);
                }
                this.takes(overview, sections, &open);
                let ci = this.ci.as_ref().and_then(WeakEntity::upgrade);
                if let (Some(ci), Some(read)) = (ci, pulls.filter(|it| it.is_fresh)) {
                    let root = this.front.clone();
                    ci.update(cx, |it, cx| it.heard(root.as_deref(), &read, cx));
                }
                this.find_notes(cx);
                this.lay(cx);
                if std::mem::take(&mut this.is_due) {
                    this.reads(cx);
                }
            });
        }));
    }

    fn takes(&mut self, overview: Option<Overview>, read: Sections, open: &BTreeSet<Section>) {
        self.overview = Some(overview);
        // Only what was read replaces what stands: a closed section keeps its rows.
        let s = &mut self.sections;
        for section in open {
            match section {
                Section::Commits => s.commits = read.commits.clone(),
                Section::Branches => {
                    s.branches = read.branches.clone();
                    s.stacks = read.stacks.clone();
                }
                Section::PullRequests => s.pulls = read.pulls.clone(),
                Section::Worktrees => s.worktrees = read.worktrees.clone(),
                Section::Stashes => s.stashes = read.stashes.clone(),
                Section::Tags => s.tags = read.tags.clone(),
                Section::Remotes => s.remotes = read.remotes.clone(),
                Section::Reflog => s.reflog = read.reflog.clone(),
            }
        }
    }

    /// Another page of older commits.
    pub fn older(&mut self, cx: &mut Context<Self>) {
        self.limit += read::PAGE;
        self.reads(cx);
    }

    pub fn history(&self) -> Option<&History> {
        self.sections.commits.as_ref()?.as_ref().ok()
    }

    pub fn branches(&self) -> &[Branch] {
        match &self.sections.branches {
            Some(Ok(it)) => it,
            _ => &[],
        }
    }

    pub fn current_branch(&self) -> Option<&str> {
        self.overview.as_ref()?.as_ref()?.branch.as_deref()
    }

    /// Opens a commit below the list.
    pub fn select(&mut self, sha: &str, cx: &mut Context<Self>) {
        if self.selected.as_deref() == Some(sha) {
            return;
        }
        let (Some(root), Some(reader)) = (self.front.clone(), self.reader.clone()) else { return };
        self.selected = Some(sha.to_owned());
        self.detail = None;
        let sha = sha.to_owned();
        let read = cx.background_spawn({
            let sha = sha.clone();
            async move { reader.detail(&root, &sha).await }
        });
        self.detail_reading = Some(cx.spawn(async move |this, cx| {
            let detail = read.await;
            let _ = this.update(cx, |this, cx| {
                this.detail_reading = None;
                if this.selected.as_deref() == Some(sha.as_str()) {
                    this.detail = detail;
                    cx.notify();
                }
            });
        }));
        cx.notify();
    }

    pub fn deselect(&mut self, cx: &mut Context<Self>) {
        (self.selected, self.detail, self.detail_reading) = (None, None, None);
        cx.notify();
    }

    /// The review page, of one commit.
    pub fn review(&self, sha: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(root), Some(opens)) = (self.front.clone(), self.opens.clone()) else { return };
        let sha = sha.to_owned();
        window.defer(cx, move |window, cx| opens(root, sha, window, cx));
    }

    pub fn copy(&self, text: String, cx: &mut Context<Self>) {
        let _ = self.workspace.update(cx, |it, cx| it.copy(text, cx));
    }

    /// Which of the worktrees' branches have a note. They are the first one's repository's.
    fn find_notes(&mut self, cx: &mut Context<Self>) {
        let Some(window) = self.workspace.upgrade() else { return };
        let all = self.sections.worktrees.iter().flatten().flatten();
        let main = all.clone().find(|it| it.main).and_then(|it| Path::new(&it.path).file_name());
        let notes = main.map(|main| {
            let main = main.to_string_lossy();
            let repository = main.strip_suffix(".git").unwrap_or(&main);
            let window = window.read(cx);
            let note = |branch: &str| window.branch_note(repository, branch, cx);
            all.filter_map(|it| Some((it.path.clone(), note(it.branch.as_ref()?)?))).collect()
        });
        let notes = notes.unwrap_or_default();
        if self.notes != notes {
            self.notes = notes;
            cx.notify();
        }
    }

    pub fn open_file(&self, file: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let (workspace, file) = (self.workspace.clone(), file.to_owned());
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| {
                it.open_file(&file, window, cx);
            });
        });
    }

    /// A terminal in another worktree.
    pub fn open_worktree(&self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let (workspace, path) = (self.workspace.clone(), path.to_owned());
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| {
                it.open_terminal(Some(path), Opening::Folder, None, window, cx);
            });
        });
    }

    // What the person has git do.

    pub fn is_doing(&self) -> bool {
        self.doing.is_some()
    }

    /// git stopped half way through a merge, rebase, cherry-pick or revert.
    pub fn in_progress(&self) -> bool {
        matches!(&self.overview, Some(Some(it)) if it.in_progress.is_some())
    }

    /// Runs `work`; then everything open is read again.
    pub fn work(&mut self, work: Work, cx: &mut Context<Self>) {
        let (Some(root), Some(reader)) = (self.front.clone(), self.reader.clone()) else { return };
        if self.doing.is_some() {
            return;
        }
        (self.running, self.failed) = (Some(work.doing), None);
        let generation = self.generation;
        let done = cx.background_spawn(async move { reader.work(&root, &work).await });
        self.doing = Some(cx.spawn(async move |this, cx| {
            let done = done.await;
            let _ = this.update(cx, |this, cx| {
                (this.doing, this.running) = (None, None);
                if this.generation == generation
                    && let Err(said) = done
                {
                    this.failed = Some(said);
                }
                this.reads(cx);
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn confirm(&self, asks: Confirmation, work: Work, window: &mut Window, cx: &mut Context<Self>) {
        let (this, asked_in, workspace) =
            (cx.weak_entity(), self.front.clone(), self.workspace.clone());
        let answered = move |yes: bool, _: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| {
                // Asked in one checkout, never done in another the panel moved to.
                if yes && this.front == asked_in {
                    this.work(work, cx);
                }
            });
        };
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| it.confirm(asks, answered, window, cx));
        });
    }

    pub(crate) fn scope(&self) -> Option<gpui::SharedString> {
        self.front.as_ref().map(|it| it.display().to_string().into())
    }

    pub fn fetch(&mut self, cx: &mut Context<Self>) {
        self.work(Work::fetch(), cx);
    }

    pub fn pull(&mut self, cx: &mut Context<Self>) {
        self.work(Work::pull(), cx);
    }

    /// To its upstream; the first time to the remote git's settings name, or
    /// the one the person picks where there are several.
    pub fn push(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Some(overview)) = self.overview.clone() else { return };
        let (Some(branch), Some(root), Some(reader)) =
            (overview.branch.clone(), self.front.clone(), self.reader.clone())
        else {
            self.failed = Some("HEAD is detached: there is no branch to push.".into());
            cx.notify();
            return;
        };
        if overview.tracking.upstream.is_some() {
            return self.work(Work::push(&overview.tracking, None, &branch), cx);
        }
        let generation = self.generation;
        let choice = cx.background_spawn({
            let branch = branch.clone();
            async move { reader.push_remote(&root, &branch).await }
        });
        let workspace = self.workspace.clone();
        cx.spawn_in(window, async move |this, cx| {
            let choice = choice.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if this.generation != generation {
                    return;
                }
                let tracking = overview.tracking.clone();
                match choice {
                    Choice::Remote(remote) => {
                        this.work(Work::push(&tracking, Some(&remote), &branch), cx);
                    }
                    Choice::None => {
                        this.failed = Some("There is no remote to push to.".into());
                        cx.notify();
                    }
                    Choice::Ask { mut remotes, suggested } => {
                        if let Some(at) =
                            suggested.and_then(|s| remotes.iter().position(|r| *r == s))
                        {
                            let first = remotes.remove(at);
                            remotes.insert(0, first);
                        }
                        let question = Question {
                            title: format!("Push {branch} to which remote?").into(),
                            words: "It becomes the branch's upstream.".into(),
                            answers: remotes.iter().map(|it| it.clone().into()).collect(),
                        };
                        let panel = cx.weak_entity();
                        window.defer(cx, move |window, cx| {
                            let _ = workspace.update(cx, |it, cx| {
                                let answered = move |_: &mut Workspace,
                                                     answer: Option<usize>,
                                                     _: &mut Window,
                                                     cx: &mut Context<Workspace>| {
                                    let Some(remote) = answer.and_then(|it| remotes.get(it)) else {
                                        return;
                                    };
                                    let work = Work::push(&tracking, Some(remote), &branch);
                                    let _ = panel.update(cx, |it, cx| {
                                        if it.generation == generation {
                                            it.work(work, cx);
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

    pub fn check_out(&mut self, branch: &Branch, cx: &mut Context<Self>) {
        if !branch.remote && self.current_branch() == Some(branch.name.as_str()) {
            return;
        }
        self.work(Work::check_out(branch), cx);
    }

    pub fn delete_branch(&mut self, branch: &Branch, window: &mut Window, cx: &mut Context<Self>) {
        if branch.remote || self.current_branch() == Some(branch.name.as_str()) {
            return;
        }
        let asks = Confirmation {
            title: format!("Delete the branch {}?", branch.name).into(),
            scope: self.scope(),
            lines: vec!["git refuses one that isn't merged, and says so.".into()],
            button: "Delete".into(),
            is_destructive: true,
            ..Confirmation::default()
        };
        self.confirm(asks, Work::delete_branch(&branch.name), window, cx);
    }

    pub fn stash_apply(&mut self, stash: &Stash, cx: &mut Context<Self>) {
        self.work(Work::stash_apply(stash), cx);
    }

    pub fn stash_pop(&mut self, stash: &Stash, cx: &mut Context<Self>) {
        self.work(Work::stash_pop(stash), cx);
    }

    pub fn stash_drop(&mut self, stash: &Stash, window: &mut Window, cx: &mut Context<Self>) {
        let asks = Confirmation {
            title: format!("Drop {}?", stash.reference).into(),
            scope: self.scope(),
            lines: vec![stash.subject.clone().into(), "Its changes are gone with it.".into()],
            button: "Drop".into(),
            is_destructive: true,
            ..Confirmation::default()
        };
        self.confirm(asks, Work::stash_drop(stash), window, cx);
    }

    /// The operation that stopped, continued with the message git prepared.
    pub fn continue_operation(&mut self, cx: &mut Context<Self>) {
        let operation = self.overview.clone().flatten().and_then(|it| it.in_progress);
        if let Some(operation) = operation {
            self.work(Work::continue_(operation), cx);
        }
    }

    pub fn abort_operation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let operation = self.overview.clone().flatten().and_then(|it| it.in_progress);
        let Some(operation) = operation else { return };
        let asks = Confirmation {
            title: format!("Abort the {}?", operation.command()).into(),
            scope: self.scope(),
            lines: vec![
                "The checkout goes back to where it was before it began.".into(),
                "What was resolved so far is lost.".into(),
            ],
            button: "Abort".into(),
            is_destructive: true,
            ..Confirmation::default()
        };
        self.confirm(asks, Work::abort(operation), window, cx);
    }

    pub fn focus_query(&self, window: &mut Window, cx: &mut Context<Self>) {
        let focus = self.query.focus_handle(cx);
        window.focus(&focus, cx);
    }
}

async fn read_section(
    reader: &Reader,
    root: &Path,
    section: Section,
    limit: usize,
    into: &mut Sections,
) {
    match section {
        Section::Commits => {
            let read = reader.commits(root, limit).await;
            into.commits = Some(read.map(|(commits, more)| History::new(commits, more)));
        }
        Section::Branches => into.branches = Some(reader.branches(root).await),
        // The app's list, read beside the others.
        Section::PullRequests => {}
        Section::Worktrees => into.worktrees = Some(reader.worktrees(root).await),
        Section::Stashes => into.stashes = Some(reader.stashes(root).await),
        Section::Tags => into.tags = Some(reader.tags(root).await),
        Section::Remotes => into.remotes = Some(reader.remotes(root).await),
        Section::Reflog => into.reflog = Some(reader.reflog(root).await),
    }
}

/// Whether a change in git's folders says anything to the panel: the index
/// (any status rewrites it), locks and objects don't — a ref, HEAD or a log does.
pub fn counts(change: &Change) -> bool {
    let path = match change {
        Change::Item(item) => &item.path,
        Change::In(folder) | Change::Rescan(folder) => folder,
        Change::Unwatched { .. } | Change::RootGone(_) => return true,
    };
    let path = path.to_string_lossy();
    !(path.ends_with("/index")
        || path.ends_with(".lock")
        || path.contains("/objects/")
        || path.ends_with("/objects")
        || path.ends_with("FETCH_HEAD"))
}

/// Whether two folders are one, however they are spelled.
fn same_place(one: Option<&Path>, other: Option<&Path>) -> bool {
    let (Some(one), Some(other)) = (one, other) else { return false };
    let real = |it: &Path| std::fs::canonicalize(it).unwrap_or_else(|_| it.to_owned());
    let (one, other) = (real(one), real(other));
    if cfg!(windows) {
        one.to_string_lossy().to_lowercase() == other.to_string_lossy().to_lowercase()
    } else {
        one == other
    }
}
