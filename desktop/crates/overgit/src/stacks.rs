//! Branches ▸ Stacks (Swift's `OvergitStacks` and the window's Restack, Push
//! Stack and Retarget): each stack as a chain on its trunk, a row a branch
//! with its pull request and "needs restack"; and the verbs, each asked on
//! the window's sheet first and none run on its own. Restack refuses a stack
//! one of whose branches is checked out where there are uncommitted changes,
//! an operation half done, or an agent working; a branch already pushed is
//! said, and the bottom's name typed. It never stashes and never pushes: Push
//! Stack is its own question, `--force-with-lease` a branch.
//!
//! The stacks are `overterm-github`'s (`StackReader`, `restack`, `push_plan`,
//! `Retarget`), read with the branches, from the pull requests the panel last
//! listed — never a gh call of their own. Their git runs a sequence a thread
//! of its own, never an executor's.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use gpui::{App, Context, Window};
use overterm_git::program::Git;
use overterm_git::refs::{self, Branch};
use overterm_git::state::InProgress;
use overterm_git::worktree;
use overterm_github::program::Gh;
use overterm_github::pull_request::Summary;
use overterm_github::stack::{
    self, BranchStack, RestackCheckout, RestackOutcome, RestackQuestion, RestackRefusal,
    RestackStep, Retarget,
};
use overterm_github::stack_git::{self, StackReader};
use overterm_platform::process::Cancel;
use overterm_window::Confirmation;

use crate::panel::OvergitPanel;
use crate::read::Reader;

/// What a restack would do, read now: refused, or ready to ask.
pub(crate) enum Prepared {
    Refused { title: String, words: String },
    Ready(Box<Ready>),
}

pub(crate) struct Ready {
    pub steps: Vec<RestackStep>,
    pub places: BTreeMap<String, PathBuf>,
    pub question: RestackQuestion,
}

/// Runs `work` on a thread of its own, for the git it runs one after another.
async fn on_a_thread<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (tell, told) = futures::channel::oneshot::channel();
    std::thread::Builder::new()
        .name("overgit stacks".into())
        .spawn(move || {
            let _ = tell.send(work());
        })
        .ok()?;
    told.await.ok()
}

fn by_branch(pulls: &[Summary]) -> BTreeMap<String, Summary> {
    Summary::by_branch(pulls)
}

impl Reader {
    /// The stacks of `branches` (as Overgit read them), with the pull requests listed.
    pub async fn stacks(
        &self,
        root: &Path,
        branches: Vec<Branch>,
        pulls: Vec<Summary>,
    ) -> Vec<BranchStack> {
        let (git, root) = (self.git(), root.to_owned());
        let read = move || {
            let mut reader = StackReader::default();
            reader.read(&git, &root, &branches, &by_branch(&pulls), &Cancel::new()).stacks
        };
        on_a_thread(read).await.unwrap_or_default()
    }

    /// The stack as it is now — not as the panel last drew it — its steps,
    /// what refuses it, and its question. `busy`: each worktree's folder and
    /// what works there.
    pub(crate) async fn restack_plan(
        &self,
        root: &Path,
        shown: &BranchStack,
        pulls: Vec<Summary>,
        busy: Vec<(PathBuf, String)>,
    ) -> Prepared {
        let (git, root, shown) = (self.git(), root.to_owned(), shown.clone());
        let plan = move || restack_plan(&git, &root, &shown, &by_branch(&pulls), &busy);
        on_a_thread(plan).await.unwrap_or(Prepared::Refused {
            title: "Couldn’t restack".into(),
            words: "Its plan couldn’t be read.".into(),
        })
    }

    pub(crate) async fn restack(
        &self,
        root: &Path,
        steps: Vec<RestackStep>,
        places: BTreeMap<String, PathBuf>,
    ) -> RestackOutcome {
        let (git, root) = (self.git(), root.to_owned());
        let run = move || {
            let scratch = std::env::temp_dir();
            stack_git::restack(&git, &root, &steps, &places, &scratch, &Cancel::new())
        };
        on_a_thread(run).await.unwrap_or(RestackOutcome::Failed {
            branch: None,
            message: "The restack couldn’t be started.".into(),
        })
    }

