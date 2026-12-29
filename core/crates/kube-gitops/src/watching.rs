//! What a checkout's binding is watched for while nobody looks at the cluster: a pod that
//! begins to fail, a rollout that is stuck. Only what is new is told, each once, and that it
//! is over.

use std::collections::{BTreeMap, BTreeSet};

use overterm_kube_rows::rows::Rows;

use crate::binding::{Binding, workload};
use crate::health::Kind;

/// Of all that a pod fails with, what somebody is told of without having asked.
const REASONS: [&str; 3] = ["CrashLoopBackOff", "OOMKilled", "ImagePullBackOff"];
const LATE: &str = "ProgressDeadlineExceeded";

/// Where one looks for a binding. Checkouts that are bound to the same share it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct At {
    pub context: String,
    pub namespace: String,
    pub selector: Option<String>,
}

impl At {
    pub fn of(binding: &Binding) -> Self {
        let Binding { context, namespace, selector, .. } = binding.clone();
        Self { context, namespace, selector }
    }
}

/// At most so many of these, those first that somebody used last. `open`: each with when that
/// was, a later one a larger number.
pub fn used_last(open: impl IntoIterator<Item = (At, u64)>, most: usize) -> Vec<At> {
    let mut used = BTreeMap::<At, u64>::new();
    for (at, when) in open {
        let last = used.entry(at).or_default();
        *last = when.max(*last);
    }
    let mut all: Vec<_> = used.into_iter().collect();
    all.sort_by_key(|(_, when)| std::cmp::Reverse(*when));
    all.into_iter().take(most).map(|it| it.0).collect()
}

/// Something that fails.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Trouble {
    pub kind: Kind,
    pub name: String,
    pub why: String,
}

impl Trouble {
    /// Whether it is one of what `binding` names; a pod by the name of its workload.
    pub fn is_of(&self, binding: &Binding) -> bool {
        match workload(&self.kind, &self.name) {
            Some(_) => binding.has(&self.kind, &self.name),
            None => binding.may_have_pod(&self.name),
        }
    }

    /// `pod/web-7d9 CrashLoopBackOff — fake-dev · shop`. `context`: as the person calls it.
    pub fn said(&self, context: &str, at: &At) -> String {
        let Self { name, why, .. } = self;
        let what = match self.kind {
            Kind::Deployment => format!("deploy/{name} rollout stuck ({why})"),
            _ => format!("pod/{name} {why}"),
        };
        format!("{what} — {context} · {}", at.namespace)
    }
}

/// What is told of it since the last look.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct News {
    pub began: Vec<Trouble>,
    pub ended: Vec<Trouble>,
}

/// The two lists of one [`At`], as they were heard last.
#[derive(Debug, Default)]
pub struct Watched {
    pods: Seen,
    rollouts: Seen,
}

#[derive(Debug, Default)]
struct Seen {
    /// What failed already as it was looked at first, and what was told once: none of it is
    /// news as long as it is there. `None` before the first look.
    known: Option<BTreeSet<String>>,
    told: BTreeMap<String, String>,
}

impl Seen {
    /// `there`: what goes on being the same trouble.
    fn hears(
        &mut self,
        kind: &Kind,
        failing: &BTreeMap<String, String>,
        there: &BTreeSet<String>,
    ) -> News {
        let Some(known) = &mut self.known else {
            self.known = Some(failing.keys().cloned().collect());
            return News::default();
        };
        known.retain(|it| there.contains(it));
        let of = |name: &String, why: &String| Trouble {
            kind: kind.clone(),
            name: name.clone(),
            why: why.clone(),
        };
        let mut news = News::default();
        for (name, why) in failing {
            if known.insert(name.clone()) {
                self.told.insert(name.clone(), why.clone());
                news.began.push(of(name, why));
            }
        }
        self.told.retain(|name, why| {
            let stays = there.contains(name);
            news.ended.extend((!stays).then(|| of(name, why)));
            stays
        });
        news
    }
}

impl Watched {
    /// The pods as they are. One is told of once, however often it starts again, until it is
    /// gone: a new rollout has new ones.
    pub fn pods(&mut self, rows: &Rows) -> News {
        let (mut failing, mut there) = (BTreeMap::new(), BTreeSet::new());
        for row in rows.iter() {
            let name = row.id().name.to_owned();
            let why = row.pod().and_then(|it| it.failure()).map(|it| it.reason);
            if let Some(why) = why.filter(|it| REASONS.contains(it)) {
                failing.insert(name.clone(), why.to_owned());
            }
            there.insert(name);
        }
        self.pods.hears(&Kind::of("", "Pod"), &failing, &there)
    }

