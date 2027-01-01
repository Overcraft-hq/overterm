//! The pane's reasons: why each file changed under its head, By Reason, Commit Alone and
//! Draft (Swift's `DiffModel+Reasons` and `draftCommitMessage`).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{AppContext as _, Context, Window};
use jiff::Timestamp;
use overterm_git::reasons::Group;
use overterm_git::status::Kind;

use crate::card::Action;
use crate::pane::ChangesPane;
use crate::scope::Scope;
use crate::why::{self, ByReason, Why};

/// Sets its flag when it goes: whoever waited doesn't any more.
struct Stop(Arc<AtomicBool>);

impl Drop for Stop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

impl ChangesPane {
    /// How many rows a file's reasons take: the newest, or every one once opened.
    pub fn why_rows(&self, path: &str) -> usize {
        let count = self.why.of(path).len();
        match self.why_open.contains(path) {
            true => count,
            false => count.min(1),
        }
    }

    /// A press on a file's reason: all of them, or back to the newest.
    pub fn toggle_why(&mut self, path: &str, cx: &mut Context<Self>) {
        if !self.why_open.remove(path) {
            self.why_open.insert(path.to_owned());
        }
        self.lay(cx);
    }

    /// What the agents' logs say of the checkout, read on another thread: one read at a
    /// time, once more when asked meanwhile. After the first, only what the logs added.
    pub(crate) fn read_why(&mut self, cx: &mut Context<Self>) {
        let (Some(root), Some(reader), Some(agents)) =
            (self.front.clone(), self.reader.clone(), self.agents.clone())
        else {
            return;
        };
        if self.reasoning.is_some() {
            self.reason_again = true;
            return;
        }
        let base = match &self.read {
            Some(Ok(read)) => read.comparison.merge_base().map(str::to_owned),
            _ => None,
        };
        let asked_in = self.front.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Stop(stop.clone());
        let read = cx.background_spawn(async move {
            let times = match &base {
                Some(base) => reader.times_since(&root, base).await,
                None => None,
            };
            let since = why::since(times.as_deref(), Timestamp::now());
            let worktrees = reader.worktrees(&root).await;
            Why { files: agents.made(&root, &worktrees, since, &stop) }
        });
        self.reasoning = Some(cx.spawn(async move |this, cx| {
            let _stopped = stopped;
            let why = read.await;
            let _ = this.update(cx, |this, cx| {
                this.reasoning = None;
                if this.front == asked_in && this.why != why {
                    this.why = why;
                    this.regroup();
                    this.lay(cx);
                }
                if std::mem::take(&mut this.reason_again) {
                    this.read_why(cx);
                }
            });
        }));
    }

    /// By Reason on or off.
    pub fn set_by_reason(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.by_reason == on {
            return;
        }
        self.by_reason = on;
        if on {
            self.scope = Scope::Uncommitted;
            self.read_groups(cx);
        } else {
            (self.grouped, self.grouping) = (None, None);
        }
        self.lay(cx);
    }

    /// What isn't staged, read again — one `git diff` of the checkout, index to files — while
    /// By Reason shows.
    pub(crate) fn read_groups(&mut self, cx: &mut Context<Self>) {
        if !self.by_reason || self.shown_scope() != Scope::Uncommitted {
            return;
        }
        let (Some(root), Some(reader)) = (self.front.clone(), self.reader.clone()) else { return };
        let files = self.files().to_vec();
        let (untracked, tracked): (Vec<_>, Vec<_>) =
            files.into_iter().partition(|it| it.kind == Kind::Untracked);
        let tracked: Vec<String> = tracked.into_iter().map(|it| it.path).collect();
        let untracked: Vec<String> = untracked.into_iter().map(|it| it.path).collect();
        let why = self.why.clone();
        let asked_in = self.front.clone();
        let read = cx.background_spawn(async move {
            let diff = match tracked.is_empty() {
                true => String::new(),
                false => reader.unstaged(&root).await,
            };
            ByReason::new(&diff, &tracked, &untracked, &why)
        });
        self.grouping = Some(cx.spawn(async move |this, cx| {
            let grouped = read.await;
            let _ = this.update(cx, |this, cx| {
                this.grouping = None;
                if this.front == asked_in && this.by_reason {
                    this.grouped = Some(grouped);
                    this.regroup();
                    cx.notify();
                }
            });
        }));
    }

    /// The groups again, from what was read and the edits known now.
    fn regroup(&mut self) {
        let why = &self.why;
        if let Some(grouped) = self.grouped.as_mut() {
            grouped.groups = overterm_git::reasons::groups(&grouped.files, &why.edits());
        }
    }

    /// One reason's hunks into the index — one patch, applied whole or not at all — and its
    /// untracked files added. The files stay as they are.
    pub fn stage_reason(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(grouped) = self.grouped.as_ref() else { return };
        let Some(group) = grouped.group(id) else { return };
        let (patch, untracked) = overterm_git::reasons::patch(group, &grouped.files);
        if patch.is_empty() && untracked.is_empty() {
            self.failed = Some("Nothing of this reason is left to stage.".into());
            return cx.notify();
        }
        self.doing(cx, move |reader, root| async move {
            if !patch.is_empty() {
                reader.does(&root, Action::Stage.arguments(), Some(&patch)).await?;
            }
            if !untracked.is_empty() {
                let mut arguments = vec!["add", "--"];
                arguments.extend(untracked.iter().map(String::as_str));
                reader.does(&root, &arguments, None).await?;
            }
            Ok(())
        });
    }