    /// Push Stack's plan: each branch and its command, those with nowhere to go.
    pub(crate) async fn push_plan(
        &self,
        root: &Path,
        stack: &BranchStack,
        branches: Vec<Branch>,
    ) -> (Vec<stack::Push>, Vec<String>) {
        let (git, root, stack) = (self.git(), root.to_owned(), stack.clone());
        let plan = move || {
            let cancel = Cancel::new();
            let remotes = git
                .run(&root, &overterm_git::push_remote::REMOTES_ARGUMENTS, &cancel)
                .map(|it| overterm_git::push_remote::parse_remotes(&it.text))
                .unwrap_or_default();
            let config = git
                .run(&root, &overterm_git::push_remote::CONFIG_ARGUMENTS, &cancel)
                .map(|it| overterm_git::push_remote::parse_config(&it.text))
                .unwrap_or_default();
            let remote =
                match overterm_git::push_remote::choose(Some(stack.bottom()), &remotes, &config) {
                    overterm_git::push_remote::Choice::Remote(name) => Some(name),
                    _ => None,
                };
            stack::push_plan(&stack, &branches, &remotes, remote.as_deref())
        };
        on_a_thread(plan).await.unwrap_or_default()
    }

    /// Each push in turn; what refused it, by branch.
    pub(crate) async fn push_each(&self, root: &Path, pushes: &[stack::Push]) -> Vec<String> {
        let mut refused = Vec::new();
        for push in pushes {
            let work = crate::read::Work { doing: "Pushing…", arguments: push.arguments.clone() };
            if let Err(said) = self.work(root, &work).await {
                refused.push(format!("{}: {said}", push.branch));
            }
        }
        refused
    }

    /// `gh pr edit <n> --base <to>`.
    pub(crate) async fn retarget(&self, root: &Path, offer: &Retarget) -> Result<(), String> {
        let gh: Gh = self.gh().ok_or("GitHub's gh isn't installed.")?;
        let (root, arguments) = (root.to_owned(), offer.arguments());
        let run = move || gh.run(&root, &arguments, &Cancel::new()).map(|_| ());
        on_a_thread(run).await.unwrap_or(Ok(())).map_err(|it| it.to_string())
    }
}

fn restack_plan(
    git: &Git,
    root: &Path,
    shown: &BranchStack,
    pulls: &BTreeMap<String, Summary>,
    busy: &[(PathBuf, String)],
) -> Prepared {
    let cancel = Cancel::new();
    let arguments = refs::branch_arguments(false);
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let output = git.run(root, &arguments, &cancel).map(|it| it.text).unwrap_or_default();
    let branches = refs::branches(&output);
    let now = StackReader::default().read(git, root, &branches, pulls, &cancel);
    let shown_branches = shown.branches();
    let stack = now.stacks.iter().find(|found| {
        let theirs = found.branches();
        shown_branches.iter().any(|it| theirs.contains(it))
    });
    let (Some(trunk), Some(stack)) = (now.trunk.as_ref(), stack) else {
        return Prepared::Refused {
            title: "Nothing to restack".into(),
            words: "That stack isn’t there any more.".into(),
        };
    };
    let (mut tips, mut old_bases) = (BTreeMap::new(), BTreeMap::new());
    for branch in stack::restack_branches(stack) {
        let Some(row) = stack.row(&branch) else { continue };
        let Some(tip) = stack_git::tip(git, root, &format!("refs/heads/{branch}"), &cancel) else {
            continue;
        };
        tips.insert(branch.clone(), tip);
        let parent_head = pulls.get(&row.parent.name).and_then(|it| it.head_oid.clone());
        let parent = &row.parent.name;
        if let Some(base) =
            stack_git::old_base(git, root, &branch, parent, parent_head.as_deref(), &cancel)
        {
            old_bases.insert(branch, base);
        }
    }
    let steps = stack::restack_steps(stack, &trunk.reference, &tips, &old_bases);
    let listed = git
        .run(root, &["worktree", "list", "--porcelain"], &cancel)
        .map(|it| worktree::parse(&it.text))
        .unwrap_or_default();
    let listed: Vec<_> = listed.into_iter().filter(|it| !it.bare && !it.prunable).collect();
    let (mut checkouts, mut places) = (Vec::new(), BTreeMap::new());
    for step in &steps {
        let Some(one) = listed.iter().find(|it| it.branch.as_deref() == Some(&step.branch)) else {
            continue;
        };
        let path = PathBuf::from(&one.path);
        places.insert(step.branch.clone(), path.clone());
        checkouts.push(checkout(git, &step.branch, &path, busy, &cancel));
    }
    let refusals = RestackRefusal::check(&steps, &checkouts);
    if !refusals.is_empty() {
        let home = std::env::var("HOME").ok();
        let words: Vec<String> = refusals.iter().map(|it| it.sentence(home.as_deref())).collect();
        let title = match refusals.as_slice() {
            [RestackRefusal::NothingToDo] => "Nothing to restack",
            _ => "Restack refused",
        };
        return Prepared::Refused { title: title.into(), words: words.join("\n\n") };
    }
    let pushed = stack_git::pushed(git, root, &steps, &branches, &cancel);
    let question = RestackQuestion::make(stack, &steps, &pushed, None);
    Prepared::Ready(Box::new(Ready { steps, places, question }))
}

