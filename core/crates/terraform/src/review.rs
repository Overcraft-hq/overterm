//! A review's side of Terraform: which roots would do something else for what is reviewed,
//! which checkout has the code of its head, and what of the plans made there may go into a
//! pull request's comment. Decisions alone: nothing is read, run or posted here.
//!
//! - **A plan is the review's only at its head.** A checkout at another commit is named, with
//!   why, and nothing is planned there as the review's; a plan of another commit, of files
//!   nobody committed or of a part isn't posted, and that is said.
//! - **A fork's branch is nothing here by its name**: its `main` isn't the person's.
//! - What can't be told is a no.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use crate::config::is_config;
use crate::roots::{Folder, Kind, Read, callers, calls, nearest};
use crate::said::escaped;

/// Why a root is touched.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Why {
    /// Changed files that are its own, by their paths from the top.
    pub files: Vec<String>,
    /// Modules with changed files that it calls, through others too.
    pub modules: BTreeSet<String>,
}

impl std::fmt::Display for Why {
    /// `envs/dev/main.tf`, `2 files`, `through modules/net`.
    fn fmt(&self, out: &mut std::fmt::Formatter) -> std::fmt::Result {
        /// So many modules are named.
        const NAMED: usize = 3;
        let files = match &*self.files {
            [] => None,
            [one] => Some(escaped(one).into_owned()),
            many => Some(format!("{} files", many.len())),
        };
        let modules = (!self.modules.is_empty()).then(|| {
            let named: Vec<&str> = self.modules.iter().take(NAMED).map(|it| named(it)).collect();
            let more = self.modules.len().saturating_sub(NAMED);
            let more = if more > 0 { format!(" +{more}") } else { String::new() };
            format!("through {}{more}", escaped(&named.join(", ")))
        });
        let both: Vec<String> = files.into_iter().chain(modules).collect();
        out.write_str(&both.join(" · "))
    }
}

fn named(path: &str) -> &str {
    if path.is_empty() { "." } else { path }
}

/// The roots among `folders`, [`guess`](crate::roots::guess)'s of `read`, that would do
/// something else for `changed`, paths from the top, a renamed file's old one too: as
/// [`touched`](crate::roots::touched) has them, each with why.
pub fn touched<'c>(
    folders: &[Folder],
    read: &Read,
    changed: impl IntoIterator<Item = &'c str>,
) -> BTreeMap<String, Why> {
    let roots: BTreeSet<&str> =
        folders.iter().filter(|it| it.kind == Kind::Root).map(|it| &*it.path).collect();
    let callers = callers(roots.iter().copied(), &calls(read));
    let modules: BTreeSet<&str> = callers.keys().map(String::as_str).collect();
    let mut touched: BTreeMap<String, Why> = BTreeMap::new();
    for path in changed {
        let folder = path.rsplit_once('/').map_or("", |(folder, _)| folder);
        if let Some(root) = nearest(folder, &roots) {
            touched.entry(root.to_owned()).or_default().files.push(path.to_owned());
        }
        // Every module it is under: one may lie in another's folder.
        let mut above = Some(folder);
        while let Some(module) = above.and_then(|folder| nearest(folder, &modules)) {
            for root in &callers[module] {
                let why = touched.entry((*root).to_owned()).or_default();
                why.modules.insert(module.to_owned());
            }
            above = module.rsplit_once('/').map(|(above, _)| above);
        }
    }
    touched
}

/// Production first, then by path.
pub fn in_order<T>(roots: &mut [T], of: impl Fn(&T) -> (bool, &str)) {
    roots.sort_by(|one, other| {
        let ((one_is, one), (other_is, other)) = (of(one), of(other));
        other_is.cmp(&one_is).then_with(|| one.cmp(other))
    });
}

/// Whether a plan of the folder reads a file of this name without being told to, or may be
/// told to: one that nobody has committed is no part of any commit's plan.
pub fn is_planned(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    is_config(name) || name.ends_with(".tfvars") || name.ends_with(".tfvars.json")
}

// Where its head is.

/// A checkout of the repository.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tree {
    pub folder: PathBuf,
    pub branch: Option<String>,
    pub commit: Option<String>,
}

impl Tree {
    /// `feature-x @ 3f2a91c`, or its folder's name where git says neither.
    pub fn name(&self) -> String {
        let commit = self.commit.as_deref().map(short);
        match (&self.branch, commit) {
            (Some(branch), Some(commit)) => format!("{} @ {commit}", escaped(branch)),
            (Some(branch), None) => escaped(branch).into_owned(),
            (None, Some(commit)) => commit.to_owned(),
            (None, None) => {
                let name = self.folder.file_name().unwrap_or_default().to_string_lossy();
                escaped(&name).into_owned()
            }
        }
    }
}

