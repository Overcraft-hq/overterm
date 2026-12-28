//! A worktree taken away for good: what there is in it that is nowhere else, for the
//! question, and then `git worktree remove`, which is given `--force` only for what the
//! person was told. Between the two an agent may have written more: it is read again after
//! the yes, and what is new is asked about anew.
//!
//! The branch always stays, and with it all that was committed on it.
//!
//! All of this takes its thread until it is done.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use overterm_git::program::{Git, GitError};
use overterm_git::status::{Kind, porcelain};
use overterm_git::worktree::{self, Worktree};
use overterm_platform::is_deleted;
use overterm_platform::process::Cancel;

use crate::compare::count;

/// So many files, or commits, are named; the others are counted.
const NAMED: usize = 5;

/// A file as it was when it was read: of another length or time it is another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lost {
    /// In the worktree.
    pub path: String,
    was: Option<(u64, Option<SystemTime>)>,
}

/// What would be gone with a worktree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Losses {
    /// The first checkout, from where it is removed.
    pub repository: PathBuf,
    pub worktree: PathBuf,
    /// None: at a commit, on no branch.
    pub branch: Option<String>,
    head: String,
    /// On no branch: commits that no branch, tag or remote has, the last first, a line each.
    pub commits: Vec<String>,
    /// On a branch: how many of its commits no other branch and no remote has. They stay.
    pub only_here: usize,
    /// Changed, and not committed.
    pub changed: Vec<Lost>,
    /// Git doesn't know them.
    pub untracked: Vec<Lost>,
}

/// What came of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Removed {
    Gone,
    /// Nothing was done: there is more to lose by now than the person was told.
    Another(Box<Losses>),
}

/// The repository's worktrees, the first checkout first.
pub fn worktrees(git: &Git, folder: &Path) -> Result<Vec<Worktree>, String> {
    let said = git.run(folder, &["worktree", "list", "--porcelain"], &Cancel::new());
    Ok(worktree::parse(&said.map_err(|it| it.to_string())?.text))
}

/// Git's path as the others are written, with this system's strokes.
pub fn path_of(worktree: &Worktree) -> PathBuf {
    Path::new(&worktree.path).components().collect()
}

impl Losses {
    /// Reads them. An error says why it can't be removed: what can't be read is never taken
    /// for nothing.
    pub fn read(git: &Git, repository: &Path, worktree: &Path) -> Result<Self, String> {
        let shown = worktree.display();
        let all = worktrees(git, repository)
            .map_err(|why| format!("The repository’s worktrees couldn’t be read: {why}"))?;
        let is_it = |it: &&Worktree| is_same(&path_of(it), worktree);
        let Some(listed) = all.iter().find(is_it) else {
            return Err(format!("{shown} isn’t one of the repository’s worktrees any more."));
        };
        let main = path_of(&all[0]);
        if listed.main {
            return Err("The main checkout is never removed: it is the repository.".to_owned());
        }
        if listed.locked {
            return Err(format!(
                "It is locked. “git worktree unlock” lets it go, if that is meant: {shown}"
            ));
        }
        if fs::symlink_metadata(worktree).is_err() {
            return Err(match is_deleted(worktree) {
                true => format!("{shown} was deleted already."),
                false => format!(
                    "{shown} can’t be reached. Its disk may not be connected, and what is on it \
                     isn’t known."
                ),
            });
        }
        let ask = |arguments: &[&str]| {
            let said = git.run(worktree, arguments, &Cancel::new());
            let said = said.and_then(|it| match it.cut {
                true => Err(GitError::Start("it said too much".to_owned())),
                false => Ok(it.text),
            });
            said.map_err(|why| format!("What is in {shown} couldn’t be read: {why}"))
        };
        // Without its own `.git` a folder in the repository is a part of that, and git would
        // tell of the wrong one.
        let top = ask(&["rev-parse", "--show-toplevel"])?;
        if !is_same(Path::new(top.trim_end_matches(['\n', '\r'])), worktree) {
            return Err(format!("{shown} isn’t a checkout any more. Look into it yourself."));
        }
        let head = ask(&["rev-parse", "HEAD"])?.trim().to_owned();
        let status = ["status", "--porcelain=v1", "-z", "--untracked-files=all"];
        let files = porcelain(&ask(&status)?);
        let lost = |it: &overterm_git::status::ChangedFile| {
            let was = fs::symlink_metadata(worktree.join(&it.path)).ok();
            Lost { path: it.path.clone(), was: was.map(|it| (it.len(), it.modified().ok())) }
        };
        let (untracked, changed): (Vec<_>, Vec<_>) =
            files.iter().partition(|it| it.kind == Kind::Untracked);
        let elsewhere = ["--not", "--tags", "--remotes"];
        let (mut commits, mut only_here) = (Vec::new(), 0);
        match &listed.branch {
            None => {
                let mut arguments = vec!["log", "--format=%h %s", "--no-show-signature", "HEAD"];
                arguments.extend(elsewhere);
                arguments.push("--branches");
                commits = ask(&arguments)?.lines().map(str::to_owned).collect();
            }
            Some(branch) => {
                let own = format!("--exclude={branch}");
                let mut arguments = vec!["rev-list", "--count", "HEAD"];
                arguments.extend(elsewhere);
                arguments.extend([own.as_str(), "--branches"]);
                let said = ask(&arguments)?;
                only_here = said.trim().parse().unwrap_or_default();
            }
        }
        Ok(Self {
            repository: main,
            worktree: worktree.to_owned(),
            branch: listed.branch.clone(),
            head,
            commits,
            only_here,
            changed: changed.into_iter().map(lost).collect(),
            untracked: untracked.into_iter().map(lost).collect(),
        })
    }

