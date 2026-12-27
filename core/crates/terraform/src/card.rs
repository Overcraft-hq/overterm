//! A root as the panel's list has it, without the panel: where its state is, on one line, and
//! what a person should know before they run anything there. Whether it is production is said
//! in the words of the question before an apply ([`Judged`]), from one reading of the marks.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::Path;

use crate::backend::{DEFAULT, Identity};
use crate::config::{Address, Locked};
use crate::disk::{LOCK, Root};
use crate::marked::{Badge, Judged};
use crate::said::escaped;
use crate::version::{OpenTofu, Tool, Version};

/// So many providers are named where two lock files differ.
const NAMED: usize = 4;

/// The same root in another worktree of the repository, read by
/// [`Checkout::twin`](crate::disk::Checkout::twin).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Twin {
    /// What the panel calls that worktree.
    pub worktree: String,
    /// The state of the workspace that is selected there.
    pub state: Option<Identity>,
    /// It has a file with the state that this root looks for in its own folder.
    pub has_state: bool,
    /// `None` without a lock file, and where that can't be read.
    pub locked: Option<Vec<Locked>>,
}

/// What is known of a root beside what its own folder says.
#[derive(Clone, Copy, Debug)]
pub struct Beside<'a> {
    /// The root's.
    pub folder: &'a Path,
    pub twins: &'a [Twin],
    /// The program that Overterm would run there.
    pub runs: Tool,
    /// Which one that is, once somebody has asked it.
    pub version: Option<&'a Version>,
    /// Of the workspace that is selected.
    pub judged: &'a Judged,
    /// Those of its other workspaces that have been judged, by name.
    pub others: &'a [(String, Judged)],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub badge: Option<Badge>,
    /// By what it is production, or that it isn't marked: `None` for a person who marks none.
    pub marks: Option<String>,
    /// `s3 · acme/net.tfstate · eu-west-1`.
    pub state: String,
    /// `None` where nobody can say which is selected.
    pub workspace: Option<String>,
    /// All that are known here, by name. Of another backend than a local one that is the
    /// selected one and `default`.
    pub workspaces: Vec<String>,
    /// What holds back most first.
    pub notes: Vec<Note>,
}

/// What a person should know of a root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Note {
    /// Its state is in this worktree's folder, and none is here.
    StateElsewhere(String),
    /// Not even which of its files say where the state is, by name.
    Unread(Vec<String>),
    /// What is selected is no workspace's name.
    OddWorkspace,
    /// The one that is selected isn't production, and these are, or may be.
    OtherWorkspaces(Vec<String>),
    /// He has said that nothing is applied here.
    PlansOnly,
    /// With what does it, terraform or tofu.
    Tofus(OpenTofu, Tool),
    BackendChanged,
    /// Its lock file hasn't got these.
    Unlocked(Vec<String>),
    /// `1.17.1 ≠ required ~> 1.9`.
    Version(String),
    Locks(Vec<Locks>),
    /// Of these worktrees.
    SameState(Vec<String>),
    NotInitialised,
}

/// How much a note should stand out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Weight {
    /// Whoever goes on may destroy something.
    Danger,
    /// Something won't work, or not as it looks.
    Careful,
    Plain,
}

