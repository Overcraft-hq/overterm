//! A task put away: its worktree goes, its branch stays, and what wasn't committed is
//! committed only when the person says so. Never as a stash: every worktree of the
//! repository has the same.

use std::path::{Path, PathBuf};

use crate::task::Task;

/// What is known of the worktree before anybody is asked.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Facts {
    pub name: String,
    /// `None`: on no branch.
    pub branch: Option<String>,
    pub is_main: bool,
    /// Files that git would commit, those that are new to it too.
    pub uncommitted: usize,
    /// What the repository runs before.
    pub command: Option<String>,
    /// What there is room for then, in a sentence.
    pub frees: Option<String>,
}

impl Facts {
    /// Why it can't be put away. `commits`: the box is ticked.
    pub fn refusal(&self, commits: bool) -> Option<String> {
        let name = &self.name;
        if self.is_main {
            return Some(
                "The main checkout is never archived: it isn't a task's worktree.".to_owned(),
            );
        }
        let Some(branch) = &self.branch else {
            return Some(format!(
                "“{name}” is on a detached HEAD: there is no branch to keep its work on."
            ));
        };
        (self.uncommitted > 0 && !commits).then(|| {
            format!(
                "“{name}” has {} not committed. Commit them first, or tick “Commit them to \
                 {branch}” — they would be lost with the worktree.",
                files(self.uncommitted)
            )
        })
    }

    pub fn title(&self) -> String {
        format!("Archive “{}”?", self.name)
    }

    pub fn detail(&self) -> String {
        let branch = self.branch.as_deref().unwrap_or_default();
        let mut said = format!(
            "Removes its worktree. Its branch {branch} is kept, and the task stays on the \
             board as archived, to restore later."
        );
        if let Some(frees) = &self.frees {
            said += &format!(" {frees}");
        }
        if let Some(command) = &self.command {
            said += &format!(" First “{command}” runs in a tab of it.");
        }
        if self.uncommitted > 0 {
            said += &format!(
                " It has {} not committed: tick the box to commit them to the branch, or \
                 cancel and commit them yourself.",
                files(self.uncommitted)
            );
        }
        said
    }

    /// The box's words. `None`: there is nothing to commit, or nowhere.
    pub fn commit_box(&self) -> Option<String> {
        let branch = self.branch.as_ref().filter(|_| self.uncommitted > 0)?;
        Some(format!("Commit its {} to {branch} first", files(self.uncommitted)))
    }
}

/// What the commit says.
pub fn message(task: Option<&Task>) -> String {
    match task.map(Task::title).filter(|title| !title.is_empty()) {
        Some(title) => {
            format!("Work in progress: {title}\n\nArchived by Overterm; restore the task to go on.")
        }
        None => "Work in progress, archived by Overterm".to_owned(),
    }
}

/// Where its worktree is made again: where it was, or beside it, `shop-2` and on.
pub fn place(before: &Path, is_taken: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    if !is_taken(before) {
        return Some(before.to_owned());
    }
    let name = before.file_name()?;
    let beside = (2..1000).map(|number| {
        let mut name = name.to_owned();
        name.push(format!("-{number}"));
        before.with_file_name(name)
    });
    beside.into_iter().find(|path| !is_taken(path))
}

fn files(count: usize) -> String {
    if count == 1 { "1 file".to_owned() } else { format!("{count} files") }
}
