//! Where what was read is kept: as a list's rows, as a page's own, and as the sums that a
//! page draws.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::time::Duration;

use overterm_kube_rows::row::RowId;
use overterm_kube_rows::wire::Now;

use super::{Polls, Sample};
use crate::asked::{Shown, Target};
use crate::history;
use crate::objects;
use crate::ring::{Kept, Key, PodKey, Point, Ring, WorkloadKey};
use crate::samples::{Pod, Taken};
use crate::usage::Usage;

/// Of a workload with more pods only their sum is kept.
const EACH: usize = 50;
/// Of a namespace's workloads those are kept each by itself that use the most CPU.
const OWNERS: usize = 30;

pub(super) fn key_of(id: &RowId) -> PodKey {
    let id = id.as_ref();
    PodKey::new(id.namespace.unwrap_or_default(), id.name)
}

/// A ring, and what goes for everything that is put into it at once.
struct Into<'a> {
    ring: &'a mut Ring,
    /// How far apart such samples come.
    apart: Duration,
    now: Now,
}

impl Into<'_> {
    fn point(&self, taken: Taken, usage: Usage) -> Point {
        // A clock that is far ahead would make everything after it old.
        let is_near = |at: &i64| *at <= self.now.clock.saturating_add(600_000);
        Point { at: taken.at.filter(is_near).unwrap_or(self.now.clock), usage }
    }

    fn take(&mut self, key: &Key, kept: Kept, taken: Taken, usage: Usage) {
        let point = self.point(taken, usage);
        self.ring.take(key, kept, point, self.apart, self.now);
    }

    fn take_sum<'a>(
        &mut self,
        key: &Key,
        kept: Kept,
        members: impl IntoIterator<Item = (&'a str, Taken, Usage)>,
    ) {
        let members: Vec<_> = members
            .into_iter()
            .map(|(name, taken, usage)| (name, self.point(taken, usage)))
            .collect();
        self.ring.take_sum(key, kept, members, self.apart, self.now);
    }

    fn sum(&mut self, key: &Key, pods: &[&Pod]) {
        let members = pods.iter().map(|pod| (pod.id.as_ref().name, pod.taken, pod.usage()));
        self.take_sum(key, Kept::Page, members);
    }

    fn pod(&mut self, pod: &Pod) {
        let key = key_of(&pod.id);
        for (name, usage) in &pod.containers {
            let key = Key::Container(key.clone(), (&**name).into());
            self.take(&key, Kept::Page, pod.taken, *usage);
        }
        self.take(&Key::Pod(key), Kept::Page, pod.taken, pod.usage());
    }

    fn workload(&mut self, of: &WorkloadKey, pods: &[&Pod]) {
        self.sum(&Key::Workload(of.clone()), pods);
        if pods.len() <= EACH {
            for pod in pods {
                self.take(&Key::Pod(key_of(&pod.id)), Kept::Page, pod.taken, pod.usage());
            }
        }
        let mut revisions: BTreeMap<&str, Vec<&Pod>> = BTreeMap::new();
        for pod in pods {
            if let Some(revision) = &pod.revision {
                revisions.entry(revision).or_default().push(pod);
            }
        }
        for (revision, pods) in revisions {
            self.sum(&Key::Revision(of.clone(), revision.into()), &pods);
        }
    }

    /// `owners`: whose each pod is, as far as anybody said it.
    fn namespace(&mut self, name: &str, pods: &[&Pod], owners: &HashMap<&str, &str>) {
        self.sum(&Key::Namespace(name.into()), pods);
        let share = |owner: &str| Key::Share { namespace: name.into(), owner: owner.into() };
        let mut shares: BTreeMap<String, Vec<&Pod>> = BTreeMap::new();
        let mut misnamed = BTreeSet::new();
        for pod in pods {
            let guess = objects::guessed(pod.id.as_ref().name);
            let owner = match owners.get(pod.id.as_ref().name) {
                Some(owner) if **owner != guess => {
                    misnamed.insert(guess);
                    (*owner).to_owned()
                }
                _ => guess,
            };
            shares.entry(owner).or_default().push(pod);
        }
        // What was only guessed before is no other workload.
        for guess in misnamed.iter().filter(|guess| !shares.contains_key(*guess)) {
            self.ring.forget_page(&share(guess));
        }
        let cpu = |pods: &[&Pod]| pods.iter().map(|pod| pod.usage().cpu).sum::<f64>();
        let mut shares: Vec<_> = shares.into_iter().collect();
        shares.sort_by(|(_, a), (_, b)| cpu(b).total_cmp(&cpu(a)));
        for (owner, pods) in shares.into_iter().take(OWNERS) {
            self.sum(&share(&owner), &pods);
        }
    }
}