    pub fn is_empty(&self) -> bool {
        self.commits.is_empty() && self.files() == 0
    }

    /// Those that git would commit, the new ones too.
    pub fn files(&self) -> usize {
        self.changed.len() + self.untracked.len()
    }

    fn name(&self) -> String {
        let folder = || self.worktree.file_name().map(|it| it.to_string_lossy().into_owned());
        self.branch.clone().or_else(folder).unwrap_or_default()
    }

    pub fn title(&self) -> String {
        match self.is_empty() {
            true => format!("Remove worktree “{}”?", self.name()),
            false => format!("Force-remove “{}”?", self.name()),
        }
    }

    /// What the button is called that does it.
    pub fn verb(&self) -> &'static str {
        if self.is_empty() { "Remove" } else { "Force Remove" }
    }

    pub fn detail(&self) -> String {
        let mut said = format!("Deletes {}.", self.worktree.display());
        match (&self.branch, self.only_here) {
            (Some(branch), 0) => said += &format!(" The branch {branch} is kept."),
            (Some(branch), many) => {
                let has = if many == 1 { "is" } else { "are" };
                let commits = count(many, "commit");
                said += &format!(
                    " The branch {branch} is kept, and with it {commits} that {has} on no other \
                     branch and not pushed."
                );
            }
            (None, _) => said += " It is on no branch.",
        }
        if self.is_empty() {
            return said + " What git ignores there goes too.";
        }
        said += "\n\nThis is nowhere else, and is lost:";
        let mut line = |what: String, names: &[&str]| {
            if names.is_empty() {
                return;
            }
            let more = names.len().saturating_sub(NAMED);
            let mut listed = names[..names.len().min(NAMED)].join(", ");
            if more > 0 {
                listed += &format!(" and {more} more");
            }
            said += &format!("\n• {what}: {listed}");
        };
        let commits: Vec<&str> = self.commits.iter().map(String::as_str).collect();
        line(count(commits.len(), "commit"), &commits);
        let files = [
            (&self.changed, "changed and not committed"),
            (&self.untracked, "that git doesn’t know"),
        ];
        for (all, what) in files {
            let names: Vec<&str> = all.iter().map(|it| it.path.as_str()).collect();
            line(format!("{} {what}", count(names.len(), "file")), &names);
        }
        said + "\n\nWhat git ignores there goes too."
    }

    /// Whether whoever agreed to lose `agreed` was told all of this.
    fn is_told_by(&self, agreed: &Self) -> bool {
        let has = |all: &[Lost], some: &[Lost]| some.iter().all(|it| all.contains(it));
        let is_same_head = self.commits.is_empty() || self.head == agreed.head;
        self.branch == agreed.branch
            && is_same_head
            && has(&agreed.changed, &self.changed)
            && has(&agreed.untracked, &self.untracked)
    }
}

/// Takes the worktree away that the person said yes to, reading it once more.
pub fn remove(git: &Git, agreed: &Losses) -> Result<Removed, String> {
    let now = Losses::read(git, &agreed.repository, &agreed.worktree)?;
    if !now.is_told_by(agreed) {
        return Ok(Removed::Another(Box::new(now)));
    }
    let Some(path) = now.worktree.to_str() else {
        return Err("Its folder’s name can’t be handed to git.".to_owned());
    };
    let mut arguments = vec!["worktree", "remove"];
    // Without it git itself refuses what was written since.
    if now.files() > 0 {
        arguments.push("--force");
    }
    arguments.push(path);
    let removed = git.work(&now.repository, &arguments, &Cancel::new());
    removed.map(|_| Removed::Gone).map_err(|why| format!("Git couldn’t remove it: {why}"))
}

/// The same folder, whatever links lead to it.
fn is_same(one: &Path, other: &Path) -> bool {
    let real = |path: &Path| path.canonicalize().ok();
    one == other || real(one).is_some_and(|it| Some(it) == real(other))
}
