//! A task put away: its worktree goes, its branch stays, and what wasn't committed is
//! committed only when the person says so. Never as a stash: every worktree of the
//! repository has the same.

use std::path::{Path, PathBuf};

use overterm_git::program::Git;
use overterm_platform::process::Cancel;

use crate::compare::count;
use crate::removing::{Losses, Removed, remove};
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
                count(self.uncommitted, "file")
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
                count(self.uncommitted, "file")
            );
        }
        said
    }

    /// The box's words. `None`: there is nothing to commit, or nowhere.
    pub fn commit_box(&self) -> Option<String> {
        let branch = self.branch.as_ref().filter(|_| self.uncommitted > 0)?;
        Some(format!("Commit its {} to {branch} first", count(self.uncommitted, "file")))
    }
}

/// Commits what isn't committed, if the person said so: with its branch the work stays.
/// The commit that the branch is at then, and whether one was made. On its thread until it
/// is done; whatever goes wrong, nothing is lost by it.
pub fn commit(
    git: &Git,
    repository: &Path,
    worktree: &Path,
    commits: bool,
    message: &str,
) -> Result<(String, bool), String> {
    let work = |arguments: &[&str]| {
        let said = git.work(worktree, arguments, &Cancel::new());
        said.map(|it| it.text.trim().to_owned()).map_err(|it| it.to_string())
    };
    let before = Losses::read(git, repository, worktree)?;
    let name = before.branch.clone().unwrap_or_default();
    let facts = Facts {
        name,
        branch: before.branch.clone(),
        uncommitted: before.files(),
        ..Facts::default()
    };
    if let Some(why) = facts.refusal(commits) {
        return Err(why);
    }
    let is_needed = before.files() > 0;
    if is_needed {
        work(&["add", "-A"])?;
        work(&["commit", "-q", "-m", message])?;
        if Losses::read(git, repository, worktree)?.files() > 0 {
            return Err(
                "Its changes couldn’t all be committed; the worktree was left as it is.".to_owned()
            );
        }
    }
    Ok((work(&["rev-parse", "HEAD"])?, is_needed))
}

/// Takes the worktree of a task away whose work is all on its branch. Whatever else is in it
/// by now keeps it there.
pub fn clear(git: &Git, repository: &Path, worktree: &Path) -> Result<(), String> {
    let losses = Losses::read(git, repository, worktree)?;
    if !losses.is_empty() {
        return Err("Something was written in it meanwhile; it was left as it is.".to_owned());
    }
    match remove(git, &losses)? {
        Removed::Gone => Ok(()),
        Removed::Another(_) => {
            Err("Something was written in it meanwhile; it was left as it is.".to_owned())
        }
    }
}

/// Makes an archived task's worktree again from its branch, where it was or beside that.
pub fn restore(git: &Git, task: &Task) -> Result<PathBuf, String> {
    let (repository, branch) = (&*task.repository, task.branch.as_str());
    let named = format!("refs/heads/{branch}");
    let ask = |arguments: &[&str]| git.run(repository, arguments, &Cancel::new());
    if branch.is_empty() || ask(&["rev-parse", "--verify", "--quiet", &named]).is_err() {
        let repository = repository.file_name().unwrap_or_default().to_string_lossy();
        return Err(format!("Its branch {branch} isn’t in {repository} any more."));
    }
    let place = place(&task.worktree, |it| it.symlink_metadata().is_ok());
    let place = place.ok_or("There is no room for its worktree.")?;
    let path = place.to_str().ok_or("Its folder’s name can’t be handed to git.")?;
    // A branch begins with no `-`; git would read one that does as an option.
    let arguments = ["worktree", "add", "-q", path, branch];
    if branch.starts_with('-') {
        return Err(format!("“{branch}” isn’t a valid branch name."));
    }
    git.work(repository, &arguments, &Cancel::new()).map_err(|it| it.to_string())?;
    Ok(place)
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
