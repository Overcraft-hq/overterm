//! How an object is, by its own state alone.

use serde_json::Value;

use super::Health;
use crate::object::{count, each, plural, said, text, whole};
use crate::rollout::{Rollout, State};

pub(super) type Is = (Health, String);

/// What a container that waits for it doesn't get over by itself.
const FAILING: [&str; 7] = [
    "CrashLoopBackOff",
    "ImagePullBackOff",
    "ErrImagePull",
    "CreateContainerConfigError",
    "InvalidImageName",
    "RunContainerError",
    "OOMKilled",
];

pub(super) fn of(kind: &str, object: &Value) -> Is {
    let (spec, status) = (&object["spec"], &object["status"]);
    if !object["metadata"]["deletionTimestamp"].is_null() {
        return (Health::Waiting, "Terminating".into());
    }
    match kind {
        "Pod" => pod(object),
        "Deployment" | "StatefulSet" | "DaemonSet" => {
            let (wanted, ready) = if kind == "DaemonSet" {
                (count(&status["desiredNumberScheduled"]), count(&status["numberReady"]))
            } else {
                (whole(&spec["replicas"]).unwrap_or(1), count(&status["readyReplicas"]))
            };
            let words = format!("{ready}/{wanted} ready");
            match Rollout::of(object, kind).map(|it| it.state) {
                Some(State::Stuck) => (Health::Bad, format!("{words} · rollout stuck")),
                Some(State::Paused) => (Health::Dim, format!("{words} · paused")),
                Some(State::Complete) if wanted == 0 => (Health::Dim, "scaled to 0".into()),
                Some(State::Complete | State::NotTracked) if ready >= wanted => {
                    (Health::Good, words)
                }
                _ => (Health::Waiting, words),
            }
        }
        "ReplicaSet" => match (count(&spec["replicas"]), count(&status["readyReplicas"])) {
            (0, _) => (Health::Dim, "scaled to 0".into()),
            (wanted, ready) => {
                let health = if ready >= wanted { Health::Good } else { Health::Waiting };
                (health, format!("{ready}/{wanted} ready"))
            }
        },
        "Job" => {
            let is = |name: &str| {
                each(&status["conditions"]).find(|it| it["type"] == name && it["status"] == "True")
            };
            if let Some(failed) = is("Failed") {
                let why = text(&failed["reason"]).map(|it| format!(": {it}")).unwrap_or_default();
                return (Health::Bad, format!("Failed{why}"));
            }
            match count(&status["active"]) {
                _ if is("Complete").is_some() => (Health::Good, "Complete".into()),
                active if active > 0 => (Health::Waiting, format!("{active} running")),
                _ => (Health::Dim, String::new()),
            }
        }
        "CronJob" if spec["suspend"] == true => (Health::Dim, "suspended".into()),
        "CronJob" => (Health::Good, said(&spec["schedule"])),
        "Service" => (Health::Dim, text(&spec["type"]).unwrap_or("ClusterIP").into()),
        _ => (Health::Dim, String::new()),
    }
}

/// Its first container that fails or waits says why, else its phase and who is ready.
fn pod(pod: &Value) -> Is {
    let status = &pod["status"];
    let phase = text(&status["phase"]).unwrap_or("Unknown");
    let own = &status["containerStatuses"];
    let all = || each(&status["initContainerStatuses"]).chain(each(own));
    let restarts: i64 = all().map(|it| count(&it["restartCount"])).sum();
    let is = |health, words: &str| {
        let restarts = match restarts {
            1.. => format!(" · {}", plural(restarts as usize, "restart")),
            _ => String::new(),
        };
        (health, format!("{words}{restarts}"))
    };
    match phase {
        "Succeeded" => return (Health::Dim, "Completed".into()),
        "Failed" => return is(Health::Bad, text(&status["reason"]).unwrap_or("Failed")),
        _ => {}
    }
    for container in all() {
        let (waiting, ended) = (&container["state"]["waiting"], &container["state"]["terminated"]);
        if let Some(why) = text(&waiting["reason"]).filter(|it| *it != "PodInitializing") {
            let is_bad = FAILING.contains(&why) || why.ends_with("Error");
            return is(if is_bad { Health::Bad } else { Health::Waiting }, why);
        }
        if count(&ended["exitCode"]) != 0 {
            return is(Health::Bad, text(&ended["reason"]).unwrap_or("Error"));
        }
    }
    let (ready, all) = (each(own).filter(|it| it["ready"] == true).count(), each(own).count());
    match phase {
        "Pending" => (Health::Waiting, "Pending".into()),
        "Running" if ready == all => is(Health::Good, "Running"),
        _ => is(Health::Waiting, &format!("{phase}, {ready}/{all} ready")),
    }
}
