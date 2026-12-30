//! The panel's sections, which are open, and the list they make: one list of
//! rows of one height, a section's header then its rows, so only those in
//! sight are drawn however long the history is.

use std::collections::{BTreeSet, HashSet};

use overterm_git::branch_tree::{self, BranchNode};
use overterm_git::graph;
use overterm_git::history::ReflogEntry;
use overterm_git::log::Commit;
use overterm_git::refs::{Branch, Remote, Tag};
use overterm_git::stash::Stash;
use overterm_git::worktree::Worktree;
use overterm_github::pull_request::Summary;
use overterm_github::stack::BranchStack;

/// The collapsible parts, in the order they are drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Section {
    Commits,
    Branches,
    PullRequests,
    Worktrees,
    Stashes,
    Tags,
    Remotes,
    Reflog,
}

impl Section {
    pub const ALL: [Section; 8] = [
        Section::Commits,
        Section::Branches,
        Section::PullRequests,
        Section::Worktrees,
        Section::Stashes,
        Section::Tags,
        Section::Remotes,
        Section::Reflog,
    ];

    /// Open the first time, as Swift's are.
    pub const OPEN: [Section; 3] = [Section::Commits, Section::Branches, Section::Worktrees];

    pub fn title(self) -> &'static str {
        match self {
            Section::Commits => "Commits",
            Section::Branches => "Branches",
            Section::PullRequests => "Pull Requests",
            Section::Worktrees => "Worktrees",
            Section::Stashes => "Stashes",
            Section::Tags => "Tags",
            Section::Remotes => "Remotes",
            Section::Reflog => "Reflog",
        }
    }

    /// Its name in what is remembered.
    pub fn id(self) -> &'static str {
        match self {
            Section::Commits => "commits",
            Section::Branches => "branches",
            Section::PullRequests => "pullrequests",
            Section::Worktrees => "worktrees",
            Section::Stashes => "stashes",
            Section::Tags => "tags",
            Section::Remotes => "remotes",
            Section::Reflog => "reflog",
        }
    }

    pub fn of_id(id: &str) -> Option<Section> {
        Section::ALL.into_iter().find(|it| it.id() == id)
    }
}

/// What was read of a section; `None` until it was read once, kept while it
/// is read again so reopening it doesn't blink.
#[derive(Clone, Debug, Default)]
pub struct Sections {
    pub commits: Option<Result<History, String>>,
    pub branches: Option<Result<Vec<Branch>, String>>,
    /// The repository's open pull requests, by gh.
    pub pulls: Option<Result<Vec<Summary>, String>>,
    pub worktrees: Option<Result<Vec<Worktree>, String>>,
    pub stashes: Option<Result<Vec<Stash>, String>>,
    pub tags: Option<Result<Vec<Tag>, String>>,
    pub remotes: Option<Result<Vec<Remote>, String>>,
    pub reflog: Option<Result<Vec<ReflogEntry>, String>>,
    /// The stacked branches, read with the branches.
    pub stacks: Vec<BranchStack>,
}

/// The commits and where each sits in the graph.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct History {
    pub commits: Vec<Commit>,
    pub graph: Vec<graph::Row>,
    /// The widest the graph is, in lanes.
    pub lanes: usize,
    /// git has older ones than these.
    pub more: bool,
}

/// The gutter's budget: past it, lanes are drawn on the last one.
pub const MAX_LANES: usize = 6;

impl History {
    pub fn new(commits: Vec<Commit>, more: bool) -> History {
        let graph = graph::rows(&commits, MAX_LANES);
        let lanes = graph::width(&graph);
        History { commits, graph, lanes, more }
    }
}

/// One row of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    Header(Section),
    Commit(usize),
    /// "Older commits…", under the last.
    Older,
    /// A stack's header: its trunk, Restack and Push.
    Stack(usize),
    /// A branch of a stack, by the stack and its row.
    StackBranch(usize, usize),
    Branch(BranchNode),
    Pull(usize),
    Worktree(usize),
    Stash(usize),
    Tag(usize),
    Remote(usize),
    Reflog(usize),
    /// What stands in a section instead of rows: reading, none, what failed.
    Note(Section, String),
}