impl Card {
    pub fn of(root: &Root, beside: Beside<'_>) -> Self {
        let Beside { folder, twins, runs, version, judged, others } = beside;
        let (backend, workspace) = (root.backend(), root.workspace.name());
        let mut notes = Vec::new();
        let lacks_state = root.has_local_state == Some(false);
        let elsewhere = twins.iter().find(|twin| lacks_state && twin.has_state);
        notes.extend(elsewhere.map(|twin| Note::StateElsewhere(twin.worktree.clone())));
        let config = &root.config;
        let unread = config.unread.iter().chain(&config.half_read).cloned();
        let unread: Vec<_> = unread.chain(root.unread.iter().map(|it| (*it).to_owned())).collect();
        if !unread.is_empty() {
            notes.push(Note::Unread(unread));
        }
        if workspace.is_none() {
            notes.push(Note::OddWorkspace);
        }
        let badge = judged.badge();
        let marked = others.iter().filter(|(_, other)| badge.is_none() && other.badge().is_some());
        let marked: Vec<_> = marked.map(|(name, _)| name.clone()).collect();
        if !marked.is_empty() {
            notes.push(Note::OtherWorkspaces(marked));
        }
        notes.extend(root.tofu.clone().map(|sign| Note::Tofus(sign, runs)));
        if root.has_changed_since_init() {
            notes.push(Note::BackendChanged);
        }
        if !root.unlocked.is_empty() {
            notes.push(Note::Unlocked(root.unlocked.clone()));
        }
        notes.extend(version.and_then(|it| root.wanted.mismatch(it)).map(Note::Version));
        let here = root.locked.as_deref();
        // One that is there and can't be read isn't missing.
        let is_read = !root.unread.contains(&LOCK);
        let twins_locks = twins.iter().filter(|_| is_read);
        let locks: Vec<_> = twins_locks.filter_map(|twin| Locks::of(here, twin)).collect();
        if !locks.is_empty() {
            notes.push(Note::Locks(locks));
        }
        let own = backend.as_ref().zip(workspace);
        if let Some(own) = own.and_then(|(it, name)| it.identity(name, folder)) {
            let same = twins.iter().filter(|twin| twin.state.as_ref() == Some(&own));
            let same: Vec<_> = same.map(|twin| twin.worktree.clone()).collect();
            if !same.is_empty() {
                notes.push(Note::SameState(same));
            }
        }
        if judged.is_writable == Some(false) {
            notes.push(Note::PlansOnly);
        }
        if root.lacks_init {
            notes.push(Note::NotInitialised);
        }

        let state = match (&backend, workspace) {
            (Some(backend), Some(name)) => backend.summary(name),
            // Another workspace is another place.
            (Some(backend), None) => backend.kind.clone(),
            (None, _) => "where its state is can't be told".to_owned(),
        };
        // Said once: the note says it louder.
        let is_none_yet = lacks_state && elsewhere.is_none();
        let names = root.local_workspaces.iter().map(String::as_str);
        let mut workspaces: Vec<_> =
            names.chain(workspace).chain([DEFAULT]).map(str::to_owned).collect();
        workspaces.sort();
        workspaces.dedup();
        Self {
            badge,
            marks: judged.words(),
            state: state + if is_none_yet { " · no state yet" } else { "" },
            workspace: workspace.map(str::to_owned),
            workspaces,
            notes,
        }
    }
}

impl Note {
    pub fn weight(&self) -> Weight {
        match self {
            Self::StateElsewhere(_) => Weight::Danger,
            Self::Unread(_)
            | Self::OddWorkspace
            | Self::OtherWorkspaces(_)
            | Self::Tofus(..)
            | Self::BackendChanged
            | Self::Unlocked(_)
            | Self::Version(_)
            | Self::Locks(_) => Weight::Careful,
            Self::SameState(_) | Self::PlansOnly | Self::NotInitialised => Weight::Plain,
        }
    }
}

impl fmt::Display for Note {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        let names = |names: &[String]| escaped(&names.join(", ")).into_owned();
        match self {
            Self::StateElsewhere(worktree) => write!(
                out,
                "No state in this worktree: the state is in {}'s checkout. A plan here would \
                 create everything again.",
                escaped(worktree)
            ),
            Self::Unread(files) => write!(
                out,
                "Not all that is said here may be so: {} can't be read, or not all of it.",
                names(files)
            ),
            Self::OddWorkspace => out.write_str(
                "Which workspace is selected can't be told: .terraform/environment has no \
                 workspace's name in it.",
            ),
            Self::OtherWorkspaces(workspaces) => write!(
                out,
                "Another workspace here is production, or may be: {}.",
                names(workspaces)
            ),
            Self::PlansOnly => out.write_str(
                "Overterm only plans here: terraform.roots says that nothing is written.",
            ),
            Self::Tofus(sign, Tool::Terraform) => write!(
                out,
                "OpenTofu root ({sign}). Overterm's runs use terraform, so Plan and Init are off \
                 here: run tofu in a terminal."
            ),
            Self::Tofus(sign, Tool::OpenTofu) => write!(
                out,
                "OpenTofu root ({sign}). Overterm runs tofu here, as Settings ▸ Terraform ▸ \
                 terraform says — untried with tofu."
            ),
            Self::BackendChanged => out.write_str(
                "The backend changed since init: init it in a terminal, with -migrate-state or \
                 -reconfigure as you mean it.",
            ),
            Self::Unlocked(providers) => write!(
                out,
                "Needs init: {} {} in its lock file, and Overterm's Init leaves that as it is: \
                 init it in a terminal.",
                names(providers),
                if providers.len() == 1 { "isn't" } else { "aren't" }
            ),
            Self::Version(mismatch) => out.write_str(mismatch),
            Self::Locks(locks) => {
                let Some((first, others)) = locks.split_first() else { return Ok(()) };
                write!(out, "Lock file: {first}")?;
                match others.len() {
                    0 => Ok(()),
                    1 => out.write_str(" — and 1 other worktree"),
                    more => write!(out, " — and {more} other worktrees"),
                }
            }
            Self::SameState(worktrees) => write!(
                out,
                "Same state as {}: an apply here changes what {} deploys.",
                names(worktrees),
                if worktrees.len() == 1 { "it" } else { "each of them" }
            ),
            Self::NotInitialised => {
                out.write_str("Not initialised here yet: Init… fetches its providers.")
            }
        }
    }
}

