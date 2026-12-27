//! When containers began again.
//!
//! A pod says how often each of its containers did, and how it ended the last time, with the
//! moment. Of the times before that only the count is left, so whoever has read the pods twice
//! knows of those that they were in between.

use std::collections::{BTreeMap, VecDeque};

use overterm_kube_rows::table::Malformed;

use crate::objects::{Container, Ended, by_pod};

/// How many pods of a workload are asked for, and how much of an answer is read.
pub const PODS: usize = 250;
pub const MOST: usize = 16 << 20;

/// How many times are remembered.
const KEPT: usize = 200;

/// A workload's pods, or one pod, and how their containers are.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pods {
    pub containers: BTreeMap<String, Vec<Container>>,
    /// Not all of them were read.
    pub is_cut: bool,
}

/// A container that began again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Restart {
    pub pod: String,
    pub container: String,
    /// It was between these two moments.
    pub after: i64,
    pub before: i64,
    pub times: i64,
    /// How it ended the last of these times, where that says its moment.
    pub ended: Option<Ended>,
}

/// What was read of the pods last, and what became known between two readings.
#[derive(Clone, Debug, Default)]
pub struct Restarts {
    last: Option<(i64, Pods)>,
    seen: VecDeque<Restart>,
}

impl Pods {
    /// Reads a list of pods, or one pod.
    pub fn read(answer: &[u8]) -> Result<Self, Malformed> {
        by_pod(answer, PODS)
    }
}

impl Restarts {
    /// Takes the pods as they were `at` that moment. An older answer that comes late says
    /// nothing.
    pub fn take(&mut self, pods: Pods, at: i64) {
        if let Some((then, old)) = &self.last {
            if at <= *then {
                return;
            }
            for (pod, containers) in &pods.containers {
                // Of one that wasn't there nobody knows since when it counts.
                let Some(old) = old.containers.get(pod) else { continue };
                for now in containers {
                    let Some(was) = old.iter().find(|it| it.name == now.name) else { continue };
                    if now.restarts <= was.restarts {
                        continue;
                    }
                    let ended = |of: &Container| of.ended.as_ref().and_then(|ended| ended.at);
                    let is_new = ended(now).is_some() && ended(now) != ended(was);
                    self.seen.push_back(Restart {
                        pod: pod.clone(),
                        container: now.name.clone(),
                        after: *then,
                        before: at,
                        times: now.restarts.saturating_sub(was.restarts),
                        ended: now.ended.clone().filter(|_| is_new),
                    });
                }
            }
            self.seen.drain(..self.seen.len().saturating_sub(KEPT));
        }
        self.last = Some((at, pods));
    }

    pub fn pods(&self) -> Option<&Pods> {
        self.last.as_ref().map(|(_, pods)| pods)
    }

    /// The oldest first.
    pub fn seen(&self) -> impl Iterator<Item = &Restart> {
        self.seen.iter()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const SECRET: &str = "s3cr3t-sentinel";

    fn pod(name: &str, restarts: i64, ended: Option<&str>) -> serde_json::Value {
        let ended = ended.map(|at| {
            json!({ "terminated": { "reason": "OOMKilled", "exitCode": 137, "finishedAt": at } })
        });
        json!({
            "metadata": { "name": name, "annotations": { "note": SECRET } },
            "spec": { "containers": [
                { "name": "app", "env": [{ "name": "TOKEN", "value": SECRET }] },
            ] },
            "status": { "containerStatuses": [
                { "name": "app", "restartCount": restarts, "lastState": ended },
            ] },
        })
    }

    fn list(pods: &[serde_json::Value]) -> Pods {
        let list = json!({ "metadata": {}, "items": pods });
        Pods::read(list.to_string().as_bytes()).unwrap()
    }

    #[test]
    fn what_is_between_two_readings_is_known_to_have_been_there() {
        let mut restarts = Restarts::default();
        restarts.take(list(&[pod("api-1", 1, None), pod("api-2", 0, None)]), 1_000);
        assert_eq!(restarts.seen().count(), 0);
        let ended = Some("2027-01-15T07:00:00Z");
        let next = [pod("api-1", 4, ended), pod("api-2", 0, None), pod("new", 7, ended)];
        restarts.take(list(&next), 2_000);
        // The same again, and one that was late.
        restarts.take(list(&next), 3_000);
        restarts.take(list(&[pod("api-1", 0, None)]), 2_500);
        let seen: Vec<_> = restarts.seen().collect();
        let [restart] = seen[..] else { panic!("{seen:?}") };
        assert_eq!((&*restart.pod, &*restart.container), ("api-1", "app"));
        assert_eq!((restart.after, restart.before, restart.times), (1_000, 2_000, 3));
        assert_eq!(restart.ended.as_ref().unwrap().at, Some(1_799_996_400_000));
        // Its last end is the one that was known.
        restarts.take(list(&[pod("api-1", 5, ended)]), 4_000);
        assert_eq!(restarts.seen().last().unwrap().ended, None);
        assert!(!format!("{restarts:?}").contains(SECRET));
    }

    #[test]
    fn only_so_many_are_remembered() {
        let mut restarts = Restarts::default();
        for at in 0..300 {
            restarts.take(list(&[pod("api-1", at, None)]), at);
        }
        assert_eq!(restarts.seen().count(), KEPT);
        assert_eq!(restarts.seen().last().unwrap().before, 299);
    }

    #[test]
    fn one_pod_is_read_as_a_list_of_one() {
        let one = Pods::read(pod("api-1", 2, None).to_string().as_bytes()).unwrap();
        assert_eq!(one, list(&[pod("api-1", 2, None)]));
        let cut = json!({ "metadata": { "continue": "more" }, "items": [{ "spec": {} }, 7] });
        let cut = Pods::read(cut.to_string().as_bytes()).unwrap();
        assert!(cut.is_cut && cut.containers.is_empty());
        let many: Vec<_> = (0..300).map(|at| pod(&format!("api-{at}"), 0, None)).collect();
        let many = list(&many);
        assert_eq!((many.containers.len(), many.is_cut), (PODS, true));
        assert!(Pods::read(b"no").is_err());
        assert_eq!(Pods::read(b"{}").unwrap(), Pods::default());
    }
}