/// A checkout a restack would rewrite the branch of: dirty, mid-operation, or
/// worked in.
fn checkout(
    git: &Git,
    branch: &str,
    path: &Path,
    busy: &[(PathBuf, String)],
    cancel: &Cancel,
) -> RestackCheckout {
    let status = git.run(path, &["status", "--porcelain", "--untracked-files=no"], cancel);
    let dirty = status.is_ok_and(|it| !it.text.trim().is_empty());
    let git_dir = git.run(path, &["rev-parse", "--absolute-git-dir"], cancel);
    let in_progress = git_dir
        .ok()
        .and_then(|it| InProgress::read(Path::new(it.text.trim())))
        .map(|it| it.title().to_owned());
    let real = |it: &Path| std::fs::canonicalize(it).unwrap_or_else(|_| it.to_owned());
    let base = real(path);
    let busy = busy.iter().filter(|(folder, _)| real(folder).starts_with(&base));
    RestackCheckout {
        branch: branch.to_owned(),
        path: path.display().to_string(),
        dirty,
        in_progress,
        busy: busy.map(|it| it.1.clone()).collect(),
    }
}

impl OvergitPanel {
    /// What works in the window's tabs, by folder: an agent, by its tab.
    fn busy(&self, cx: &App) -> Vec<(PathBuf, String)> {
        let Some(workspace) = self.workspace.upgrade() else { return Vec::new() };
        let workspace = workspace.read(cx);
        let tabs = workspace.tabs().iter();
        let working = tabs.filter_map(|tab| {
            let agent = workspace.standing(tab.id).agent?;
            let folder = tab.directory.clone()?;
            let title = tab.custom_title.clone().unwrap_or_else(|| tab.shell_title.clone());
            Some((folder, format!("{} (tab “{title}”)", agent.name())))
        });
        working.collect()
    }

    fn pulls_listed(&self) -> Vec<Summary> {
        self.sections.pulls.clone().and_then(Result::ok).unwrap_or_default()
    }

    fn says(&mut self, title: &str, words: &str, cx: &mut Context<Self>) {
        self.said = Some(format!("{title}\n{words}"));
        cx.notify();
    }

