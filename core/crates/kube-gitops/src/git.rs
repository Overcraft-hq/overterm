//! What a cluster says, made safe to give to git.
//!
//! A string becomes a [`Commit`], a [`Ref`] or a [`crate::path::Inside`] by being
//! one, and only those are ever arguments here. Paths are taken as they are
//! written, never as git's patterns, and every option is over before anything of
//! the cluster's comes. Nothing here fetches.

use std::collections::HashMap;
use std::fmt;
use std::path::Path;

use crate::checkout::{Checkout, Remote};
use crate::path::Inside;
use crate::repository::Repository;

/// How a commit is called: seven to forty hexadecimal digits, small letters.
/// Whether there is one, git says ([`Commit::verify`]).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Commit(String);

/// `refs/heads/…`, `refs/tags/…` or `refs/remotes/…`, by git's own rules for
/// names and no part of it an option.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Ref(String);

/// A commit's name as git knows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    /// The one it names, in full.
    One(Commit),
    /// It begins several: which one is nobody's guess.
    Several,
    /// This checkout has none, or not fetched it.
    None,
}

/// Before the command: paths are names, whatever is in them.
const AS_WRITTEN: &str = "--literal-pathspecs";
/// What comes after is no option.
const NO_MORE: &str = "--end-of-options";

impl Commit {
    pub fn of(text: &str) -> Option<Self> {
        let text = text.trim();
        let is_one = (7..=40).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_hexdigit());
        is_one.then(|| Self(text.to_ascii_lowercase()))
    }

    /// Asks git which commit it is; [`Found::of`] reads what comes back.
    pub fn verify(&self) -> Vec<String> {
        verify(self)
    }

    /// Seven digits of it, as a person reads one.
    pub fn short(&self) -> &str {
        &self.0[..7]
    }
}

impl fmt::Display for Commit {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Found {
    /// `output` where git was well, `errors` where it wasn't: in English, so it is
    /// run with `LC_ALL=C`.
    pub fn of(is_well: bool, output: &str, errors: &str) -> Self {
        let whole = Commit::of(output).filter(|commit| is_well && commit.0.len() == 40);
        match whole {
            Some(commit) => Self::One(commit),
            None if !is_well && errors.contains("is ambiguous") => Self::Several,
            None => Self::None,
        }
    }
}

impl Ref {
    /// A whole one.
    pub fn of(text: &str) -> Option<Self> {
        let name = ["refs/heads/", "refs/tags/", "refs/remotes/"]
            .into_iter()
            .find_map(|before| text.strip_prefix(before))?;
        is_ref_name(name).then(|| Self(text.into()))
    }

    /// `name` as `remote` has it.
    pub fn of_remote(remote: &str, name: &str) -> Option<Self> {
        let is_one = is_ref_name(remote) && !remote.contains('/') && is_ref_name(name);
        is_one.then(|| Self(format!("refs/remotes/{remote}/{name}")))
    }

