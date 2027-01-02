//! The lists in which Argo CD's marks are looked for, and how each is read.
//!
//! Rows only, with what is kept of their metadata: the workloads, which make the
//! apps, and what else has a rule of Argo CD's. Never a Secret or a ConfigMap, and
//! never pods or ReplicaSets, of which a cluster has thousands and which carry no
//! mark of their own.
//!
//! Workloads are followed where the marks are all that says what Argo CD deploys.
//! Beside Applications they are listed every five minutes, for then only the few
//! that have none are looked for; and so is always what isn't a workload.

use std::time::Duration;

use overterm_kube_rows::discovery::{Discovery, Stands, Verb};
use overterm_kube_rows::follow::Follow;
use overterm_kube_rows::kind::Kind as Listed;
use overterm_kube_rows::list::List;
use overterm_kube_rows::rows::Limits;
use overterm_kube_rows::scope::{ONE_BY_ONE, Scope};
use overterm_kube_rows::slots::share;

use crate::beside::{Beside, Marks};
use crate::health::Kind;
use crate::marked::Marked;

/// How often a list is read that isn't followed.
const EVERY: Duration = Duration::from_secs(300);
/// What is kept of one that isn't.
const LIMITS: Limits = Limits { rows: 5_000, bytes: 16 * 1024 * 1024 };

/// The kinds, as an API has them. The workloads are first, in the order in which
/// they are followed where there aren't watches for all.
const KINDS: [(Kind, &str); 10] = [
    (Kind::Deployment, "deployments"),
    (Kind::StatefulSet, "statefulsets"),
    (Kind::DaemonSet, "daemonsets"),
    (Kind::Rollout, "rollouts"),
    (Kind::Service, "services"),
    (Kind::Ingress, "ingresses"),
    (Kind::Claim, "persistentvolumeclaims"),
    (Kind::Job, "jobs"),
    (Kind::CronJob, "cronjobs"),
    (Kind::Autoscaler, "horizontalpodautoscalers"),
];

/// One of the lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Looked {
    pub kind: Kind,
    /// What is asked for; `None` where the part of the server that would know
    /// didn't say whether it has the kind.
    pub list: Option<Listed>,
}

/// The lists to read of a cluster that serves this.
pub fn looked_in(discovery: &Discovery) -> Vec<Looked> {
    KINDS.into_iter().filter_map(|(kind, resource)| looked(discovery, kind, resource)).collect()
}

/// How a server has `kind`, if it isn't known to have none that can be listed.
pub(crate) fn looked(discovery: &Discovery, kind: Kind, resource: &str) -> Option<Looked> {
    let list = match discovery.stands(&Listed::new(kind.group(), "", resource, true)) {
        Stands::Gone => return None,
        Stands::Unknown => None,
        Stands::Served(served) if !served.verbs.has(Verb::List) => return None,
        Stands::Served(served) => {
            let mut list = served.kind.clone();
            if kind == Kind::Autoscaler {
                // The first version has no conditions, and a server that has both
                // may name it first.
                list.version = "v2".into();
            }
            Some(list)
        }
    };
    Some(Looked { kind, list })
}

/// How the workloads' lists are read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pace {
    /// Not at all: nobody knows yet whether they are needed.
    #[default]
    Not,
    /// Every five minutes.
    Seldom,
    Followed,
}

/// So many apps without an Application here are more than a few.
const MANY: usize = 100;

impl Pace {
    /// `are_listed`: whether the Applications' own list came, or won't. `marked`:
    /// how many apps the marks make. Once followed they stay so, for they would
    /// be read again from nothing each time an app comes or goes.
    pub fn of(marks: &Marks, are_listed: bool, marked: usize, before: Self) -> Self {
        let shown = match marks {
            Marks::All(_) => return Self::Followed,
            Marks::Nothing if !are_listed => return Self::Not,
            Marks::Nothing => 0,
            Marks::Beside(beside) => beside.values().filter(|how| **how != Beside::Unread).count(),
        };
        if before == Self::Followed || shown > MANY || shown * 2 > marked {
            Self::Followed
        } else {
            Self::Seldom
        }
    }
}

/// How each of `looked` is followed in `scope`: those of the workloads share
/// `watches`. What comes back is in their order, without those of which nobody
/// knows whether they are served. `seed`: any number.
pub fn follow(
    looked: &[Looked],
    scope: &Scope,
    pace: Pace,
    watches: usize,
    seed: u64,
) -> Vec<(Kind, Follow)> {
    let mut lists = Vec::new();
    if pace == Pace::Not {
        return lists;
    }
    let is_followed = |looked: &&Looked| {
        pace == Pace::Followed && looked.kind.may_hide() && looked.list.is_some()
    };
    let mut watches = share(watches, looked.iter().filter(is_followed).count()).into_iter();
    for (at, one) in looked.iter().enumerate() {
        let of = if is_followed(&one) { watches.next().unwrap_or(0) } else { 0 };
        let Some(kind) = one.list.clone() else { continue };
        let list = match of {
            0 => List::within(kind, scope.clone(), LIMITS),
            _ => List::by(kind, scope.clone(), Limits::default(), of),
        };
        let follow = Follow::new(list, seed.wrapping_add(at as u64)).keeping(Marked::keep);
        let follow = if of == 0 { follow.listed_every(EVERY) } else { follow };
        lists.push((one.kind.clone(), follow));
    }
    lists
}

/// Where a list is read that was refused across the cluster: in the namespaces
/// somebody said that they may be read, or else in those that were picked, the
/// first ten of them. `None` where it wasn't refused so, or nobody knows any.
/// Nothing is watched there: so many watches for each kind are too many.
pub fn instead(refused: &Follow, may: &[String], seed: u64) -> Option<Follow> {
    let list = refused.list();
    let is_across = list.parts().any(|part| part.is_none());
    if !is_across || !list.is_refused() {
        return None;
    }
    let picked = || list.scope().names().map(Into::into).collect();
    let names: Vec<String> = if may.is_empty() { picked() } else { may.to_vec() };
    let scope = Scope::of(names);
    let first = Scope::of(scope.names().take(ONE_BY_ONE));
    let list = List::within(list.kind().clone(), first, LIMITS);
    let follow = Follow::new(list, seed).keeping(Marked::keep).listed_every(EVERY);
    (!scope.is_all()).then_some(follow)
}