/// What a review's head is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wanted {
    /// The checkout that is reviewed, as it is: its branch, with what isn't committed.
    Here,
    /// A name of this repository's and, where git knows it, its commit; or a commit alone.
    Ref { name: Option<String>, commit: Option<String> },
    /// By what `gh` says of it. `is_a_forks` where the branch is of another repository, or
    /// nobody has said that it isn't.
    PullRequest { branch: String, commit: Option<String>, is_a_forks: bool },
}

impl Wanted {
    /// Of a range's end, or a commit: `name` as it was asked for, `resolved` the commit that
    /// git says it is.
    pub fn of(name: &str, resolved: Option<String>) -> Self {
        if is_commit(name) {
            return Self::Ref { name: None, commit: Some(resolved.unwrap_or(name.to_owned())) };
        }
        Self::Ref { name: Some(name.to_owned()), commit: resolved }
    }

    /// The commit that a plan of it has to be of. `None` where it is what is there.
    pub fn commit(&self) -> Option<&str> {
        match self {
            Self::Here => None,
            Self::Ref { commit, .. } | Self::PullRequest { commit, .. } => commit.as_deref(),
        }
    }
}

/// The checkout that a review's head is in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Head {
    pub tree: Tree,
    /// Why it isn't what is reviewed: nothing is planned or posted there.
    pub behind: Option<String>,
}

pub fn is_commit(name: &str) -> bool {
    (7..=64).contains(&name.len()) && name.bytes().all(|it| it.is_ascii_hexdigit())
}

/// Whether both name one commit, either cut short.
pub fn is_same_commit(one: &str, other: &str) -> bool {
    let least = one.len().min(other.len());
    is_commit(one)
        && is_commit(other)
        && one.as_bytes()[..least].eq_ignore_ascii_case(&other.as_bytes()[..least])
}

pub fn short(commit: &str) -> &str {
    commit.get(..7).unwrap_or(commit)
}

/// Which checkout has the head, `own` being the one that is reviewed: one at its commit, on
/// its branch if there is one; else one on the branch at another commit, which is said.
/// `None`: none has it.
pub fn head(wanted: &Wanted, own: &Tree, others: &[Tree]) -> Option<Head> {
    let is = |tree: &Tree| Head { tree: tree.clone(), behind: None };
    let (branch, commit) = match wanted {
        Wanted::Here => return Some(is(own)),
        Wanted::Ref { name, commit } => (name.as_deref(), commit.as_deref()),
        // Its branch says something only beside its commit.
        Wanted::PullRequest { commit: None, .. } => return None,
        Wanted::PullRequest { branch, commit, is_a_forks } => {
            ((!is_a_forks).then_some(&**branch), commit.as_deref())
        }
    };
    let all = || std::iter::once(own).chain(others.iter().filter(|it| it.folder != own.folder));
    let is_on = |tree: &&Tree| branch.is_some() && tree.branch.as_deref() == branch;
    if let Some(commit) = commit {
        let is_at =
            |tree: &&Tree| tree.commit.as_deref().is_some_and(|it| is_same_commit(it, commit));
        let at = all().filter(is_at).find(is_on).or_else(|| all().find(is_at));
        if let Some(at) = at {
            return Some(is(at));
        }
    }
    let tree = all().find(is_on)?;
    let here = tree.commit.as_deref().map_or("another commit", short);
    let reviewed = commit.map_or("commit", short);
    let behind = format!(
        "{} is at {here} in {}, not at the reviewed {reviewed}: bring it there, then reload. \
         Until then nothing is planned or posted.",
        escaped(branch.unwrap_or_default()),
        escaped(&tree.folder.to_string_lossy()),
    );
    Some(Head { tree: tree.clone(), behind: Some(behind) })
}

// Posting.

/// The last plan of a root in the head's checkout.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub root: String,
    /// [`summary`](crate::agent::summary)'s: masked as for an agent.
    pub summary: String,
    /// The checkout's commit as it was planned. `None` where nobody has looked.
    pub commit: Option<String>,
    /// All was committed then, and the files are the same still.
    pub is_clean: bool,
    /// What it is a plan of, where that isn't the whole root: `a destroy plan`.
    pub part: Option<&'static str>,
    /// Its changes were made: nothing is left to say of it.
    pub was_applied: bool,
    /// `5 min ago`.
    pub age: String,
    /// Why applying may do something else by now.
    pub stale: Option<String>,
}

/// A plan as the comment has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Posted {
    pub summary: String,
    /// `feature-x @ 3f2a91c`.
    pub planned: String,
    pub age: String,
    pub stale: Option<String>,
}