    /// The Deployments, with their conditions. One that goes on is over it, and may be stuck
    /// another time.
    pub fn rollouts(&mut self, rows: &Rows) -> News {
        let is_late = |it: &overterm_kube_rows::row::Row| {
            it.conditions().any(|it| {
                it.kind == "Progressing" && it.status == "False" && it.reason == Some(LATE)
            })
        };
        let late = rows.iter().filter(|it| is_late(it.row()));
        let failing: BTreeMap<_, _> =
            late.map(|it| (it.id().name.to_owned(), LATE.to_owned())).collect();
        let there = failing.keys().cloned().collect();
        self.rollouts.hears(&Kind::Deployment, &failing, &there)
    }

    /// What was told of and isn't over.
    pub fn standing(&self) -> Vec<Trouble> {
        let of = |kind: Kind, seen: &Seen| {
            let told = seen.told.iter();
            told.map(|(name, why)| Trouble {
                kind: kind.clone(),
                name: name.clone(),
                why: why.clone(),
            })
            .collect::<Vec<_>>()
        };
        [of(Kind::of("", "Pod"), &self.pods), of(Kind::Deployment, &self.rollouts)].concat()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(namespace: &str) -> At {
        At { context: "dev".into(), namespace: namespace.into(), selector: None }
    }

    #[test]
    fn those_used_last_are_watched() {
        let open = [(at("a"), 1), (at("b"), 3), (at("c"), 2), (at("a"), 4)];
        assert_eq!(used_last(open.clone(), 2), [at("a"), at("b")]);
        assert_eq!(used_last(open.clone(), 9).len(), 3);
        assert!(used_last(open, 0).is_empty());
    }

    fn hears(seen: &mut Seen, failing: &[&str], there: &[&str]) -> (Vec<String>, Vec<String>) {
        let failing = failing.iter().map(|it| ((*it).into(), "OOMKilled".into())).collect();
        let there = there.iter().map(|it| (*it).into()).collect();
        let News { began, ended } = seen.hears(&Kind::of("", "Pod"), &failing, &there);
        let names = |all: Vec<Trouble>| all.into_iter().map(|it| it.name).collect();
        (names(began), names(ended))
    }

    #[test]
    fn only_what_is_new_is_told_and_once() {
        let mut seen = Seen::default();
        let nothing = || (Vec::new(), Vec::new());
        // It failed before anybody watched.
        assert_eq!(hears(&mut seen, &["old"], &["old", "web"]), nothing());
        assert_eq!(hears(&mut seen, &["old", "web"], &["old", "web"]).0, ["web"]);
        // It starts again, and fails again.
        assert_eq!(hears(&mut seen, &[], &["old", "web"]), nothing());
        assert_eq!(hears(&mut seen, &["old", "web"], &["old", "web"]), nothing());
        // Another has its place.
        assert_eq!(hears(&mut seen, &[], &["next"]).1, ["web"]);
        // One of that name again is another.
        assert_eq!(hears(&mut seen, &["web"], &["web"]).0, ["web"]);
    }

    #[test]
    fn a_binding_hears_only_of_its_own() {
        let of = |workloads: &[&str]| Binding {
            workloads: workloads.iter().map(|it| (*it).to_owned()).collect(),
            ..Default::default()
        };
        let pod =
            Trouble { kind: Kind::of("", "Pod"), name: "web-7d9".into(), why: "OOMKilled".into() };
        let rollout = Trouble { kind: Kind::Deployment, name: "web".into(), why: LATE.into() };
        for it in [&pod, &rollout] {
            assert!(it.is_of(&of(&[])) && it.is_of(&of(&["deploy/web"])));
            assert!(!it.is_of(&of(&["deploy/api"])));
        }
        assert_eq!(pod.said("Dev", &at("shop")), "pod/web-7d9 OOMKilled — Dev · shop");
        let said = "deploy/web rollout stuck (ProgressDeadlineExceeded) — Dev · shop";
        assert_eq!(rollout.said("Dev", &at("shop")), said);
    }
}
