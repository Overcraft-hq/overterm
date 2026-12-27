//! All tasks, and their file.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};

use jiff::Timestamp;
use overterm_activity::agent::Agent;
use serde_json::Value;

use crate::file::Kept;
use crate::task::{Archived, PullRequest, Task, worktree_of};

/// The tasks there are, the oldest first, in a file of this user's alone.
///
/// What changes one is written at once. An error is of the file alone: what was asked
/// for is so, and is written with the next change.
#[derive(Debug)]
pub struct Tasks {
    file: Kept,
    tasks: Vec<Task>,
    /// What this version can't read at all, for a newer one.
    unread: Vec<Value>,
}

impl Tasks {
    pub fn open(file: impl Into<PathBuf>) -> Self {
        let (file, found) = Kept::open(file.into(), "tasks", Value::is_array);
        let mut it = Self { file, tasks: Vec::new(), unread: Vec::new() };
        for one in found.iter().flat_map(|list| list.as_array().into_iter().flatten()) {
            match Task::read(one) {
                Some(task) => it.tasks.push(task),
                None => it.unread.push(one.clone()),
            }
        }
        it
    }

    /// What the person should know of the file.
    pub fn note(&self) -> Option<&str> {
        self.file.note()
    }

    pub fn all(&self) -> &[Task] {
        &self.tasks
    }

    /// The task of a worktree that is there.
    pub fn of(&self, worktree: &Path) -> Option<&Task> {
        self.tasks.iter().find(|task| !task.is_archived() && task.worktree == worktree)
    }

    /// The task that `folder` belongs to.
    pub fn around(&self, folder: &Path) -> Option<&Task> {
        let there = self.tasks.iter().filter(|task| !task.is_archived());
        self.of(worktree_of(folder, there.map(|task| task.worktree.as_path()))?)
    }

    /// How many of an agent's ideas are open: those of its pane, and those of its
    /// checkout, since a pane has another name after a restart.
    pub fn proposed(&self, pane: &str, checkout: &Path, is_there: impl Fn(&Path) -> bool) -> usize {
        let is_its = |task: &&Task| {
            let is_its = |by: &crate::Proposer| by.pane == pane || by.checkout == checkout;
            task.proposer.as_ref().is_some_and(is_its)
        };
        let open = self.tasks.iter().filter(|task| !task.is_archived()).filter(is_its);
        open.filter(|task| is_there(&task.worktree)).count()
    }

    /// New Task's. One that was in the same worktree is over; one that was archived there
    /// isn't, and finds another place when it is taken up again.
    pub fn begin(&mut self, task: Task) -> io::Result<()> {
        self.tasks.retain(|other| other.is_archived() || other.worktree != task.worktree);
        self.tasks.push(task);
        self.write()
    }

    /// An agent runs in `folder`.
    pub fn note_agent(
        &mut self,
        folder: &Path,
        agent: Agent,
        session: Option<&str>,
        now: Timestamp,
    ) -> io::Result<()> {
        let worktree = self.around(folder).map(|task| task.worktree.clone());
        self.change(now, |task| {
            let is_it = !task.is_archived() && Some(&task.worktree) == worktree.as_ref();
            is_it && task.note_agent(agent, session)
        })
    }

    /// The pull requests of a repository's branches. One that isn't named keeps what is
    /// known of it.
    pub fn note_pull_requests(
        &mut self,
        repository: &Path,
        found: &HashMap<String, PullRequest>,
        now: Timestamp,
    ) -> io::Result<()> {
        self.change(now, |task| {
            let found = found.get(&task.branch).filter(|_| task.repository == repository);
            found.is_some_and(|found| task.note_pull_request(found))
        })
    }

    /// Of those that were begun together, this is the one. Nothing on the disk changes.
    pub fn keep(&mut self, worktree: &Path, now: Timestamp) -> io::Result<()> {
        let Some(comparison) = self.of(worktree).and_then(|task| task.comparison.clone()) else {
            return Ok(());
        };
        self.change(now, |task| {
            let is_kept = !task.is_archived() && task.worktree == worktree;
            let is_new = task.comparison.as_ref() == Some(&comparison) && task.is_kept != is_kept;
            task.is_kept ^= is_new;
            is_new
        })
    }

    /// Its worktree goes, and it stays, to be taken up again.
    pub fn archive(
        &mut self,
        worktree: &Path,
        archived: Archived,
        now: Timestamp,
    ) -> io::Result<()> {
        self.change(now, |task| {
            let is_it = !task.is_archived() && task.worktree == worktree;
            if is_it {
                task.archive(Some(archived.clone()));
            }
            is_it
        })
    }

    /// An archived one, there again at `worktree`: where it was, or where there was room.
    pub fn restore(&mut self, archived: &Task, worktree: &Path, now: Timestamp) -> io::Result<()> {
        let is_it = |task: &Task| task.is_archived() && task.is(archived);
        let Some(at) = self.tasks.iter().position(is_it) else { return Ok(()) };
        let mut task = self.tasks.remove(at);
        task.archive(None);
        task.worktree = worktree.to_owned();
        task.updated = now;
        self.begin(task)
    }

    /// For good: a task whose worktree was removed, or one that was archived.
    pub fn forget(&mut self, task: &Task) -> io::Result<()> {
        let before = self.tasks.len();
        self.tasks.retain(|other| !other.is(task));
        if self.tasks.len() == before { Ok(()) } else { self.write() }
    }

    /// Those whose worktree somebody deleted are forgotten
    /// ([`overterm_platform::is_deleted`]): not one on a disk that isn't there, nor an
    /// archived one, which has none.
    pub fn forget_deleted(&mut self, is_deleted: impl Fn(&Path) -> bool) -> io::Result<()> {
        let before = self.tasks.len();
        self.tasks.retain(|task| task.is_archived() || !is_deleted(&task.worktree));
        if self.tasks.len() == before { Ok(()) } else { self.write() }
    }

    fn change(
        &mut self,
        now: Timestamp,
        mut change: impl FnMut(&mut Task) -> bool,
    ) -> io::Result<()> {
        let mut is_changed = false;
        for task in &mut self.tasks {
            if change(task) {
                task.updated = now;
                is_changed = true;
            }
        }
        if is_changed { self.write() } else { Ok(()) }
    }

    fn write(&self) -> io::Result<()> {
        let all = self.tasks.iter().map(Task::written).chain(self.unread.iter().cloned());
        self.file.write(&Value::Array(all.collect()))
    }
}
