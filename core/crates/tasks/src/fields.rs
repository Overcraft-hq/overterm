//! What New Task says of a branch and of where it begins while they are typed: before
//! anything is made, not after it. Git itself is asked too when the task is
//! ([`making`](crate::making)).

use std::path::{Path, PathBuf};

/// A line under a field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub text: String,
    /// Nothing is made while it stands.
    pub is_problem: bool,
}

impl Note {
    fn problem(text: impl Into<String>) -> Self {
        Self { text: text.into(), is_problem: true }
    }
}

/// Why git wouldn't take `name` for a branch (`git check-ref-format --branch`). None for an
/// empty one, too.
pub fn branch_problem(name: &str) -> Option<String> {
    let name = name.trim();
    let said = |words: &str| Some(words.to_owned());
    if name.is_empty() {
        return None;
    }
    if name.starts_with('-') {
        return said("A branch name can’t start with “-”.");
    }
    if matches!(name, "@" | "HEAD") {
        return Some(format!("“{name}” is git’s own name, not a branch’s."));
    }
    if name.chars().any(|it| it == ' ' || it.is_ascii_control()) {
        return said("No spaces in a branch name — feat/my-change, for one.");
    }
    if let Some(bad) = name.chars().find(|it| "~^:?*[\\".contains(*it)) {
        return Some(format!("A branch name can’t hold “{bad}”."));
    }
    for bad in ["..", "@{"] {
        if name.contains(bad) {
            return Some(format!("A branch name can’t hold “{bad}”."));
        }
    }
    if name.split('/').any(str::is_empty) {
        return said("A “/” only goes between two parts of the name.");
    }
    if name.ends_with('.') {
        return said("A branch name can’t end with “.”.");
    }
    if name.split('/').any(|it| it.starts_with('.')) {
        return said("No part of a branch name can start with “.”.");
    }
    if name.split('/').any(|it| it.ends_with(".lock")) {
        return said("No part of a branch name can end with “.lock”.");
    }
    None
}

/// Under the branch: what is wrong with it, else that it is there already.
pub fn branch_note(name: &str, is_there: bool) -> Option<Note> {
    let name = name.trim();
    if let Some(problem) = branch_problem(name) {
        return Some(Note::problem(problem));
    }
    (is_there && !name.is_empty()).then(|| Note {
        text: format!("{name} exists: it is checked out as it is, and From isn’t used."),
        is_problem: false,
    })
}

/// Under where it begins. `resolves`: whether git knows it, none while that is read.
pub fn base_note(base: &str, resolves: Option<bool>, branch_is_there: bool) -> Option<Note> {
    let base = base.trim();
    if branch_is_there {
        return None;
    }
    if base.starts_with('-') {
        return Some(Note::problem("From names a branch, a tag or a commit — not an option."));
    }
    (resolves == Some(false) && !base.is_empty()).then(|| Note::problem(unknown_base(base)))
}

pub(crate) fn unknown_base(base: &str) -> String {
    format!("No branch, tag or commit is called “{base}” here. Pick one, or fetch first.")
}

/// How far a branch is behind the one it follows, as of the last fetch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Behind {
    /// `origin/main`, say.
    pub upstream: String,
    /// What a fetch would fetch.
    pub remote: String,
    pub count: usize,
}

impl Behind {
    /// None where it isn't behind.
    pub fn note(&self) -> Option<String> {
        let commits = match self.count {
            0 => return None,
            1 => "1 commit".to_owned(),
            count => format!("{count} commits"),
        };
        Some(format!("{commits} behind {}, as of the last fetch.", self.upstream))
    }

    /// What git prints for [`UPSTREAM`]: the branch's upstream and its remote.
    pub(crate) fn upstream(said: &str) -> Option<(String, String)> {
        let (upstream, remote) = said.trim_end_matches(['\n', '\r']).split_once('\0')?;
        let is_one = |it: &str| !it.is_empty() && !it.contains('\0');
        // Never a remote that git would read as an option.
        let is_known = is_one(upstream) && is_one(remote) && !remote.starts_with('-');
        is_known.then(|| (upstream.to_owned(), remote.to_owned()))
    }
}

pub(crate) const UPSTREAM: &str = "--format=%(upstream:short)%00%(upstream:remotename)";

/// Where new worktrees go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Location {
    /// Beside the repository: `shop-wt-feat-cart`.
    #[default]
    Beside,
    /// In it: `shop/.worktrees/feat-cart`.
    Inside,
}

impl Location {
    /// By the word that the settings have for it.
    pub fn named(word: &str) -> Self {
        if word == "inside" { Self::Inside } else { Self::Beside }
    }

    pub fn worktree(self, repository: &Path, branch: &str) -> PathBuf {
        let slug = slug(branch);
        match (self, repository.file_name(), repository.parent()) {
            (Self::Beside, Some(name), Some(parent)) => {
                parent.join(format!("{}-wt-{slug}", name.to_string_lossy()))
            }
            _ => repository.join(INSIDE).join(slug),
        }
    }
}

pub(crate) const INSIDE: &str = ".worktrees";

/// `feat/Cart page` as a folder's name: `feat-cart-page`.
pub fn slug(branch: &str) -> String {
    let mut slug = String::new();
    for letter in branch.chars().flat_map(char::to_lowercase) {
        let is_kept = letter.is_alphanumeric() || matches!(letter, '.' | '_');
        if is_kept {
            slug.push(letter);
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    slug.trim_matches('-').to_owned()
}