/// How a root's lock file differs from the one in another worktree: a plan there is made
/// with other providers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Locks {
    pub worktree: String,
    /// There is none here.
    pub is_missing: bool,
    /// In the order of the providers' addresses.
    pub providers: Vec<LockedTwice>,
}

/// A provider with the version that each of the two has, one of them at least.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LockedTwice {
    pub provider: Address,
    pub here: Option<String>,
    pub there: Option<String>,
}

impl Locks {
    /// `None` where they are alike, or none is there: then `init` never ran there, or git
    /// doesn't keep the file, and neither is this root's fault.
    pub fn of(here: Option<&[Locked]>, twin: &Twin) -> Option<Self> {
        let (own, its) = (versions(here.unwrap_or_default()), versions(twin.locked.as_deref()?));
        let all: BTreeSet<&Address> = own.keys().chain(its.keys()).copied().collect();
        let in_both = all.into_iter().map(|provider| {
            let of = |all: &BTreeMap<_, &str>| all.get(provider).map(|it| (*it).to_owned());
            LockedTwice { provider: provider.clone(), here: of(&own), there: of(&its) }
        });
        let providers: Vec<_> = in_both.filter(|one| one.here != one.there).collect();
        let is_missing = here.is_none();
        let worktree = || twin.worktree.clone();
        (!providers.is_empty()).then(|| Self { worktree: worktree(), is_missing, providers })
    }
}

fn versions(locked: &[Locked]) -> BTreeMap<&Address, &str> {
    locked.iter().filter_map(|one| Some((&one.provider, one.version.as_deref()?))).collect()
}

impl fmt::Display for Locks {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        let worktree = escaped(&self.worktree);
        let named = self.providers.iter().take(NAMED);
        let mut parts: Vec<String> = match self.is_missing {
            true => named.map(|one| one.there_alone()).collect(),
            false => named.map(|one| one.said(&worktree)).collect(),
        };
        if let more @ 1.. = self.providers.len().saturating_sub(NAMED) {
            parts.push(format!("{more} more"));
        }
        match self.is_missing {
            true => write!(out, "no lock file here; {worktree}'s locks {}", parts.join(", ")),
            false => out.write_str(&parts.join("; ")),
        }
    }
}

impl LockedTwice {
    fn there_alone(&self) -> String {
        let there = self.there.as_deref().unwrap_or_default();
        format!("{} {}", short(&self.provider), escaped(there))
    }

    fn said(&self, worktree: &str) -> String {
        let provider = short(&self.provider);
        let (here, there) = (self.here.as_deref().map(escaped), self.there.as_deref().map(escaped));
        match (here, there) {
            (Some(here), Some(there)) => format!("{provider} {here} here, {there} on {worktree}"),
            (None, Some(there)) => format!("{provider} only on {worktree} ({there})"),
            (Some(here), None) => format!("{provider} only here ({here})"),
            (None, None) => provider,
        }
    }
}

/// `aws` for HashiCorp's own, `globex/acme` for another of the public registries', and all of
/// it for one of any other.
fn short(provider: &Address) -> String {
    let is_public = matches!(
        provider.host.as_deref(),
        Some("registry.terraform.io" | "registry.opentofu.org") | None
    );
    match (is_public, &*provider.namespace) {
        (true, "hashicorp" | "opentofu") => provider.kind.clone(),
        (true, namespace) => format!("{namespace}/{}", provider.kind),
        (false, _) => provider.to_string(),
    }
}
