//! Whether the marks have to say what Argo CD deploys, because no Application
//! here does, and which of the apps they name have no Application.
//!
//! One is said to be missing only where all that could be it was read. What isn't
//! known is said to be that.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use overterm_kube_rows::discovery::{Discovery, Stands};
use overterm_kube_rows::kind::Kind;
use overterm_kube_rows::row::{Id, RowId};

use crate::app::AppKey;
use crate::apps::Apps;

/// What was read of a cluster's Applications: their rows, for summaries are of the
/// first few hundred only.
#[derive(Clone, Copy, Debug)]
pub enum Applications<'a> {
    /// Their first list is still to come.
    Unlisted,
    /// All there are.
    All(&'a [Id<'a>]),
    /// Those of these namespaces, for this person may not list the cluster's.
    In(&'a BTreeSet<String>, &'a [Id<'a>]),
    Refused,
}

/// What the marks are for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Marks {
    /// Nothing: the Applications say it all, or nobody knows yet.
    Nothing,
    /// The apps that have no Application here, and how each stands.
    Beside(BTreeMap<AppKey, Beside>),
    /// All that is said of Argo CD here.
    All(Reason),
}

/// Why no Application here says what Argo CD deploys.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Reason {
    /// The cluster doesn't know the kind: Argo CD runs in another.
    NotServed,
    /// It knows it, and has none.
    None,
    /// The part of the server that would know didn't answer.
    Undiscovered,
    /// This person may read none.
    Refused,
}

/// How an app stands that has no Application of its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Beside {
    /// There is none, where it would be.
    Missing,
    /// This one has the name, in another namespace.
    Maybe(RowId),
    /// Another Argo CD's, perhaps: no Application says which one it is of.
    OtherInstallation,
    /// Where it would be wasn't read. It is counted, and not shown.
    Unread,
}

impl Marks {
    /// `discovery`: `None` while a sign-in is waited for.
    pub fn of(discovery: Option<&Discovery>, applications: Applications, apps: &Apps) -> Self {
        let Some(discovery) = discovery else { return Self::Nothing };
        match discovery.stands(&Kind::new("argoproj.io", "v1alpha1", "applications", true)) {
            Stands::Served(_) => {}
            Stands::Unknown => return Self::All(Reason::Undiscovered),
            Stands::Gone => return Self::All(Reason::NotServed),
        }
        let (read, rows) = match applications {
            Applications::Unlisted => return Self::Nothing,
            Applications::Refused => return Self::All(Reason::Refused),
            Applications::All([]) => return Self::All(Reason::None),
            Applications::All(rows) => (None, rows),
            Applications::In(namespaces, rows) => (Some(namespaces), rows),
        };
        // One that only a chart's label names is likelier a chart's than one whose
        // Application is gone.
        if apps.is_probable() {
            return Self::Nothing;
        }
        let beside = beside(read, rows, apps);
        if beside.is_empty() { Self::Nothing } else { Self::Beside(beside) }
    }

    /// The apps of which only the marks say anything, whose objects are worth
    /// asking for one by one; `None` for every one there is.
    pub fn unsaid(&self) -> Option<BTreeSet<AppKey>> {
        match self {
            Self::Nothing => Some(BTreeSet::new()),
            Self::Beside(beside) => {
                let shown = beside.iter().filter(|(_, how)| **how != Beside::Unread);
                Some(shown.map(|(app, _)| app.clone()).collect())
            }
            Self::All(_) => None,
        }
    }
}

fn beside(read: Option<&BTreeSet<String>>, rows: &[Id], apps: &Apps) -> BTreeMap<AppKey, Beside> {
    let home = home(rows);
    let mut by_name: HashMap<&str, Id> = HashMap::new();
    let mut named = HashSet::new();
    for row in rows {
        by_name.entry(row.name).or_insert(*row);
        named.insert((row.namespace.filter(|_| row.namespace != home), row.name));
    }
    let how = |key: &AppKey| {
        let (namespace, name) = (key.app.namespace.as_deref(), &*key.app.name);
        if named.contains(&(namespace, name)) {
            return None;
        }
        if key.installation.is_some() {
            return Some(Beside::OtherInstallation);
        }
        // A name alone is of Argo CD's own namespace, which nobody here knows.
        let is_read = |read: &BTreeSet<String>| namespace.is_some_and(|it| read.contains(it));
        if !read.is_none_or(is_read) {
            return Some(Beside::Unread);
        }
        Some(by_name.get(name).map_or(Beside::Missing, |&row| Beside::Maybe(row.to_owned())))
    };
    apps.iter().filter_map(|app| Some((app.key.clone(), how(&app.key)?))).collect()
}

/// Argo CD's own namespace, as far as anybody can tell: the one most Applications
/// are in. Their marks have their names alone.
fn home<'a>(rows: &[Id<'a>]) -> Option<&'a str> {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for namespace in rows.iter().filter_map(|row| row.namespace) {
        *counts.entry(namespace).or_default() += 1;
    }
    // Where two are even, `argocd`, and then the first by name.
    let first = |(namespace, count): &(&str, usize)| (Reverse(*count), *namespace != "argocd");
    counts.into_iter().min_by_key(first).map(|(namespace, _)| namespace)
}
