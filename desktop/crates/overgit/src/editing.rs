//! An earlier commit of the current branch reworded, squashed into its
//! parent, fixed up into an older one, or dropped (Swift's GIT-G13): `git
//! rebase -i` over a todo `overterm_git::history::HistoryEdit` writes, handed
//! to git as its sequence editor. Always asked first, with the commits made
//! again counted and those a remote has named; a reword's question is its
//! message's field. Only a plain commit on the branch's own line is offered.
//! A rebase that stops on a conflict leaves the panel's Continue/Abort strip,
//! as any other.

use std::path::Path;

use gpui::{App, AppContext as _, Context, Entity, Focusable as _, Window};
use overterm_field::Field;
use overterm_git::history::{self, HistoryEdit};
use overterm_git::log::Commit;
use overterm_window::Confirmation;

use crate::panel::OvergitPanel;
use crate::read::Reader;

/// Older commits Fix Up offers at most.
const FIXUP_TARGETS: usize = 10;

/// What an edit rewrites: from `base` (none: the root), the commits oldest
/// first, and what it asks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub base: Option<String>,
    pub commits: Vec<String>,
    pub oldest: String,
    pub asked: (String, String),
}

/// A reword being written: its commit, its plan, the field.
pub(crate) struct Rewording {
    pub commit: Commit,
    pub plan: Plan,
    pub field: Entity<Field>,
}

/// The edits a commit is offered, and the older commits Fix Up can go into
/// (the parent first): none unless it is a plain commit on the branch's line.
pub fn offers(commit: &Commit, line: &[Commit], has_branch: bool) -> Option<(bool, Vec<Commit>)> {
    if !has_branch || commit.is_merge() {
        return None;
    }
    let index = line.iter().position(|it| it.sha == commit.sha)?;
    let older: Vec<Commit> =
        line[index + 1..].iter().take(FIXUP_TARGETS).filter(|it| !it.is_merge()).cloned().collect();
    let squashes = older.first().is_some_and(|it| commit.parents.first() == Some(&it.sha));
    Some((squashes, older))
}

impl Reader {
    /// Everything read before asking.
    pub async fn edit_plan(
        &self,
        root: &Path,
        commit: &Commit,
        edit: &HistoryEdit,
        branch: &str,
    ) -> Result<Plan, String> {
        if commit.is_merge() {
            return Err(format!(
                "{} is a merge: only plain commits are edited here.",
                commit.short
            ));
        }
        let Some(oldest) = edit.oldest(commit) else {
            return Err(format!("{} has no parent to go into.", commit.short));
        };
        let short: String = oldest.chars().take(7).collect();
        let parent = self
            .read_words(root, &history::parent_arguments(&oldest))
            .await
            .map_err(|_| format!("git couldn’t read {short}."))?;
        // The rebase starts at the oldest changed commit's parent; a root commit's is --root.
        let base = parent.split_whitespace().nth(1).map(str::to_owned);
        let range = self
            .read_words(root, &history::range_arguments(base.as_deref()))
            .await
            .map_err(|_| format!("git couldn’t list {branch}’s commits."))?;
        let Some(commits) = history::linear(&range) else {
            return Err(format!(
                "A merge comes after it on {branch}: editing here would flatten it. Use git rebase --rebase-merges in a terminal."
            ));
        };
        if !commits.contains(&commit.sha) || !commits.contains(&oldest) {
            return Err(format!("{} isn’t on {branch}.", commit.short));
        }
        // Unreadable: counted as all pushed — asking too loudly is the cheap mistake.
        let unpushed = self
            .read_words(root, &history::unpushed_arguments(base.as_deref()))
            .await
            .ok()
            .and_then(|it| it.trim().parse::<usize>().ok())
            .unwrap_or(0);
        let rewritten = commits.len();
        let pushed = rewritten.saturating_sub(unpushed);
        let asked = edit.question(commit, branch, rewritten as i64, pushed as i64);
        Ok(Plan { base, commits, oldest, asked })
    }

    /// A commit's whole message.
    pub async fn message(&self, root: &Path, sha: &str) -> Option<String> {
        self.read_words(root, &history::message_arguments(sha)).await.ok()
    }

    /// The rebase: the todo and the message in a folder of their own, gone
    /// after the run. git's own words when it refuses or stops.
    pub async fn edit(
        &self,
        root: &Path,
        commit: &Commit,
        edit: &HistoryEdit,
        plan: &Plan,
        message: Option<&str>,
    ) -> Result<(), String> {
        let folder = tempfile::Builder::new()
            .prefix("overterm-rebase-")
            .tempdir()
            .map_err(|it| it.to_string())?;
        let amend = match message {
            Some(message) => {
                let file = folder.path().join("message");
                std::fs::write(&file, message).map_err(|it| it.to_string())?;
                Some(history::amend_command(&file.to_string_lossy()))
            }
            None => None,
        };
        let Some(todo) = edit.todo(&commit.sha, &plan.commits, amend.as_deref()) else {
            return Err(format!("{} can’t be edited that way here.", commit.short));
        };
        let todo_file = folder.path().join("todo");
        std::fs::write(&todo_file, todo).map_err(|it| it.to_string())?;
        let environment = history::environment(&todo_file.to_string_lossy());
        let arguments = history::rebase_arguments(plan.base.as_deref());
        self.work_with(root, &arguments, &environment).await
    }
}

