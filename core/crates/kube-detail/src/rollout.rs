//! How far a rollout is, read as `kubectl rollout status` reads it and in its words, without
//! the dots at their end.

use serde_json::Value;

use crate::object::{count, name, whole};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Complete,
    Progressing,
    /// The controller hasn't seen the newest spec.
    WaitingForSpec,
    /// It went over its deadline, which `kubectl` ends with an error for.
    Stuck,
    /// It goes on once somebody resumes it. `kubectl` would wait.
    Paused,
    /// `kubectl` has no status for this strategy.
    NotTracked,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rollout {
    pub state: State,
    pub words: String,
}

fn is(state: State, words: impl Into<String>) -> Rollout {
    Rollout { state, words: words.into() }
}

const NOT_TRACKED: &str = "rollout status is only available for the RollingUpdate strategy";

impl Rollout {
    /// Of a Deployment, a StatefulSet or a DaemonSet; `None` for any other `kind`.
    pub fn of(object: &Value, kind: &str) -> Option<Self> {
        match kind {
            "Deployment" => Some(deployment(object)),
            "StatefulSet" => Some(stateful_set(object)),
            "DaemonSet" => Some(daemon_set(object)),
            _ => None,
        }
    }
}

fn is_rolling(object: &Value) -> bool {
    object["spec"]["updateStrategy"]["type"].as_str().is_none_or(|it| it == "RollingUpdate")
}

fn is_unseen(object: &Value) -> bool {
    count(&object["metadata"]["generation"]) > count(&object["status"]["observedGeneration"])
}

fn deployment(object: &Value) -> Rollout {
    let (name, spec, status) = (name(object), &object["spec"], &object["status"]);
    if is_unseen(object) {
        return is(State::WaitingForSpec, "Waiting for deployment spec update to be observed");
    }
    // The first Progressing condition, as `kubectl` finds it.
    let conditions = status["conditions"].as_array();
    let progressing = conditions.into_iter().flatten().find(|it| it["type"] == "Progressing");
    let is_late = progressing.is_some_and(|it| it["reason"] == "ProgressDeadlineExceeded");
    if is_late {
        let words = format!("deployment \"{name}\" exceeded its progress deadline");
        return is(State::Stuck, words);
    }
    if spec["paused"] == true {
        let words =
            format!("deployment \"{name}\" is paused: its rollout goes on once it is resumed");
        return is(State::Paused, words);
    }
    let updated = count(&status["updatedReplicas"]);
    let (all, available) = (count(&status["replicas"]), count(&status["availableReplicas"]));
    let still = match whole(&spec["replicas"]) {
        Some(wanted) if updated < wanted => {
            format!("{updated} out of {wanted} new replicas have been updated")
        }
        _ if all > updated => format!("{} old replicas are pending termination", all - updated),
        _ if available < updated => {
            format!("{available} of {updated} updated replicas are available")
        }
        _ => {
            let words = format!("deployment \"{name}\" successfully rolled out");
            return is(State::Complete, words);
        }
    };
    is(State::Progressing, format!("Waiting for deployment \"{name}\" rollout to finish: {still}"))
}

fn stateful_set(object: &Value) -> Rollout {
    let (spec, status) = (&object["spec"], &object["status"]);
    if !is_rolling(object) {
        return is(State::NotTracked, NOT_TRACKED);
    }
    if count(&status["observedGeneration"]) == 0 || is_unseen(object) {
        return is(State::WaitingForSpec, "Waiting for statefulset spec update to be observed");
    }
    let (wanted, ready) = (whole(&spec["replicas"]), count(&status["readyReplicas"]));
    if let Some(wanted) = wanted.filter(|wanted| ready < *wanted) {
        return is(State::Progressing, format!("Waiting for {} pods to be ready", wanted - ready));
    }
    let updated = count(&status["updatedReplicas"]);
    let partition = count(&spec["updateStrategy"]["rollingUpdate"]["partition"]);
    if partition > 0 {
        let wanted = wanted.map(|wanted| wanted.saturating_sub(partition));
        return match wanted.filter(|wanted| updated < *wanted) {
            Some(wanted) => is(
                State::Progressing,
                format!(
                    "Waiting for partitioned roll out to finish: \
                     {updated} out of {wanted} new pods have been updated"
                ),
            ),
            None => is(
                State::Complete,
                format!("partitioned roll out complete: {updated} new pods have been updated"),
            ),
        };
    }
    let revision = |key: &str| status[key].as_str().unwrap_or("").to_owned();
    let (next, current) = (revision("updateRevision"), revision("currentRevision"));
    if next != current {
        let words = "waiting for statefulset rolling update to complete";
        return is(State::Progressing, format!("{words} {updated} pods at revision {next}"));
    }
    let count = count(&status["currentReplicas"]);
    let words = format!("statefulset rolling update complete {count} pods at revision {current}");
    is(State::Complete, words)
}