    /// Asks git which commit it is at, which is what everything else here goes by;
    /// [`Found::of`] reads what comes back.
    pub fn verify(&self) -> Vec<String> {
        verify(self)
    }
}

impl fmt::Display for Ref {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// `git check-ref-format`'s rules, and no part that begins like an option.
fn is_ref_name(name: &str) -> bool {
    const NEVER: [char; 7] = ['~', '^', ':', '?', '*', '[', '\\'];
    let has_odd =
        name.contains(|c: char| c.is_control() || c.is_whitespace() || NEVER.contains(&c));
    let is_part = |part: &str| {
        !part.is_empty()
            && !part.starts_with(['.', '-'])
            && !part.ends_with(".lock")
            && !part.ends_with('.')
    };
    !has_odd
        && name != "@"
        && !name.contains("..")
        && !name.contains("@{")
        && name.split('/').all(is_part)
}

/// Asks git for how many commits touched `paths` from `from` to `to`. `None`
/// without a path: that would count all of them.
pub fn count(from: &Commit, to: &Commit, paths: &[Inside]) -> Option<Vec<String>> {
    let range = format!("{from}..{to}");
    under(git(["rev-list", "--count", NO_MORE, &range, "--"]), paths)
}

/// `words`, and the paths they are for, each once.
fn under(mut words: Vec<String>, paths: &[Inside]) -> Option<Vec<String>> {
    let paths: std::collections::BTreeSet<&str> = paths.iter().map(Inside::path).collect();
    // The top of the checkout, as git has it: an empty path is none.
    words.extend(paths.iter().map(|path| if path.is_empty() { "." } else { path }.to_owned()));
    (!paths.is_empty()).then_some(words)
}

/// Asks git where `commit` and what is checked out parted.
pub fn merge_base(commit: &Commit) -> Vec<String> {
    git(["merge-base", NO_MORE, &commit.0, "HEAD"])
}

/// Asks git which files under `paths` changed since what is checked out parted
/// from `base`; [`files`] reads what comes back.
pub fn changed(base: &Commit, paths: &[Inside]) -> Option<Vec<String>> {
    let range = format!("{base}...HEAD");
    under(git(["diff", "--name-only", "-z", NO_MORE, &range, "--"]), paths)
}

/// Asks git for the files it has that may be manifests; [`files`] reads what comes
/// back. The patterns are ours, so they are read as such.
pub fn manifests() -> Vec<String> {
    ["ls-files", "-z", "--", "*.yaml", "*.yml"].map(Into::into).into()
}

/// Asks git where its remotes are: what [`checkout`] reads first.
pub fn remotes() -> Vec<String> {
    ["remote", "-v"].map(Into::into).into()
}

/// Asks git which branch each remote begins with.
pub fn heads() -> Vec<String> {
    ["for-each-ref", "--format=%(refname) %(symref)", "refs/remotes/*/HEAD"].map(Into::into).into()
}

/// Asks git which branch is checked out: it isn't well where that is none.
pub fn branch() -> Vec<String> {
    ["symbolic-ref", "--quiet", "--short", "HEAD"].map(Into::into).into()
}

/// Asks git which commit is checked out; [`Found::of`] reads what comes back. There is none
/// before the first one is made.
pub fn head() -> Vec<String> {
    git(["rev-parse", "--verify", NO_MORE, "HEAD^{commit}"])
}

/// Asks git for its branches and tags, and where each is: what moves when somebody fetches.
pub fn refs() -> Vec<String> {
    let format = "--format=%(objectname) %(refname)";
    ["for-each-ref", format, "refs/heads", "refs/remotes", "refs/tags"].map(Into::into).into()
}

/// Asks git for how many commits `from` hasn't, of those that `to` was made from.
pub fn behind(from: &Commit, to: &Commit) -> Vec<String> {
    git(["rev-list", "--count", NO_MORE, &format!("{from}..{to}"), "--"])
}

/// Asks git for how many commits only the one was made from, and how many only the other;
/// [`sides`] reads what comes back.
pub fn apart(one: &Commit, other: &Commit) -> Vec<String> {
    git(["rev-list", "--left-right", "--count", NO_MORE, &format!("{one}...{other}"), "--"])
}

/// What [`apart`] asked for.
pub fn sides(output: &str) -> Option<(usize, usize)> {
    let (one, other) = output.trim().split_once('\t')?;
    Some((one.parse().ok()?, other.parse().ok()?))
}

/// The checkout at `root`, by what [`remotes`], [`heads`] and [`branch`] came to. Of an
/// address only the repository is kept, and not what signs in to it.
pub fn checkout(root: &Path, remotes: &str, heads: &str, branch: Option<&str>) -> Checkout {
    let heads: HashMap<&str, &str> = heads
        .lines()
        .filter_map(|line| {
            let (name, to) = line.split_once(' ')?;
            let name = name.strip_prefix("refs/remotes/")?.strip_suffix("/HEAD")?;
            Some((name, to.strip_prefix("refs/remotes/")?.strip_prefix(name)?.strip_prefix('/')?))
        })
        .collect();
    let remote = |line: &str| {
        let (name, address) = line.strip_suffix(" (fetch)")?.split_once('\t')?;
        Some(Remote {
            name: name.into(),
            repository: Repository::of(address)?,
            default_branch: heads.get(name).map(|it| (*it).to_owned()),
        })
    };
    let branch = branch.map(str::trim).filter(|it| !it.is_empty()).map(Into::into);
    Checkout { root: root.into(), remotes: remotes.lines().filter_map(remote).collect(), branch }
}

/// The names [`changed`] or [`manifests`] asked for.
pub fn files(output: &str) -> impl Iterator<Item = &str> {
    output.split('\0').filter(|name| !name.is_empty())
}

/// Asks git whether `old` is one of those `new` was made from: it is well if so.
pub fn is_ancestor(old: &Commit, new: &Commit) -> Vec<String> {
    git(["merge-base", "--is-ancestor", NO_MORE, &old.0, &new.0])
}

/// Asks git for the last `most` commits from `from` to `to`, a line each.
pub fn log(from: &Commit, to: &Commit, most: usize) -> Vec<String> {
    let range = format!("{from}..{to}");
    let most = most.max(1).to_string();
    git(["log", "--oneline", "--no-decorate", "--no-color", "-n", &most, NO_MORE, &range, "--"])
}

fn verify(name: &impl fmt::Display) -> Vec<String> {
    git(["rev-parse", "--verify", NO_MORE, &format!("{name}^{{commit}}")])
}

fn git<const N: usize>(words: [&str; N]) -> Vec<String> {
    [AS_WRITTEN].into_iter().chain(words).map(Into::into).collect()
}