    /// Commit Alone: this reason and nothing else staged — what was staged before goes back
    /// to the files' unstaged changes, kept — and the composer opened with its message filled
    /// in (a message typed by hand is kept). Committing is still the person's press.
    pub fn commit_alone(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(root), Some(reader)) = (self.front.clone(), self.reader.clone()) else { return };
        let Some(Ok(read)) = self.read.as_ref() else { return };
        let has_staged = read.files.iter().any(|it| it.staged);
        let has_head = read.head.is_some();
        let Some(group) = self.grouped.as_ref().and_then(|it| it.group(id)).cloned() else {
            return;
        };
        let why = self.why.clone();
        let id = id.to_owned();
        let done = cx.background_spawn(async move {
            let mut group = group;
            let mut grouped = None;
            if has_staged {
                let arguments: &[&str] = match has_head {
                    true => &["restore", "--staged", "--", "."],
                    false => &["rm", "-r", "--cached", "--quiet", "--", "."],
                };
                reader.does(&root, arguments, None).await?;
                // The hunks are counted against the index, which just changed.
                let read = reader.read(&root, false, false).await.map_err(|_| moved())?;
                let (untracked, tracked): (Vec<_>, Vec<_>) =
                    read.files.into_iter().partition(|it| it.kind == Kind::Untracked);
                let tracked: Vec<String> = tracked.into_iter().map(|it| it.path).collect();
                let untracked: Vec<String> = untracked.into_iter().map(|it| it.path).collect();
                let diff = reader.unstaged(&root).await;
                let again = ByReason::new(&diff, &tracked, &untracked, &why);
                group = again.group(&id).cloned().ok_or_else(moved)?;
                grouped = Some(again);
            }
            Ok::<_, String>((group, grouped))
        });
        let asked_in = self.front.clone();
        cx.spawn_in(window, async move |this, cx| {
            let done = done.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if this.front != asked_in {
                    return;
                }
                match done {
                    Err(why) => {
                        this.failed = Some(why);
                        this.reads(cx);
                    }
                    Ok((group, grouped)) => {
                        if let Some(grouped) = grouped {
                            this.grouped = Some(grouped);
                        }
                        this.stage_reason(&group.id(), cx);
                        this.prefill(&group.message(), cx);
                        this.compose(window, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The message filled in, unless the person wrote one of their own.
    fn prefill(&mut self, message: &str, cx: &mut Context<Self>) {
        if message.is_empty() || !self.may_fill(cx) {
            return;
        }
        self.message.update(cx, |it, cx| it.set_text(message, cx));
        self.prefilled = Some(message.to_owned());
    }

    /// The message is empty, or still what was filled in.
    fn may_fill(&self, cx: &gpui::App) -> bool {
        let typed = self.message.read(cx).text().trim().to_owned();
        typed.is_empty() || self.prefilled.as_deref().map(str::trim) == Some(typed.as_str())
    }

    /// Whether Draft may write: there is something to commit and no message of the person's.
    pub fn can_draft(&self, cx: &gpui::App) -> bool {
        matches!(&self.read, Some(Ok(read)) if !read.files.is_empty()) && self.may_fill(cx)
    }

    /// Draft: a message for what Commit would commit — the staged files, or with none staged
    /// every one — from why the agents changed them and how the last commits are written. One
    /// `git log`, no agent and no network.
    pub fn draft(&mut self, cx: &mut Context<Self>) {
        if !self.can_draft(cx) {
            return;
        }
        let (Some(root), Some(reader)) = (self.front.clone(), self.reader.clone()) else { return };
        let Some(Ok(read)) = self.read.as_ref() else { return };
        let staged: Vec<String> =
            read.files.iter().filter(|it| it.staged).map(|it| it.path.clone()).collect();
        let paths = match staged.is_empty() && !self.amend {
            true => read.files.iter().map(|it| it.path.clone()).collect(),
            false => staged,
        };
        if paths.is_empty() {
            return;
        }
        let why = self.why.clone();
        let asked_in = self.front.clone();
        let written = cx.background_spawn(async move {
            let log = reader.recent(&root).await;
            why.draft(&paths, &log)
        });
        cx.spawn(async move |this, cx| {
            let text = written.await;
            let _ = this.update(cx, |this, cx| {
                if this.front == asked_in && !text.is_empty() && this.may_fill(cx) {
                    this.message.update(cx, |it, cx| it.set_text(&text, cx));
                    this.prefilled = Some(text);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// A hunk's row in By Reason: the file's card, By Reason left.
    pub fn reveal(&mut self, path: &str, cx: &mut Context<Self>) {
        self.set_by_reason(false, cx);
        if self.is_folded(path) {
            self.toggle_fold(path, cx);
        }
        self.marked = Some(path.to_owned());
        if let Some(at) = self.rows.iter().position(|row| {
            matches!(row, crate::rows::Row::File(it) if self.files().get(*it).is_some_and(|file| file.path == path))
        }) {
            self.scroll.scroll_to_item(at, gpui::ScrollStrategy::Top);
        }
        cx.notify();
    }

    /// The groups By Reason shows, or none while it isn't on.
    pub fn groups(&self) -> Option<&[Group]> {
        let grouped = self.grouped.as_ref().filter(|_| self.by_reason)?;
        Some(&grouped.groups)
    }
}

fn moved() -> String {
    "This reason’s changes moved while the rest was unstaged; nothing was staged.".into()
}