/// Those of `candidates` that a comment on a pull request may have, `head` being its commit:
/// whole plans of exactly that code. And of each of the others why not.
pub fn postable(
    candidates: Vec<Candidate>,
    head: &str,
    branch: &str,
) -> (Vec<Posted>, Vec<String>) {
    let (mut plans, mut left) = (Vec::new(), Vec::new());
    for one in candidates {
        let why = match &one.commit {
            _ if one.was_applied => {
                Some("its plan was applied. Plan it again for what is left to change".to_owned())
            }
            None => Some(
                "which commit it was planned at isn’t known. Plan it from this review".to_owned(),
            ),
            Some(commit) if !is_same_commit(commit, head) => Some(format!(
                "it was planned at {}, not at the pull request’s head {}. Plan it again",
                short(commit),
                short(head)
            )),
            Some(_) if !one.is_clean => Some(
                "it was planned with files that aren’t as they were committed, or they have \
                 changed since. Plan it again"
                    .to_owned(),
            ),
            Some(_) => one.part.map(|part| format!("it is {part}, not one of the whole root")),
        };
        match why {
            Some(why) => left.push(format!("{}: {why}.", escaped(named(&one.root)))),
            None => plans.push(Posted {
                summary: one.summary,
                planned: format!("{branch} @ {}", short(head)),
                age: one.age,
                stale: one.stale,
            }),
        }
    }
    (plans, left)
}

/// GitHub takes 65,536 characters in a comment.
pub const LONGEST: usize = 60_000;

/// Over the plans.
const TITLE: &str = "**Terraform plans** (from Overterm; values Terraform marks sensitive, and \
                     what looks like a secret, masked)";

/// The comment: each plan's summary in a fence longer than any run of backticks in it, so that
/// no address ends it and no mention in it reaches anybody. Cut to GitHub's size, which is
/// said; the first plan is cut rather than left out.
pub fn comment(plans: &[Posted]) -> String {
    /// For what is said of the plans that had no room.
    const MARGIN: usize = 200;
    let room = LONGEST - MARGIN;
    let mut comment = TITLE.to_owned();
    let mut used = length(&comment);
    for (at, plan) in plans.iter().enumerate() {
        let block = block(plan, &plan.summary);
        let block = match used + length(&block) <= room {
            true => block,
            false if at > 0 => {
                let left = plans.len() - at;
                let s = if left == 1 { "" } else { "s" };
                let left = format!(
                    "\n\n… {left} more plan{s} not posted: the comment is at GitHub’s size."
                );
                comment.push_str(&left);
                break;
            }
            false => cut(plan, room - used),
        };
        used += length(&block);
        comment.push_str(&block);
    }
    comment
}

fn length(text: &str) -> usize {
    text.chars().count()
}

fn block(plan: &Posted, summary: &str) -> String {
    let stale = plan.stale.as_ref().map(|it| format!(" · stale: {it}")).unwrap_or_default();
    let head = format!("Planned {} at {}{stale}", plan.age, plan.planned);
    let fence = "`".repeat(longest_run(summary).max(2) + 1);
    format!("\n\n{}\n\n{fence}text\n{summary}\n{fence}", inline(&head))
}

/// Its first lines, as many as `room` has, and how many there are more.
fn cut(plan: &Posted, room: usize) -> String {
    /// For what is said in their place.
    const SAID: usize = 120;
    let lines: Vec<&str> = plan.summary.split('\n').collect();
    let mut left = room.saturating_sub(length(&block(plan, "")) + SAID);
    let mut kept = 0;
    for line in &lines {
        let long = length(line) + 1;
        if long > left {
            break;
        }
        (left, kept) = (left - long, kept + 1);
    }
    loop {
        let more = lines.len() - kept;
        let s = if more == 1 { "" } else { "s" };
        let mut summary = lines[..kept].join("\n");
        summary
            .push_str(&format!("\n… cut: {more} more line{s} of this plan than a comment holds"));
        let block = block(plan, &summary);
        // A long fence takes room too.
        if kept == 0 || length(&block) <= room {
            return block;
        }
        kept -= 1;
    }
}

fn longest_run(text: &str) -> usize {
    text.split(|it| it != '`').map(str::len).max().unwrap_or_default()
}

/// One line outside a fence with nothing in it that GitHub acts on: no mention, no reference,
/// no markup.
fn inline(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    // Before what is put in below, which isn't seen either.
    for letter in escaped(text).chars() {
        match letter {
            '@' | '#' => out.extend([letter, '\u{200B}']),
            '`' | '*' | '_' | '[' | ']' | '<' | '>' | '|' | '~' | '\\' => {
                out.extend(['\\', letter]);
            }
            _ => out.push(letter),
        }
    }
    out
}