    fn ask(
        &self,
        asks: Confirmation,
        yes: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (this, asked_in, workspace) =
            (cx.weak_entity(), self.front.clone(), self.workspace.clone());
        let answered = move |said: bool, _: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| {
                if said && this.front == asked_in {
                    yes(this, cx);
                }
            });
        };
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| it.confirm(asks, answered, window, cx));
        });
    }

    /// Read again now, refused or asked, then run.
    pub fn restack(&mut self, stack: &BranchStack, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(root), Some(reader)) = (self.front.clone(), self.reader.clone()) else { return };
        if self.is_doing() {
            return;
        }
        (self.said, self.failed) = (None, None);
        let (pulls, busy, stack) = (self.pulls_listed(), self.busy(cx), stack.clone());
        let asked_in = self.front.clone();
        cx.spawn_in(window, async move |this, cx| {
            let prepared = reader.restack_plan(&root, &stack, pulls, busy).await;
            let _ = overterm_field::here::update(&this, cx, |this, window, cx| {
                if this.front != asked_in {
                    return;
                }
                match prepared {
                    Prepared::Refused { title, words } => this.says(&title, &words, cx),
                    Prepared::Ready(ready) => this.ask_restack(*ready, window, cx),
                }
            });
        })
        .detach();
    }

    fn ask_restack(&mut self, ready: Ready, window: &mut Window, cx: &mut Context<Self>) {
        let question = &ready.question;
        let asks = Confirmation {
            title: question.title.clone().into(),
            scope: self.scope(),
            lines: question.detail.split("\n\n").map(|it| it.to_owned().into()).collect(),
            typed: question.typed_name.clone().map(Into::into),
            button: "Restack".into(),
            is_destructive: question.typed_name.is_some(),
            ..Confirmation::default()
        };
        self.ask(asks, move |this, cx| this.run_restack(ready, cx), window, cx);
    }

    pub(crate) fn run_restack(&mut self, ready: Ready, cx: &mut Context<Self>) {
        let (Some(root), Some(reader)) = (self.front.clone(), self.reader.clone()) else { return };
        self.running = Some("Restacking…");
        let Ready { steps, places, .. } = ready;
        let task = cx.spawn(async move |this, cx| {
            let outcome = reader.restack(&root, steps, places).await;
            let _ = this.update(cx, |this, cx| {
                (this.doing, this.running) = (None, None);
                this.says(&outcome.title(), &outcome.detail(), cx);
                this.reads(cx);
            });
        });
        self.doing = Some(task);
        cx.notify();
    }

    /// Every branch pushed in turn, bottom up — asked first, each with its command.
    pub fn push_stack(&mut self, stack: &BranchStack, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(root), Some(reader)) = (self.front.clone(), self.reader.clone()) else { return };
        if self.is_doing() {
            return;
        }
        (self.said, self.failed) = (None, None);
        let (branches, stack) = (self.branches().to_vec(), stack.clone());
        let asked_in = self.front.clone();
        cx.spawn_in(window, async move |this, cx| {
            let (pushes, skipped) = reader.push_plan(&root, &stack, branches).await;
            let _ = overterm_field::here::update(&this, cx, |this, window, cx| {
                if this.front != asked_in {
                    return;
                }
                if pushes.is_empty() {
                    let words = format!(
                        "No remote to push {}'s stack to. Add one first: git remote add <name> <url>.",
                        stack.bottom()
                    );
                    return this.says("Nothing to push", &words, cx);
                }
                let detail = stack::push_detail(&pushes, &skipped);
                let asks = Confirmation {
                    title: format!("Push {}'s stack ({} branches)?", stack.bottom(), pushes.len())
                        .into(),
                    scope: this.scope(),
                    lines: detail.split("\n\n").map(|it| it.to_owned().into()).collect(),
                    button: "Push Stack".into(),
                    is_destructive: pushes.iter().any(|it| it.forced),
                    ..Confirmation::default()
                };
                this.ask(asks, move |this, cx| this.run_push_stack(pushes, cx), window, cx);
            });
        })
        .detach();
    }

    pub(crate) fn run_push_stack(&mut self, pushes: Vec<stack::Push>, cx: &mut Context<Self>) {
        let (Some(root), Some(reader)) = (self.front.clone(), self.reader.clone()) else { return };
        self.running = Some("Pushing…");
        let task = cx.spawn(async move |this, cx| {
            let refused = reader.push_each(&root, &pushes).await;
            let _ = this.update(cx, |this, cx| {
                (this.doing, this.running) = (None, None);
                if refused.is_empty() {
                    let names: Vec<&str> = pushes.iter().map(|it| it.branch.as_str()).collect();
                    let title = format!("Pushed {} branches", pushes.len());
                    this.says(&title, &names.join(", "), cx);
                } else {
                    this.says("Some branches weren’t pushed", &refused.join("\n\n"), cx);
                }
                this.pulls_due = true;
                this.reads(cx);
            });
        });
        self.doing = Some(task);
        cx.notify();
    }

    /// `gh pr edit <n> --base <to>`, asked first.
    pub fn retarget(&mut self, offer: Retarget, window: &mut Window, cx: &mut Context<Self>) {
        let asks = Confirmation {
            title: offer.title().into(),
            scope: self.scope(),
            lines: offer.detail().split("\n\n").map(|it| it.to_owned().into()).collect(),
            button: "Retarget".into(),
            ..Confirmation::default()
        };
        self.ask(asks, move |this, cx| this.run_retarget(offer, cx), window, cx);
    }

    pub(crate) fn run_retarget(&mut self, offer: Retarget, cx: &mut Context<Self>) {
        let (Some(root), Some(reader)) = (self.front.clone(), self.reader.clone()) else { return };
        if self.is_doing() {
            return;
        }
        self.running = Some("Retargeting…");
        let task = cx.spawn(async move |this, cx| {
            let done = reader.retarget(&root, &offer).await;
            let _ = this.update(cx, |this, cx| {
                (this.doing, this.running) = (None, None);
                if let Err(said) = done {
                    this.says(&format!("Couldn’t retarget #{}", offer.number), &said, cx);
                }
                this.pulls_due = true;
                this.reads(cx);
            });
        });
        self.doing = Some(task);
        cx.notify();
    }
}