fn daemon_set(object: &Value) -> Rollout {
    let (name, status) = (name(object), &object["status"]);
    if !is_rolling(object) {
        return is(State::NotTracked, NOT_TRACKED);
    }
    if is_unseen(object) {
        return is(State::WaitingForSpec, "Waiting for daemon set spec update to be observed");
    }
    let wanted = count(&status["desiredNumberScheduled"]);
    let updated = count(&status["updatedNumberScheduled"]);
    let available = count(&status["numberAvailable"]);
    let still = match () {
        () if updated < wanted => format!("{updated} out of {wanted} new pods have been updated"),
        () if available < wanted => format!("{available} of {wanted} updated pods are available"),
        () => return is(State::Complete, format!("daemon set \"{name}\" successfully rolled out")),
    };
    is(State::Progressing, format!("Waiting for daemon set \"{name}\" rollout to finish: {still}"))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn web(spec: &Value, status: &Value) -> Rollout {
        let metadata = json!({ "name": "web", "generation": 3 });
        let mut status = status.clone();
        status["observedGeneration"] = 3.into();
        let object = json!({ "metadata": metadata, "spec": spec, "status": status });
        Rollout::of(&object, "Deployment").unwrap()
    }

    #[test]
    fn a_deployment_in_kubectls_words() {
        let wanted = json!({ "replicas": 3 });
        let status = |all: i64, updated: i64, available: i64| json!({ "replicas": all, "updatedReplicas": updated, "availableReplicas": available });
        let begins = "Waiting for deployment \"web\" rollout to finish: ";
        for (status, words) in [
            (status(4, 1, 3), "1 out of 3 new replicas have been updated"),
            (status(4, 3, 3), "1 old replicas are pending termination"),
            (status(3, 3, 2), "2 of 3 updated replicas are available"),
        ] {
            let rollout = web(&wanted, &status);
            assert_eq!(rollout, is(State::Progressing, format!("{begins}{words}")));
        }
        let done = web(&wanted, &status(3, 3, 3));
        assert_eq!(done, is(State::Complete, "deployment \"web\" successfully rolled out"));
        let paused = json!({ "replicas": 3, "paused": true });
        assert_eq!(web(&paused, &status(3, 3, 3)).state, State::Paused);
        let late = json!({ "type": "Progressing", "reason": "ProgressDeadlineExceeded" });
        assert_eq!(web(&wanted, &json!({ "conditions": [late] })).state, State::Stuck);
        let going = json!({ "type": "Progressing", "reason": "ReplicaSetUpdated" });
        let first = web(&wanted, &json!({ "conditions": [going, late] }));
        assert_eq!(first.state, State::Progressing, "the first Progressing condition says");
    }

    #[test]
    fn what_the_controller_hasnt_seen_is_waited_for() {
        let object =
            json!({ "metadata": { "generation": 2 }, "status": { "observedGeneration": 1 } });
        for kind in ["Deployment", "StatefulSet", "DaemonSet"] {
            assert_eq!(Rollout::of(&object, kind).unwrap().state, State::WaitingForSpec, "{kind}");
        }
        assert_eq!(Rollout::of(&object, "Pod"), None);
    }

    #[test]
    fn the_sets() {
        let set = json!({
            "metadata": { "name": "db", "generation": 1 },
            "spec": { "replicas": 3, "updateStrategy": { "rollingUpdate": { "partition": 1 } } },
            "status": { "observedGeneration": 1, "readyReplicas": 3, "updatedReplicas": 1 },
        });
        let words = "Waiting for partitioned roll out to finish: \
                     1 out of 2 new pods have been updated";
        assert_eq!(Rollout::of(&set, "StatefulSet"), Some(is(State::Progressing, words)));
        let by_hand = json!({ "spec": { "updateStrategy": { "type": "OnDelete" } } });
        for kind in ["StatefulSet", "DaemonSet"] {
            assert_eq!(Rollout::of(&by_hand, kind).unwrap().state, State::NotTracked);
        }
        let logs = json!({ "metadata": { "name": "logs" }, "status": {
            "desiredNumberScheduled": 2, "updatedNumberScheduled": 2, "numberAvailable": 1 } });
        let words = "Waiting for daemon set \"logs\" rollout to finish: \
                     1 of 2 updated pods are available";
        assert_eq!(Rollout::of(&logs, "DaemonSet"), Some(is(State::Progressing, words)));
    }
}
