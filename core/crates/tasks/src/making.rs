//! A new task's worktree, made: git's part first, then what the setup copies, then the
//! dependencies cloned. What was made before something went wrong stays and is named:
//! nothing here deletes anything.
//!
//! All of it takes its thread until it is done.

use std::fs;
use std::path::{Path, PathBuf};

use overterm_disk::clone::{self, clone};
use overterm_disk::git::Program;
use overterm_disk::system::Computer;
use overterm_git::program::{Git, GitError};
use overterm_git::refs::{branch_arguments, branches};
use overterm_platform::process::Cancel;

use crate::copy::{self, copy};
use crate::fields::{Behind, INSIDE, Location, UPSTREAM, branch_problem, unknown_base};

/// The repository's branches, those worked on last first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Branches {
    pub local: Vec<String>,
    pub remote: Vec<String>,
}

impl Branches {
    pub fn read(git: &Git, repository: &Path) -> Self {
        let arguments = branch_arguments(true);
        let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
        let said = git.run(repository, &arguments, &Cancel::new());
        let (remote, local): (Vec<_>, Vec<_>) = said
            .map(|it| branches(&it.text))
            .unwrap_or_default()
            .into_iter()
            .partition(|it| it.remote);
        let names =
            |all: Vec<overterm_git::refs::Branch>| all.into_iter().map(|it| it.name).collect();
        Self { local: names(local), remote: names(remote) }
    }

    pub fn has(&self, branch: &str) -> bool {
        self.local.iter().any(|it| it == branch.trim())
    }
}

/// The first checkout of the repository that `folder` is in, and the branch it is on: new
/// worktrees are made from there. None in no repository, or one without a checkout.
pub fn main_checkout(git: &Git, folder: &Path) -> Option<(PathBuf, Option<String>)> {
    let said = git.run(folder, &["worktree", "list", "--porcelain"], &Cancel::new()).ok()?;
    let main = overterm_git::worktree::parse(&said.text).into_iter().next()?;
    if main.bare {
        return None;
    }
    Some((PathBuf::from(main.path).components().collect(), main.branch))
}

/// Whether `base` names a commit: a branch, a remote's, a tag, a hash, `HEAD~2`.
pub fn resolves(git: &Git, repository: &Path, base: &str) -> bool {
    let base = base.trim();
    if base.is_empty() || base.starts_with('-') {
        return base.is_empty();
    }
    let commit = format!("{base}^{{commit}}");
    git.run(repository, &["rev-parse", "--verify", "--quiet", &commit], &Cancel::new()).is_ok()
}

/// How far a local branch is behind the one it follows, by what is here: nothing is
/// fetched to find that out.
pub fn behind(git: &Git, repository: &Path, base: &str) -> Option<Behind> {
    let base = base.trim();
    if base.is_empty() || base.starts_with('-') {
        return None;
    }
    let branch = format!("refs/heads/{base}");
    let said = git.run(repository, &["for-each-ref", UPSTREAM, &branch], &Cancel::new()).ok()?;
    let (upstream, remote) = Behind::upstream(&said.text)?;
    let range = format!("{branch}..refs/remotes/{upstream}");
    let said = git.run(repository, &["rev-list", "--count", &range], &Cancel::new()).ok()?;
    Some(Behind { upstream, remote, count: said.text.trim().parse().ok()? })
}

/// Fetches what the branch follows, and nothing else: only because the person asked.
pub fn fetch(git: &Git, repository: &Path, behind: &Behind) -> Result<(), String> {
    let fetched = git.work(repository, &["fetch", "--quiet", "--", &behind.remote], &Cancel::new());
    let failed = |error| format!("Couldn’t fetch {}: {}", behind.remote, why(&error));
    fetched.map(drop).map_err(failed)
}

/// What is to be made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wanted {
    /// The [main checkout](main_checkout).
    pub repository: PathBuf,
    /// A new one, or one that is there and is checked out as it is.
    pub branch: String,
    pub base: String,
    pub location: Location,
    /// The setup's files.
    pub copy: Vec<String>,
    /// The dependencies too.
    pub clones: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Worktree,
    Copy,
    Clone,
}

