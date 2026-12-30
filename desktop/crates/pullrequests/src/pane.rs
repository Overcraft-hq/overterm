//! The pane while it is on screen: which pull request it shows — the tab's
//! branch's, or one picked — what was read of it, and what the person posts.
//! Nothing is read while it isn't shown; shown, it asks again once a minute,
//! since checks and comments move meanwhile.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    App, AppContext as _, Context, Entity, FocusHandle, Focusable as _, ScrollHandle, Subscription,
    Task, WeakEntity, Window,
};
use overterm_field::{Field, FieldColors, FieldEvent, here};
use overterm_github::inbox::{Answer, Scope};
use overterm_github::pull_request::{Check, Detail, ReviewThread, State};
use overterm_github::write::{MergeMethod, Write};
use overterm_platform::{Folder, Platform, checkout_of};
use overterm_window::{BranchNote, ChromeTheme, Confirmation, Question, Workspace};

use crate::PULL_REQUEST;
use crate::load::{Facts, Loader, Selector, Target};

/// Shown, the branch's pull request is asked again this often…
const AGAIN: Duration = Duration::from_secs(60);
/// …and every repository's, this often.
const INBOX_AGAIN: Duration = Duration::from_secs(120);

/// Who opens a pull request's review page: its checkout, its number.
pub type OpensReview = Rc<dyn Fn(PathBuf, i64, &mut Window, &mut App)>;

/// What New Task is asked for, from a pull request: its branch, where that begins when the
/// repository has it only on origin, and what the agent is told.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskAsked {
    pub branch: String,
    pub base: Option<String>,
    pub text: String,
}

/// Who opens New Task, filled.
pub type OpensTask = Rc<dyn Fn(TaskAsked, &mut Window, &mut App)>;

/// The branch a fork's pull request is worked on here: none of the fork's names, which may be
/// any of this repository's too.
pub fn fork_branch(number: i64) -> String {
    format!("pr-{number}")
}

