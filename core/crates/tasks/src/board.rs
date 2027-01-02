//! The tasks as a board: a row a worktree, in the column that says what it needs.

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use overterm_layout::Mark;

use crate::task::worktree_of;
use crate::{PullRequest, PullRequestState, Task};

/// In the order in which they are looked at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Column {
    NeedsYou,
    Working,
    InReview,
    Open,
    NoTab,
    Done,
    Archived,
}

impl Column {
    pub const ALL: [Self; 7] = [
        Self::NeedsYou,
        Self::Working,
        Self::InReview,
        Self::Open,
        Self::NoTab,
        Self::Done,
        Self::Archived,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::NeedsYou => "Needs You",
            Self::Working => "Working",
            Self::InReview => "In Review",
            Self::Open => "Open",
            Self::NoTab => "No Tab",
            Self::Done => "Done",
            Self::Archived => "Archived",
        }
    }

    /// What its tab says comes first (it waits, it failed, it works), then its pull
    /// request, and then whether there is a tab at all.
    fn of(tab: Option<(Mark, bool)>, pull_request: Option<&PullRequest>) -> Self {
        let state = pull_request.map(|it| it.state);
        match (tab, state) {
            (Some((Mark::Waiting | Mark::Failed, _)), _) => Self::NeedsYou,
            (Some((_, true)), _) => Self::Working,
            (_, Some(PullRequestState::Merged | PullRequestState::Closed)) => Self::Done,
            (_, Some(PullRequestState::Open | PullRequestState::Draft)) => Self::InReview,
            (Some(_), None) => Self::Open,
            (None, None) => Self::NoTab,
        }
    }
}

/// A tab, as far as the board looks at it. `I` is what the window knows it by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tab<I> {
    pub id: I,
    /// Where its agent works, or its shell is.
    pub folder: PathBuf,
    pub mark: Mark,
    pub is_working: bool,
}

/// One of the repository's worktrees that isn't the main checkout.
#[derive(Debug, Clone, PartialEq)]
pub struct Worktree {
    pub path: PathBuf,
    /// `None`: on no branch.
    pub branch: Option<String>,
    pub pull_request: Option<PullRequest>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row<'a, I> {
    pub worktree: &'a Path,
    pub branch: &'a str,
    /// What was asked, else the branch.
    pub title: &'a str,
    pub column: Column,
    /// Of the tabs that work in it, the one that needs the person most.
    pub tab: Option<&'a I>,
    pub tabs: usize,
    /// As the list of worktrees has it, else as the task was last told.
    pub pull_request: Option<&'a PullRequest>,
    /// None for a worktree that nobody made with New Task.
    pub task: Option<&'a Task>,
}

/// A row for each task, and for each worktree without one. By column, and in a column the
/// newest first; those without a task, whose age nobody knows, after the others.
pub fn rows<'a, I>(
    tasks: &'a [Task],
    worktrees: &'a [Worktree],
    tabs: &'a [Tab<I>],
) -> Vec<Row<'a, I>> {
    let live = || tasks.iter().filter(|task| !task.is_archived());
    let has_task = |worktree: &&Worktree| !live().any(|task| task.worktree == worktree.path);
    let by_hand: Vec<&Worktree> = worktrees.iter().filter(has_task).collect();
    let listed: Vec<&Path> = live()
        .map(|task| task.worktree.as_path())
        .chain(by_hand.iter().map(|it| it.path.as_path()))
        .collect();
    let mut inside: BTreeMap<&Path, Vec<&Tab<I>>> = BTreeMap::new();
    for tab in tabs {
        if let Some(worktree) = worktree_of(&tab.folder, listed.iter().copied()) {
            inside.entry(worktree).or_default().push(tab);
        }
    }
    let row = |worktree: &'a Path, branch, title, pull_request, task| {
        let tabs = inside.get(worktree).map(Vec::as_slice).unwrap_or_default();
        let lead = tabs.iter().max_by_key(|tab| (tab.mark, tab.is_working));
        Row {
            worktree,
            branch,
            title,
            column: Column::of(lead.map(|tab| (tab.mark, tab.is_working)), pull_request),
            tab: lead.map(|tab| &tab.id),
            tabs: tabs.len(),
            pull_request,
            task,
        }
    };
    let of_task = |task: &'a Task| {
        let title = task.title();
        if task.is_archived() {
            return Row {
                worktree: &task.worktree,
                branch: &task.branch,
                title,
                column: Column::Archived,
                tab: None,
                tabs: 0,
                pull_request: task.pull_request.as_ref(),
                task: Some(task),
            };
        }
        let now = worktrees.iter().find(|it| it.path == task.worktree);
        let pull_request =
            now.and_then(|it| it.pull_request.as_ref()).or(task.pull_request.as_ref());
        row(&task.worktree, &task.branch, title, pull_request, Some(task))
    };
    let of_worktree = |it: &&'a Worktree| {
        let folder = || it.path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
        let name = it.branch.as_deref().unwrap_or_else(folder);
        row(&it.path, name, name, it.pull_request.as_ref(), None)
    };
    let mut rows: Vec<Row<'a, I>> =
        tasks.iter().map(of_task).chain(by_hand.iter().map(of_worktree)).collect();
    rows.sort_by_key(|row| (row.column, Reverse(row.task.map(|task| task.created))));
    rows
}