impl Step {
    pub fn words(self) -> &'static str {
        match self {
            Self::Worktree => "Making the worktree…",
            Self::Copy => "Copying the setup’s files…",
            Self::Clone => "Cloning the dependencies…",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Made {
    pub worktree: PathBuf,
    pub branch: String,
    pub is_new_branch: bool,
    pub copied: copy::Report,
    pub cloned: clone::Report,
}

impl Made {
    /// What didn't come into it, for the person: none where all did. The task goes on.
    pub fn lacks(&self) -> Option<String> {
        let copied = self.copied.skipped.iter();
        let copied = copied.map(|(path, why)| format!("{path} wasn’t copied: {why}."));
        let cloned = self.cloned.refused.iter();
        let cloned = cloned.map(|(path, why)| format!("{path} wasn’t cloned: {why}."));
        let lines: Vec<String> = copied.chain(cloned).collect();
        (!lines.is_empty()).then(|| lines.join("\n"))
    }
}

/// Why there is no worktree, and what there is all the same.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotMade {
    pub why: String,
    /// What this left, each a sentence. Nobody takes it away but the person.
    pub left: Vec<String>,
}

impl NotMade {
    fn before(why: impl Into<String>) -> Self {
        Self { why: why.into(), left: Vec::new() }
    }

    pub fn words(&self) -> String {
        let all: Vec<&str> =
            std::iter::once(&self.why).chain(&self.left).map(String::as_str).collect();
        all.join("\n")
    }
}

/// Where it would go.
struct Room {
    worktree: PathBuf,
    is_new_branch: bool,
}

/// Whether it can be made. Nothing is made by that.
fn room(git: &Git, wanted: &Wanted) -> Result<Room, NotMade> {
    let (repository, branch) = (&*wanted.repository, wanted.branch.trim());
    let ask = |arguments: &[&str]| git.run(repository, arguments, &Cancel::new());
    if branch.is_empty() {
        return Err(NotMade::before("The task has no branch."));
    }
    if let Some(problem) = branch_problem(branch) {
        return Err(NotMade::before(problem));
    }
    // Its rules are its own, whatever we know of them.
    match ask(&["check-ref-format", "--branch", branch]) {
        Err(GitError::Failed { .. }) => {
            return Err(NotMade::before(format!("“{branch}” isn’t a valid branch name.")));
        }
        Err(error) => return Err(NotMade::before(why(&error))),
        // `@{-1}` and the like are another branch's name.
        Ok(said) if said.text.trim() != branch => {
            return Err(NotMade::before(format!("“{branch}” isn’t a valid branch name.")));
        }
        Ok(_) => {}
    }
    let worktree = wanted.location.worktree(repository, branch);
    if worktree.symlink_metadata().is_ok() {
        return Err(NotMade::before(format!("{} already exists.", worktree.display())));
    }
    let named = format!("refs/heads/{branch}");
    let is_new_branch = ask(&["rev-parse", "--verify", "--quiet", &named]).is_err();
    let base = match wanted.base.trim() {
        "" => "HEAD",
        base => base,
    };
    // Before anything is made: git would read one that begins with `-` as an option.
    if is_new_branch && !resolves(git, repository, base) {
        return Err(NotMade::before(unknown_base(base)));
    }
    Ok(Room { worktree, is_new_branch })
}

/// Whether all of these can be made, each on a new branch: one that can't be is said before
/// the first of them is there.
pub fn have_room(git: &Git, all: &[Wanted]) -> Result<(), NotMade> {
    for wanted in all {
        if !room(git, wanted)?.is_new_branch {
            return Err(NotMade::before(format!(
                "A branch {} already exists: Try with… makes new branches. Pick another name.",
                wanted.branch.trim()
            )));
        }
    }
    Ok(())
}

/// The commit that a base names which is another one in each checkout, as `HEAD` is: in the
/// new worktree it would be that one's own. Any other stays as it was typed.
pub fn settled(git: &Git, repository: &Path, base: &str) -> String {
    let base = base.trim();
    let is_here = base.is_empty() || base.contains("HEAD") || base.starts_with('@');
    let asked = if base.is_empty() { "HEAD" } else { base };
    let commit = format!("{asked}^{{commit}}");
    let ask = || {
        let arguments = ["rev-parse", "--verify", "--quiet", &commit];
        let said = git.run(repository, &arguments, &Cancel::new()).ok()?;
        Some(said.text.trim().to_owned())
    };
    let is_option = asked.starts_with('-');
    (is_here && !is_option).then(ask).flatten().unwrap_or_else(|| base.to_owned())
}

/// Makes it, telling each step as it begins. `disk` finds and checks the dependencies.
pub fn make(
    git: &Git,
    disk: Option<&Program>,
    wanted: &Wanted,
    mut begins: impl FnMut(Step),
) -> Result<Made, NotMade> {
    let Room { worktree, is_new_branch } = room(git, wanted)?;
    let (repository, branch) = (&*wanted.repository, wanted.branch.trim());
    let base = match wanted.base.trim() {
        "" => "HEAD",
        base => base,
    };
    let named = format!("refs/heads/{branch}");
    let is_there = || {
        let arguments = ["rev-parse", "--verify", "--quiet", &named];
        git.run(repository, &arguments, &Cancel::new()).is_ok()
    };
    begins(Step::Worktree);
    if wanted.location == Location::Inside {
        exclude(git, repository).map_err(NotMade::before)?;
    }
    let Some(path) = worktree.to_str() else {
        return Err(NotMade::before("Its folder’s name can’t be handed to git."));
    };
    let arguments = match is_new_branch {
        true => vec!["worktree", "add", "-b", branch, path, base],
        false => vec!["worktree", "add", path, branch],
    };
    if let Err(error) = git.work(repository, &arguments, &Cancel::new()) {
        let mut left = Vec::new();
        if is_new_branch && is_there() {
            left.push(format!("The branch {branch} was made, and is still there."));
        }
        if worktree.symlink_metadata().is_ok() {
            left.push(format!("What was made of the worktree is still at {path}."));
        }
        return Err(NotMade { why: why(&error), left });
    }
    let copied = match wanted.copy.is_empty() {
        true => copy::Report::default(),
        false => {
            begins(Step::Copy);
            copy(&wanted.copy, repository, &worktree)
        }
    };
    let cloned = match disk.filter(|_| wanted.clones) {
        None => clone::Report::default(),
        Some(disk) => {
            begins(Step::Clone);
            let ignored = disk.ignored_folders(repository).unwrap_or_default();
            clone(&Computer, disk, &ignored, repository, &worktree)
        }
    };
    Ok(Made { worktree, branch: branch.to_owned(), is_new_branch, copied, cloned })
}

/// The worktrees' folder in the repository is nothing that git tells of: in the person's
/// own exclude file, once, and in no file that is committed.
fn exclude(git: &Git, repository: &Path) -> Result<(), String> {
    let arguments = ["rev-parse", "--git-common-dir"];
    let said = git.run(repository, &arguments, &Cancel::new()).map_err(|it| why(&it))?;
    // `.git` from the main checkout, the whole path from another.
    let info = repository.join(said.text.trim_end_matches(['\n', '\r'])).join("info");
    let file = info.join("exclude");
    let line = format!("{INSIDE}/");
    let failed = |error| format!("{} couldn’t be written: {error}.", file.display());
    let mut text = match fs::read(&file) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(error) => return Err(failed(error)),
    };
    if text.split(|it| *it == b'\n').any(|it| it.trim_ascii() == line.as_bytes()) {
        return Ok(());
    }
    if !text.is_empty() && !text.ends_with(b"\n") {
        text.push(b'\n');
    }
    text.extend_from_slice(format!("# Overterm: New Task's worktrees\n{line}\n").as_bytes());
    fs::create_dir_all(&info).map_err(failed)?;
    fs::write(&file, text).map_err(failed)
}

/// What git itself said, without the command.
fn why(error: &GitError) -> String {
    match error {
        GitError::Failed { stderr, .. } if !stderr.trim().is_empty() => stderr.trim().to_owned(),
        error => error.to_string(),
    }
}