impl Sections {
    /// How many a header says; none until read.
    pub fn count(&self, section: Section) -> Option<usize> {
        fn len<T>(it: &Option<Result<Vec<T>, String>>) -> Option<usize> {
            it.as_ref()?.as_ref().ok().map(Vec::len)
        }
        match section {
            Section::Commits => self.commits.as_ref()?.as_ref().ok().map(|it| it.commits.len()),
            Section::Branches => self
                .branches
                .as_ref()?
                .as_ref()
                .ok()
                .map(|it| it.iter().filter(|b| !b.remote).count()),
            Section::PullRequests => len(&self.pulls),
            Section::Worktrees => len(&self.worktrees),
            Section::Stashes => len(&self.stashes),
            Section::Tags => len(&self.tags),
            Section::Remotes => len(&self.remotes),
            Section::Reflog => len(&self.reflog),
        }
    }

    /// The list: each section's header, and an open one's rows. `query` keeps
    /// the branches holding its words; `folders` are the branch folders open.
    pub fn rows(
        &self,
        open: &BTreeSet<Section>,
        query: &str,
        folders: &HashSet<String>,
    ) -> Vec<Row> {
        let mut rows = Vec::new();
        for section in Section::ALL {
            rows.push(Row::Header(section));
            if !open.contains(&section) {
                continue;
            }
            let at = rows.len();
            let failed = |it: &String| Row::Note(section, it.clone());
            match section {
                Section::Commits => match &self.commits {
                    Some(Ok(history)) => {
                        rows.extend((0..history.commits.len()).map(Row::Commit));
                        if history.more {
                            rows.push(Row::Older);
                        }
                    }
                    Some(Err(error)) => rows.push(failed(error)),
                    None => {}
                },
                Section::Branches => match &self.branches {
                    Some(Ok(branches)) => {
                        let shown = branch_tree::matching(branches, query);
                        // A search opens every folder: what matched is never hidden.
                        let folders = match query.trim().is_empty() {
                            true => folders.clone(),
                            false => branch_tree::folders(&shown).into_iter().collect(),
                        };
                        // The stacks stand over the tree, unless a search is typed.
                        if query.trim().is_empty() {
                            for (at, stack) in self.stacks.iter().enumerate() {
                                rows.push(Row::Stack(at));
                                rows.extend(
                                    (0..stack.rows.len()).map(|row| Row::StackBranch(at, row)),
                                );
                            }
                        }
                        rows.extend(
                            branch_tree::rows(&shown, &folders).into_iter().map(Row::Branch),
                        );
                    }
                    Some(Err(error)) => rows.push(failed(error)),
                    None => {}
                },
                Section::PullRequests => indices(&self.pulls, Row::Pull, &mut rows, section),
                Section::Worktrees => indices(&self.worktrees, Row::Worktree, &mut rows, section),
                Section::Stashes => indices(&self.stashes, Row::Stash, &mut rows, section),
                Section::Tags => indices(&self.tags, Row::Tag, &mut rows, section),
                Section::Remotes => indices(&self.remotes, Row::Remote, &mut rows, section),
                Section::Reflog => indices(&self.reflog, Row::Reflog, &mut rows, section),
            }
            if rows.len() == at {
                let words = match self.count(section) {
                    None => "Reading…".to_owned(),
                    Some(_) if section == Section::Branches && !query.trim().is_empty() => {
                        "No branch matches.".to_owned()
                    }
                    Some(_) => format!("No {}.", section.title().to_lowercase()),
                };
                rows.push(Row::Note(section, words));
            }
        }
        rows
    }
}

fn indices<T>(
    read: &Option<Result<Vec<T>, String>>,
    row: fn(usize) -> Row,
    rows: &mut Vec<Row>,
    section: Section,
) {
    match read {
        Some(Ok(items)) => rows.extend((0..items.len()).map(row)),
        Some(Err(error)) => rows.push(Row::Note(section, error.clone())),
        None => {}
    }
}