impl Polls {
    /// Puts what was read of `target` where it is looked for later.
    pub(super) fn keep(&mut self, target: &Target, sample: &Sample, apart: Duration, now: Now) {
        let shown: Vec<Shown> = self.looked_at().cloned().collect();
        let mut into = Into { ring: &mut self.ring, apart, now };
        let mut history = |of: history::Of, numbers| self.history.take(&of, numbers, apart, now);
        match (sample, target) {
            (Sample::Pods(pods), Target::Pod(_)) => {
                pods.values().for_each(|pod| into.pod(pod));
            }
            (Sample::Pods(pods), _) => {
                let pods: Vec<&Pod> = pods.values().collect();
                for shown in shown.iter().filter(|shown| shown.targets().contains(target)) {
                    match shown {
                        Shown::Pods { .. } => {
                            for pod in &pods {
                                let key = Key::Pod(key_of(&pod.id));
                                into.take(&key, Kept::List, pod.taken, pod.usage());
                            }
                        }
                        Shown::Workload { of, .. } => into.workload(of, &pods),
                        Shown::Namespace(name) => {
                            let owned = self.polls.get(&Target::Owned(name.clone()));
                            let owned = owned.and_then(|poll| poll.reading.sample.as_ref());
                            let owners = match owned {
                                Some(Sample::Owned { pods, .. }) => {
                                    pods.iter().map(|pod| (&*pod.name, &*pod.owner)).collect()
                                }
                                _ => HashMap::new(),
                            };
                            into.namespace(name, &pods, &owners);
                        }
                        _ => {}
                    }
                }
                let largest: HashSet<PodKey> = shown
                    .iter()
                    .filter_map(|shown| match shown {
                        Shown::Largest(node) => Some(node),
                        _ => None,
                    })
                    .flat_map(|node| {
                        let poll = self.polls.get(&Target::Placed(node.clone()));
                        super::largest_of(poll)
                    })
                    .collect();
                for pod in pods.iter().filter(|pod| largest.contains(&key_of(&pod.id))) {
                    into.take(&Key::Pod(key_of(&pod.id)), Kept::Page, pod.taken, pod.usage());
                }
            }
            (Sample::Nodes(nodes), Target::Node(_)) => {
                for node in nodes.values() {
                    let key = Key::Node((&*node.name).into());
                    into.take(&key, Kept::Page, node.taken, node.usage);
                }
            }
            (Sample::Nodes(nodes), _) => {
                for node in nodes.values() {
                    let key = Key::Node((&*node.name).into());
                    into.take(&key, Kept::List, node.taken, node.usage);
                }
                let all = nodes.values().map(|node| (&*node.name, node.taken, node.usage));
                into.take_sum(&Key::Cluster, Kept::List, all);
            }
            (Sample::Scaler(scaler), Target::Scaler(of)) => {
                history(history::Of::Scaler(of.clone()), &scaler.numbers());
            }
            (Sample::Replicas(numbers), Target::Replicas { of, .. }) => {
                history(history::Of::Replicas(of.clone()), numbers);
            }
            (Sample::Placed { pods, is_cut }, Target::Placed(node)) => {
                let held = || pods.iter().filter(|pod| pod.holds);
                let mut numbers = vec![("pods".to_owned(), held().count() as f64)];
                if !is_cut {
                    // A part of the sum would look like all of it.
                    let asks: Usage = held().map(|pod| pod.asks).sum();
                    numbers.extend([("cpu".into(), asks.cpu), ("memory".into(), asks.memory)]);
                }
                history(history::Of::Placed(node.clone()), &numbers);
            }
            (Sample::Owned { pods, .. }, Target::Owned(namespace)) => {
                history(history::Of::Phases(namespace.clone()), &objects::phases(pods));
            }
            _ => {}
        }
        self.ring.tidy(now);
    }
}
