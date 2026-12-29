//! `k8s_rollout`: how far a workload's rollout is, and those before it.

use overterm_bridge::{Call, ToolError};
use overterm_kube_detail::object::{Object, selector};
use overterm_kube_detail::rollout::{Rollout, State};
use overterm_kube_rows::kind::{Kind, escaped};
use serde_json::Value;

use crate::Agents;
use crate::place::{name, needs};
use crate::reads::find;
use crate::text::{Masker, age, count, each, finished, said, short, time_of, whole};

/// So many revisions are told.
const REVISIONS: usize = 15;

impl Agents {
    pub(crate) fn rollout(&self, call: &Call) -> Result<String, ToolError> {
        const TOOL: &str = "k8s_rollout";
        let place = self.place(call)?;
        let named = needs(call, TOOL, "name", "the workload's name, from k8s_get")?;
        let named = name(named, "an object's")?;
        let namespace = place.needs_namespace(TOOL)?;
        let kind = self.kind(call, &place, TOOL, Some("deployments"))?;
        let is_one = matches!(&*kind.name, "Deployment" | "StatefulSet" | "DaemonSet");
        if &*kind.kind.group != "apps" || !is_one {
            return Err(ToolError::arguments(
                "k8s_rollout is a Deployment's, a StatefulSet's or a DaemonSet's.",
            ));
        }
        let object = place.object(call, &kind, Some(namespace), named)?;
        let json = object.json();
        let mut lines = vec![place.header(Some(&kind.kind))];
        if let Some(rollout) = Rollout::of(json, &kind.name) {
            let what = format!("{}/{named}", kind.name.to_lowercase());
            lines.push(status(&rollout, json, &kind.name, &what));
        }
        let (made, kept) = match &*kind.name {
            "Deployment" => (Some(Kind::new("apps", "v1", "replicasets", true)), "ReplicaSets"),
            _ => {
                let discovery = self.discovery(call, &place).ok();
                let made = discovery.as_deref();
                let made = made.and_then(|it| find(it, "controllerrevisions.apps"));
                (made.map(|it| it.kind.clone()), "ControllerRevisions")
            }
        };
        lines.push(match (made, selector(&json["spec"]["selector"])) {
            (Some(made), Some(picks)) => {
                let path = made.path(Some(namespace));
                let path = format!("{path}?labelSelector={}&limit=100", escaped(&picks));
                match place.items(call, path) {
                    Ok((items, _)) => history(&items, &object, place.now()).unwrap_or_else(|| {
                        format!(
                            "No revisions kept (its {kept} carry none, or the list was refused)."
                        )
                    }),
                    Err(why) => format!("Its history couldn't be read ({kept}): {why}"),
                }
            }
            _ => format!("Its history isn't served here ({kept})."),
        });
        Ok(finished(&Masker::of(json).mask(&lines.join("\n"))))
    }
}

fn status(rollout: &Rollout, object: &Value, kind: &str, what: &str) -> String {
    let stuck = if rollout.state == State::Stuck { " — STUCK" } else { "" };
    let first = format!("Rollout of {what}: {}{stuck}", rollout.words);
    let (spec, status) = (&object["spec"], &object["status"]);
    let of = |key: &str| count(&status[key]);
    if kind == "DaemonSet" {
        return format!(
            "{first}\nPods: {} wanted, {} updated, {} ready, {} available.",
            of("desiredNumberScheduled"),
            of("updatedNumberScheduled"),
            of("numberReady"),
            of("numberAvailable")
        );
    }
    format!(
        "{first}\nReplicas: {} wanted, {} updated, {} ready, {} available.",
        whole(&spec["replicas"]).unwrap_or(1),
        of("updatedReplicas"),
        of("readyReplicas"),
        of("availableReplicas")
    )
}

/// Whether the workload made it.
pub(crate) fn is_owned(item: &Value, object: &Object) -> bool {
    each(&item["metadata"]["ownerReferences"]).any(|owner| {
        match (object.uid(), owner["uid"].as_str()) {
            (Some(uid), Some(theirs)) => theirs == uid,
            _ => owner["kind"] == object.kind() && owner["name"] == object.name(),
        }
    })
}

pub(crate) const REVISION: &str = "deployment.kubernetes.io/revision";

/// Its revisions, the newest first; `None` of none.
fn history(items: &[Value], object: &Object, now: i64) -> Option<String> {
    let json = object.json();
    let is_deployment = object.kind() == "Deployment";
    let current = whole(&json["metadata"]["annotations"][REVISION]);
    let names = [&json["status"]["currentRevision"], &json["status"]["updateRevision"]];
    let mut revisions: Vec<_> = items
        .iter()
        .filter(|it| is_owned(it, object))
        .filter_map(|it| {
            let number = if is_deployment {
                &it["metadata"]["annotations"][REVISION]
            } else {
                &it["revision"]
            };
            Some((whole(number)?, it))
        })
        .collect();
    if revisions.is_empty() {
        return None;
    }
    revisions.sort_by_key(|it| std::cmp::Reverse(it.0));
    let mut lines = vec!["History, newest first:".to_owned()];
    for (number, item) in revisions.iter().take(REVISIONS) {
        let id = &item["metadata"];
        let name = said(&id["name"]).unwrap_or("?");
        let mut line = format!("  revision {number} {name}");
        if Some(*number) == current || names.iter().any(|it| **it == name) {
            line += " (current)";
        }
        let template = if is_deployment {
            &item["spec"]["template"]
        } else {
            &item["data"]["spec"]["template"]
        };
        let images = each(&template["spec"]["containers"]).filter_map(|it| it["image"].as_str());
        let images: Vec<_> = images.collect();
        if !images.is_empty() {
            line = format!("{line}: {}", images.join(", "));
        }
        if is_deployment {
            let ready = count(&item["status"]["readyReplicas"]);
            line = format!("{line}; {ready}/{} ready", count(&item["spec"]["replicas"]));
        }
        if let Some(made) = time_of(&id["creationTimestamp"]) {
            line = format!("{line}; made {} ago", age(made, now));
        }
        if let Some(cause) = said(&id["annotations"]["kubernetes.io/change-cause"]) {
            line = format!("{line}; change-cause: {}", short(cause, 300));
        }
        lines.push(line);
    }
    if revisions.len() > REVISIONS {
        lines.push(format!("  … {} older", revisions.len() - REVISIONS));
    }
    Some(lines.join("\n"))
}