impl OvergitPanel {
    /// The current branch's line, newest first, among the commits loaded.
    pub fn branch_line(&self) -> Vec<Commit> {
        self.history().map(|it| history::branch_line(&it.commits)).unwrap_or_default()
    }

    /// Read, then asked: the reword's field, or the question.
    pub fn edit_history(
        &mut self,
        commit: Commit,
        edit: HistoryEdit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(root), Some(reader), Some(branch)) =
            (self.front.clone(), self.reader.clone(), self.current_branch().map(str::to_owned))
        else {
            return;
        };
        if self.is_doing() || self.in_progress() {
            self.failed = Some("Finish or abort what git is in the middle of first.".into());
            return cx.notify();
        }
        self.failed = None;
        let asked_in = self.front.clone();
        cx.spawn_in(window, async move |this, cx| {
            let plan = reader.edit_plan(&root, &commit, &edit, &branch).await;
            let message = match (&plan, &edit) {
                (Ok(_), HistoryEdit::Reword) => reader.message(&root, &commit.sha).await,
                (Ok(plan), HistoryEdit::SquashIntoParent) => {
                    let parent = reader.message(&root, &plan.oldest).await.unwrap_or_default();
                    let own = reader.message(&root, &commit.sha).await;
                    Some(history::squashed_message(&parent, &own.unwrap_or(commit.subject.clone())))
                }
                _ => None,
            };
            let _ = overterm_field::here::update(&this, cx, |this, window, cx| {
                if this.front != asked_in {
                    return;
                }
                match plan {
                    Err(why) => {
                        this.failed = Some(why);
                        cx.notify();
                    }
                    Ok(plan) if edit == HistoryEdit::Reword => {
                        let current = message.unwrap_or(commit.subject.clone());
                        this.start_rewording(commit, plan, current.trim(), window, cx);
                    }
                    Ok(plan) => this.ask_edit(commit, edit, plan, message, window, cx),
                }
            });
        })
        .detach();
    }

    fn ask_edit(
        &mut self,
        commit: Commit,
        edit: HistoryEdit,
        plan: Plan,
        message: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let button = match edit {
            HistoryEdit::SquashIntoParent => "Squash",
            HistoryEdit::Fixup { .. } => "Fix Up",
            HistoryEdit::Drop => "Drop",
            HistoryEdit::Reword => "Reword",
        };
        let asks = Confirmation {
            title: plan.asked.0.clone().into(),
            scope: self.scope(),
            lines: plan.asked.1.split("\n\n").map(|it| it.to_owned().into()).collect(),
            button: button.into(),
            is_destructive: edit == HistoryEdit::Drop,
            ..Confirmation::default()
        };
        let (this, asked_in) = (cx.weak_entity(), self.front.clone());
        let answered = move |yes: bool, _: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| {
                if yes && this.front == asked_in {
                    this.run_edit(commit, edit, plan, message, cx);
                }
            });
        };
        let workspace = self.workspace.clone();
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| it.confirm(asks, answered, window, cx));
        });
    }

    fn start_rewording(
        &mut self,
        commit: Commit,
        plan: Plan,
        current: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let field = cx.new(|cx| {
            let mut field = Field::area("Commit message", 3, 8, cx);
            field.set_text(current, cx);
            field
        });
        window.focus(&field.focus_handle(cx), cx);
        self.rewording = Some(Rewording { commit, plan, field });
        cx.notify();
    }

    /// The reword's Reword: its message, as written.
    pub fn reword(&mut self, cx: &mut Context<Self>) {
        let Some(rewording) = self.rewording.take() else { return };
        let text = rewording.field.read(cx).text().trim().to_owned();
        if text.is_empty() {
            self.rewording = Some(rewording);
            return;
        }
        let Rewording { commit, plan, .. } = rewording;
        self.run_edit(commit, HistoryEdit::Reword, plan, Some(text + "\n"), cx);
    }

    pub fn cancel_rewording(&mut self, cx: &mut Context<Self>) {
        if self.rewording.take().is_some() {
            cx.notify();
        }
    }

    pub(crate) fn run_edit(
        &mut self,
        commit: Commit,
        edit: HistoryEdit,
        plan: Plan,
        message: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let (Some(root), Some(reader)) = (self.front.clone(), self.reader.clone()) else { return };
        if self.is_doing() {
            return;
        }
        let title = edit.title(&commit);
        (self.running, self.failed) = (Some("Rewriting the branch…"), None);
        let generation = self.generation;
        let done = cx.background_spawn(async move {
            reader.edit(&root, &commit, &edit, &plan, message.as_deref()).await
        });
        let task = cx.spawn(async move |this, cx| {
            let done = done.await;
            let _ = this.update(cx, |this, cx| {
                (this.doing, this.running) = (None, None);
                if this.generation == generation
                    && let Err(said) = done
                {
                    let mut first = title.chars();
                    let title: String = first
                        .next()
                        .map(|it| it.to_lowercase().chain(first).collect())
                        .unwrap_or_default();
                    this.failed = Some(format!("Couldn’t {title}: {said}"));
                }
                this.reads(cx);
                cx.notify();
            });
        });
        self.doing = Some(task);
        cx.notify();
    }
}