/// What the agent of a task begun from a pull request is told: which one, where it is, and of a
/// fork's, that its branch here is no branch of the fork's.
pub fn task_text(summary: &overterm_github::pull_request::Summary, is_fork: bool) -> String {
    let mut text = format!("Pull request #{}: {}", summary.number, summary.title);
    if let Some(url) = &summary.url {
        text.push('\n');
        text.push_str(url);
    }
    if is_fork {
        text.push_str(&format!(
            "\nIt comes from a fork ({}): this branch, {}, begins at its head and isn't the fork's — a push from here doesn't update the pull request.",
            summary.branch,
            fork_branch(summary.number)
        ));
    }
    text
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// The tab's branch's, or one picked.
    Branch,
    /// Every repository's that asks something of the person.
    Inbox,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Loading,
    Loaded,
    /// The branch has none.
    None,
    Failed(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Log {
    Loading,
    Loaded(String),
    Failed(String),
}

pub(crate) struct PullRequestPane {
    loader: Loader,
    platform: Platform,
    pub workspace: WeakEntity<Workspace>,
    pub theme: ChromeTheme,
    pub focus: FocusHandle,
    pub scroll: ScrollHandle,
    pub front: Option<PathBuf>,
    is_shown: bool,
    pub mode: Mode,
    /// The checkout's branch, as read last.
    pub branch: Option<String>,
    /// The note of the branch in front.
    pub note: Option<BranchNote>,
    /// The window, which is told of the note; as long as this is on screen.
    following: Option<Subscription>,
    /// One picked — in Overgit, the inbox — rather than the branch's own.
    pub picked: Option<(i64, Option<String>)>,
    pub phase: Phase,
    pub detail: Option<Detail>,
    pub threads: Vec<ReviewThread>,
    /// A check's log, by its name; forgotten with the pull request shown.
    pub logs: HashMap<String, Log>,
    pub comment: Entity<Field>,
    pub reply: Entity<Field>,
    /// The thread a reply is being written to: its root comment's id.
    pub replying: Option<i64>,
    pub posting: bool,
    /// The last post or write that failed, said plainly.
    pub post_error: Option<String>,
    pub inbox: Option<Result<Answer, String>>,
    /// Create Pull Request's form, while it is open: what it starts from.
    pub creating: Option<Facts>,
    pub title: Entity<Field>,
    pub body: Entity<Field>,
    pub base: Entity<Field>,
    pub draft: bool,
    generation: u64,
    loading: Option<Task<()>>,
    inbox_loading: Option<Task<()>>,
    again: Option<Task<()>>,
    doing: Option<Task<()>>,
    opens: Option<OpensReview>,
    opens_task: Option<OpensTask>,
    _fields: [Subscription; 2],
}

impl PullRequestPane {
    pub fn new(
        loader: Loader,
        platform: Platform,
        workspace: WeakEntity<Workspace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let comment = cx.new(|cx| Field::area("Leave a comment", 2, 8, cx).stops());
        let reply = cx.new(|cx| Field::area("Reply", 2, 6, cx).stops());
        let hear_comment =
            here::subscribe(&comment, window, cx, |this: &mut Self, _, event, window, cx| {
                match event {
                    FieldEvent::Entered(_) => this.post_comment(cx),
                    FieldEvent::Escaped => window.focus(&this.focus, cx),
                    _ => {}
                }
            });
        let hear_reply = here::subscribe(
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
        let title = cx.new(|cx| Field::new("Title", cx));
        let body = cx.new(|cx| Field::area("Description", 3, 10, cx).stops());
        let base = cx.new(|cx| Field::new("Base branch", cx));
        Self {
            loader,
            platform,
            workspace,
            theme: ChromeTheme::default(),
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            front: None,
            is_shown: false,
            mode: Mode::Branch,
            branch: None,
            note: None,
            following: None,
            picked: None,
            phase: Phase::Idle,
            detail: None,
            threads: Vec::new(),
            logs: HashMap::new(),
            comment,
            reply,
            replying: None,
            posting: false,
            post_error: None,
            inbox: None,
            creating: None,
            title,
            body,
            base,
            draft: true,
            generation: 0,
            loading: None,
            inbox_loading: None,
            again: None,
            doing: None,
            opens: None,
            opens_task: None,
            _fields: [hear_comment, hear_reply],
        }
    }

    pub fn set_opens(&mut self, opens: OpensReview) {
        self.opens = Some(opens);
    }

    pub fn set_opens_task(&mut self, opens: OpensTask) {
        self.opens_task = Some(opens);
    }

    /// Whether New Task can be asked for the one shown: the checkout's own repository's, open
    /// or a draft. A fork's too: its head is fetched from the repository's own pull request
    /// ref, and the task's branch is a new one of this repository's (`pr-<number>`) — a fork's
    /// branch is none of its.
    pub fn offers_task(&self) -> bool {
        let is_live = self.detail.as_ref().is_some_and(|it| it.summary.state.is_live());
        self.opens_task.is_some() && is_live && self.shown_own().is_some()
    }

    /// New Task, filled with the pull request's branch: fetched from origin first where the
    /// repository doesn't have it, and begun from there. A fork's begins at its head, fetched
    /// by `pull/<number>/head`, on a branch of its own.
    pub fn new_task(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(root), Some(opens), Some(detail)) =
            (self.front.clone(), self.opens_task.clone(), self.detail.clone())
        else {
            return;
        };
        if !self.offers_task() || detail.summary.branch.starts_with('-') {
            return;
        }
        let loader = self.loader.clone();
        let (summary, is_fork) = (detail.summary.clone(), detail.cross_repository);
        self.post_error = None;
        cx.spawn_in(window, async move |this, cx| {
            let begins = match is_fork {
                true => loader
                    .fork_base(&root, summary.number)
                    .await
                    .map(|it| (fork_branch(summary.number), Some(it))),
                false => loader
                    .task_base(&root, &summary.branch)
                    .await
                    .map(|it| (summary.branch.clone(), it)),
            };
            let _ = overterm_field::here::update(&this, cx, |this, window, cx| match begins {
                Err(said) => {
                    this.post_error = Some(said);
                    cx.notify();
                }
                Ok((branch, base)) => {
                    let text = task_text(&summary, is_fork);
                    let asked = TaskAsked { branch, base, text };
                    window.defer(cx, move |window, cx| opens(asked, window, cx));
                }
            });
        })
        .detach();
    }

    pub fn apply(&mut self, theme: &ChromeTheme, cx: &mut Context<Self>) {
        self.theme = *theme;
        let colors = FieldColors {
            text: theme.text,
            dim: theme.text3,
            selection: theme.accent.opacity(0.3),
        };
        for field in [&self.comment, &self.reply, &self.title, &self.body, &self.base] {
            field.update(cx, |it, cx| {
                it.colors = colors;
                cx.notify();
            });
        }
        cx.notify();
    }

    pub fn set_shown(&mut self, shown: bool, cx: &mut Context<Self>) {
        if self.is_shown == shown {
            return;
        }
        self.is_shown = shown;
        if !shown {
            (self.loading, self.inbox_loading, self.again) = (None, None, None);
            self.following = None;
            return;
        }
        let window = self.workspace.upgrade();
        self.following = window.map(|it| cx.observe(&it, |this, _, cx| this.find_note(cx)));
        self.refresh(cx);
        self.again = Some(self.keep_asking(cx));
    }

    fn find_note(&mut self, cx: &mut Context<Self>) {
        let Some(window) = self.workspace.upgrade() else { return };
        let window = window.read(cx);
        let front = window.front_branch();
        let note = front.and_then(|(it, branch)| window.branch_note(it, branch, cx));
        if self.note != note {
            self.note = note;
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

    fn keep_asking(&self, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            let mut waited = Duration::ZERO;
            loop {
                cx.background_executor().timer(AGAIN).await;
                waited += AGAIN;
                let inbox = waited.as_secs().is_multiple_of(INBOX_AGAIN.as_secs());
                let asked = this.update(cx, |this, cx| match this.mode {
                    Mode::Branch => this.load(cx),
                    Mode::Inbox if inbox => this.load_inbox(cx),
                    Mode::Inbox => {}
                });
                if asked.is_err() {
                    return;
                }
            }
        })
    }

    pub fn look_at(&mut self, directory: Option<PathBuf>, cx: &mut Context<Self>) {
        let home = self.platform.folders().path(Folder::Home).to_owned();
        let front = directory.map(|it| checkout_of(&it, Some(&home)));
        if self.front == front {
            return;
        }
        // Another checkout: a pull request picked in the last one is let go. One picked
        // before the pane was first told where it is (Overgit's row opening it) is of the
        // checkout it is told now.
        if self.front.is_some() {
            self.picked = None;
        }
        self.front = front;
        self.branch = None;
        self.reset(cx);
    }

    fn reset(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        (self.phase, self.detail, self.threads, self.logs) =
            (Phase::Idle, None, Vec::new(), HashMap::new());
        (self.replying, self.post_error, self.loading, self.creating) = (None, None, None, None);
        if self.is_shown && self.mode == Mode::Branch {
            self.load(cx);
        }
        cx.notify();
    }

    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        match self.mode {
            Mode::Branch => self.load(cx),
            Mode::Inbox => self.load_inbox(cx),
        }
    }

    pub fn set_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        if self.mode == mode {
            return;
        }
        self.mode = mode;
        if self.is_shown {
            self.refresh(cx);
        }
        cx.notify();
    }

    /// A pull request by its number — of the checkout's repository, or
    /// `repository`'s — until the tab moves or it is let go.
    pub fn pick(&mut self, number: i64, repository: Option<String>, cx: &mut Context<Self>) {
        let picked = Some((number, repository));
        self.mode = Mode::Branch;
        if self.picked == picked {
            return cx.notify();
        }
        self.picked = picked;
        self.reset(cx);
    }

    /// Back to the branch's own.
    pub fn unpick(&mut self, cx: &mut Context<Self>) {
        if self.picked.take().is_some() {
            self.reset(cx);
        }
    }

    /// The branch's (or the picked one's) pull request, its checks, its
    /// conversation and threads, read again.
    pub fn load(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.front.clone() else {
            self.phase = Phase::None;
            return cx.notify();
        };
        if !self.is_shown || self.loading.is_some() {
            return;
        }
        if self.detail.is_none() {
            self.phase = Phase::Loading;
        }
        let (loader, picked, generation) =
            (self.loader.clone(), self.picked.clone(), self.generation);
        let read = cx.background_spawn(async move {
            let branch = loader.branch(&root).await;
            let selector = match (&picked, &branch) {
                (Some((number, repository)), _) => {
                    Selector::Number { number: *number, repository: repository.clone() }
                }
                (None, Some(branch)) => Selector::Branch(branch.clone()),
                (None, None) => return (branch, Ok(None)),
            };
            let read = loader.detail(&Target { root, selector }).await;
            (branch, read)
        });
        self.loading = Some(cx.spawn(async move |this, cx| {
            let (branch, read) = read.await;
            let _ = this.update(cx, |this, cx| {
                this.loading = None;
                if this.generation != generation {
                    return;
                }
                // The checkout moved to another branch: what was shown isn't its.
                if this.picked.is_none() && this.branch.is_some() && this.branch != branch {
                    (this.detail, this.threads, this.logs) = (None, Vec::new(), HashMap::new());
                }
                this.branch = branch;
                match read {
                    Ok(Some((detail, threads))) => {
                        (this.detail, this.threads) = (Some(detail), threads);
                        this.creating = None;
                        this.phase = Phase::Loaded;
                    }
                    Ok(None) => {
                        (this.detail, this.threads) = (None, Vec::new());
                        this.phase = Phase::None;
                    }
                    Err(said) => this.phase = Phase::Failed(said),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub fn load_inbox(&mut self, cx: &mut Context<Self>) {
        if !self.is_shown || self.inbox_loading.is_some() {
            return;
        }
        // Any folder will do for a search across GitHub: the home where no tab is.
        let root = self
            .front
            .clone()
            .unwrap_or_else(|| self.platform.folders().path(Folder::Home).to_owned());
        let loader = self.loader.clone();
        let read = cx.background_spawn(async move { loader.inbox(&root, &Scope::All).await });
        self.inbox_loading = Some(cx.spawn(async move |this, cx| {
            let read = read.await;
            let _ = this.update(cx, |this, cx| {
                this.inbox_loading = None;
                this.inbox = Some(read);
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn target(&self) -> Option<Target> {
        let root = self.front.clone()?;
        let selector = match (&self.picked, &self.detail) {
            (Some((number, repository)), _) => {
                Selector::Number { number: *number, repository: repository.clone() }
            }
            (None, Some(detail)) => {
                Selector::Number { number: detail.summary.number, repository: None }
            }
            (None, None) => return None,
        };
        Some(Target { root, selector })
    }

    /// `acme/shop`, from its address.
    pub fn repository(&self) -> String {
        if let Some((_, Some(repository))) = &self.picked {
            return repository.clone();
        }
        if let Some(repository) = self.creating.as_ref().and_then(|it| it.repository.clone()) {
            return repository;
        }
        let url = self.detail.as_ref().and_then(|it| it.summary.url.clone()).unwrap_or_default();
        let path = url.split("://").nth(1).unwrap_or("");
        let parts: Vec<&str> = path.split('/').skip(1).take(2).collect();
        if parts.len() == 2 { parts.join("/") } else { "this repository".to_owned() }
    }

    // A check's log.

    /// A check's log opened, where it isn't already.
    pub fn open_log(&mut self, check: &Check, cx: &mut Context<Self>) {
        if !self.logs.contains_key(&check.name) {
            self.toggle_log(check, cx);
        }
    }

    pub fn toggle_log(&mut self, check: &Check, cx: &mut Context<Self>) {
        if self.logs.remove(&check.name).is_some_and(|it| it != Log::Loading) {
            return cx.notify();
        }
        let Some(root) = self.front.clone() else { return };
        let (loader, check, generation) = (self.loader.clone(), check.clone(), self.generation);
        self.logs.insert(check.name.clone(), Log::Loading);
        let read = cx.background_spawn({
            let check = check.clone();
            async move { loader.log(&root, &check).await }
        });
        cx.spawn(async move |this, cx| {
            let read = read.await;
            let _ = this.update(cx, |this, cx| {
                if this.generation == generation && this.logs.contains_key(&check.name) {
                    let log = match read {
                        Ok(text) => Log::Loaded(text),
                        Err(said) => Log::Failed(said),
                    };
                    this.logs.insert(check.name.clone(), log);
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    // What is posted.

    pub fn post_comment(&mut self, cx: &mut Context<Self>) {
        let text = self.comment.read(cx).text().trim().to_owned();
        let (Some(target), Some(number)) = (self.target(), self.number()) else { return };
        if text.is_empty() || self.posting {
            return;
        }
        let loader = self.loader.clone();
        self.post(cx, async move { loader.comment(&target, number, &text).await }, |this, cx| {
            this.comment.update(cx, |it, cx| it.set_text("", cx));
        });
    }

    pub fn start_reply(&mut self, thread: i64, window: &mut Window, cx: &mut Context<Self>) {
        self.replying = Some(thread);
        self.reply.update(cx, |it, cx| it.set_text("", cx));
        let focus = self.reply.focus_handle(cx);
        window.focus(&focus, cx);
        cx.notify();
    }

    pub fn post_reply(&mut self, cx: &mut Context<Self>) {
        let text = self.reply.read(cx).text().trim().to_owned();
        let (Some(target), Some(number), Some(thread)) =
            (self.target(), self.number(), self.replying)
        else {
            return;
        };
        if text.is_empty() || self.posting {
            return;
        }
        let loader = self.loader.clone();
        self.post(
            cx,
            async move { loader.reply(&target, number, thread, &text).await },
            |this, cx| {
                this.replying = None;
                this.reply.update(cx, |it, cx| it.set_text("", cx));
            },
        );
    }

    fn post(
        &mut self,
        cx: &mut Context<Self>,
        sent: impl Future<Output = Result<(), String>> + Send + 'static,
        then: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
    ) {
        (self.posting, self.post_error) = (true, None);
        let generation = self.generation;
        let sent = cx.background_spawn(sent);
        self.doing = Some(cx.spawn(async move |this, cx| {
            let sent = sent.await;
            let _ = this.update(cx, |this, cx| {
                (this.posting, this.doing) = (false, None);
                if this.generation != generation {
                    return;
                }
                match sent {
                    Ok(()) => {
                        then(this, cx);
                        this.load(cx);
                    }
                    Err(said) => this.post_error = Some(said),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub fn number(&self) -> Option<i64> {
        self.detail.as_ref().map(|it| it.summary.number)
    }

    /// What is shown of the checkout's own repository. A pane out of sight may have an old one.
    pub fn shown_own(&self) -> Option<(PathBuf, u64)> {
        let is_own = self.picked.as_ref().is_none_or(|it| it.1.is_none());
        let is_seen = self.is_shown && self.mode == Mode::Branch && is_own;
        let number = self.number().filter(|_| is_seen)?;
        Some((self.front.clone()?, u64::try_from(number).ok()?))
    }

    /// A write, asked first over the window; sent as the person.
    pub fn ask_write(&mut self, write: Write, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(problem) = write.problem() {
            self.post_error = Some(problem.into());
            return cx.notify();
        }
        let target = match &write {
            Write::Create { head, .. } => {
                let Some(root) = self.front.clone() else { return };
                Target { root, selector: Selector::Branch(head.clone()) }
            }
            _ => match self.target() {
                Some(it) => it,
                None => return,
            },
        };
        let question = write.question(&self.repository());
        let asks = Confirmation {
            title: question.title.into(),
            scope: Some(question.scope.into()),
            is_grave: write.destroys(),
            lines: vec![question.detail.into()],
            button: question.button.into(),
            is_destructive: write.destroys(),
            ..Confirmation::default()
        };
        let (this, generation, workspace) =
            (cx.weak_entity(), self.generation, self.workspace.clone());
        let answered = move |yes: bool, _: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| {
                // Asked of one pull request, never sent to another the pane moved to.
                if yes && this.generation == generation {
                    let loader = this.loader.clone();
                    this.post(cx, async move { loader.write(&target, &write).await }, |_, _| {});
                }
            });
        };
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| it.confirm(asks, answered, window, cx));
        });
    }

    /// Merge: which way is asked in the corner, then the merge itself over the window.
    pub fn ask_merge(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(detail) = self.detail.clone() else { return };
        if !detail.summary.state.is_live() || detail.summary.state == State::Draft {
            return;
        }
        let methods = [MergeMethod::Merge, MergeMethod::Squash, MergeMethod::Rebase];
        let question = Question {
            title: format!("Merge #{}", detail.summary.number).into(),
            words: "How it goes into its base.".into(),
            answers: methods.iter().map(|it| it.title().into()).collect(),
        };
        let (pane, workspace) = (cx.weak_entity(), self.workspace.clone());
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| {
                let answered = move |_: &mut Workspace,
                                     answer: Option<usize>,
                                     window: &mut Window,
                                     cx: &mut Context<Workspace>| {
                    let Some(method) = answer.and_then(|it| methods.get(it).copied()) else {
                        return;
                    };
                    let write = Write::Merge {
                        number: detail.summary.number,
                        method,
                        head: detail.summary.head_oid.clone(),
                    };
                    let _ = pane.update(cx, |it, cx| it.ask_write(write, window, cx));
                };
                it.ask_corner(question, answered, window, cx);
            });
        });
    }

    /// Create Pull Request: the form, filled from the branch's commits.
    pub fn start_create(&mut self, cx: &mut Context<Self>) {
        let (Some(root), Some(branch)) = (self.front.clone(), self.branch.clone()) else { return };
        let (loader, generation) = (self.loader.clone(), self.generation);
        let facts = cx.background_spawn(async move { loader.facts(&root).await });
        cx.spawn(async move |this, cx| {
            let facts = facts.await;
            let _ = this.update(cx, |this, cx| {
                if this.generation != generation || this.detail.is_some() {
                    return;
                }
                let (title, body) = overterm_github::write::fill(&facts.commits, &branch);
                this.title.update(cx, |it, cx| it.set_text(&title, cx));
                this.body.update(cx, |it, cx| it.set_text(&body, cx));
                this.base.update(cx, |it, cx| it.set_text(&facts.base, cx));
                this.creating = Some(facts);
                cx.notify();
            });
        })
        .detach();
    }

    /// The form sent, asked first; a branch not pushed yet is refused before.
    pub fn create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(facts), Some(branch)) = (self.creating.clone(), self.branch.clone()) else {
            return;
        };
        if !facts.pushed {
            self.post_error = Some("Push the branch first: GitHub doesn't have it yet.".into());
            return cx.notify();
        }
        let write = Write::Create {
            title: self.title.read(cx).text().trim().to_owned(),
            body: self.body.read(cx).text().trim().to_owned(),
            base: self.base.read(cx).text().trim().to_owned(),
            head: branch,
            draft: self.draft,
        };
        self.ask_write(write, window, cx);
    }

    pub fn review(&self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(root), Some(number), Some(opens)) =
            (self.front.clone(), self.number(), self.opens.clone())
        else {
            return;
        };
        window.defer(cx, move |window, cx| opens(root, number, window, cx));
    }

    pub fn copy(&self, text: String, cx: &mut Context<Self>) {
        let _ = self.workspace.update(cx, |it, cx| it.copy(text, cx));
    }

    pub fn close(&self, window: &mut Window, cx: &mut Context<Self>) {
        let workspace = self.workspace.clone();
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| it.close_aside(PULL_REQUEST.id, window, cx));
        });
    }
}
