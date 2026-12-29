//! Which version of a workload runs in each of several contexts: the images it is made of,
//! and since when it has those.

use overterm_kube_rows::time;

use crate::object::{Object, Place, each, text};

/// What runs in one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Runs {
    /// Of what runs before the others too, in the template's order.
    pub images: Vec<String>,
    /// Milliseconds since 1970, as near as the object says it.
    pub since: Option<i64>,
}

/// Whether it is of a kind that has a version to say.
pub fn has_one(place: &Place) -> bool {
    let is_workload = ["deployments", "statefulsets", "daemonsets"]
        .into_iter()
        .any(|kind| place.is("apps", kind));
    place.namespace.is_some() && (is_workload || place.is("argoproj.io", "rollouts"))
}

/// `web:1.4.2`; of one that is named by its digest as much of that as tells it.
pub fn short(image: &str) -> String {
    let (name, digest) = image.split_once('@').map_or((image, None), |(a, b)| (a, Some(b)));
    let last = name.rsplit('/').next().unwrap_or(name);
    match digest {
        Some(digest) => {
            let hex = digest.rsplit(':').next().unwrap_or(digest);
            let hex: String = hex.chars().take(12).collect();
            format!("{}@{hex}", last.split(':').next().unwrap_or(last))
        }
        None => last.to_owned(),
    }
}

impl Runs {
    pub fn of(object: &Object) -> Self {
        let json = object.json();
        let pod = &json["spec"]["template"]["spec"];
        let all = each(&pod["initContainers"]).chain(each(&pod["containers"]));
        let images = all.filter_map(|it| text(&it["image"])).map(ToOwned::to_owned).collect();
        Self { images, since: since(object) }
    }

    pub fn said(&self) -> String {
        match &self.images[..] {
            [] => "names no image".into(),
            all => all.iter().map(|it| short(it)).collect::<Vec<_>>().join(", "),
        }
    }

    /// `3h`.
    pub fn age(&self, now: i64) -> Option<String> {
        Some(time::said((now - self.since?).max(0) / 1_000))
    }
}

/// When a Deployment's newest pods were all there; else when somebody last wrote it, else
/// when it was made.
fn since(object: &Object) -> Option<i64> {
    let json = object.json();
    let done = each(&json["status"]["conditions"])
        .find(|it| it["type"] == "Progressing" && it["reason"] == "NewReplicaSetAvailable");
    let done = done.and_then(|it| time::parse(text(&it["lastUpdateTime"])?));
    // Its controller writes of its state all the time.
    let wrote = object.writers.iter().filter(|it| it.part.is_none()).filter_map(|it| it.time);
    let made = || time::parse(text(&json["metadata"]["creationTimestamp"])?);
    done.or_else(|| wrote.max()).or_else(made)
}

#[cfg(test)]
mod tests {
    use overterm_kube_rows::kind::Kind;
    use serde_json::json;

    use super::*;

    #[test]
    fn what_runs_and_since_when() {
        let mut json = json!({
            "metadata": { "name": "web", "creationTimestamp": "2026-01-01T00:00:00Z",
                "managedFields": [
                    { "manager": "helm", "time": "2026-01-02T00:00:00Z", "fieldsV1": {} },
                    { "manager": "kcm", "subresource": "status", "time": "2026-01-09T00:00:00Z",
                        "fieldsV1": {} }] },
            "spec": { "template": { "spec": {
                "initContainers": [{ "image": "acme.dev:5000/tools/migrate:7" }],
                "containers": [{ "image": "acme/web@sha256:0123456789abcdef0123" }, { "x": 1 }]
            } } },
            "status": { "conditions": [{ "type": "Progressing",
                "reason": "NewReplicaSetAvailable", "lastUpdateTime": "2026-01-03T00:00:00Z" }] }
        });
        let of = |json: &serde_json::Value| Runs::of(&Object::of(json.clone()).unwrap());
        let day = |day: &str| time::parse(&format!("2026-01-{day}T00:00:00Z")).unwrap();
        let it = of(&json);
        assert_eq!(it.said(), "migrate:7, web@0123456789ab");
        assert_eq!((it.since, it.age(day("06"))), (Some(day("03")), Some("3d".into())));
        json["status"] = json!({});
        assert_eq!(of(&json).since, Some(day("02")));
        json["metadata"]["managedFields"] = json!(null);
        assert_eq!(of(&json).since, Some(day("01")));
        let bare = of(&json!({ "metadata": { "name": "x" }, "spec": 7 }));
        assert_eq!((bare.said(), bare.since), ("names no image".into(), None));
    }

    #[test]
    fn only_what_is_rolled_out_has_a_version() {
        let of = |group: &str, resource: &str, namespace: Option<&str>| {
            let kind = Kind::new(group, "v1", resource, true);
            has_one(&Place::new(kind, "", namespace, "web"))
        };
        assert!(of("apps", "deployments", Some("shop")));
        assert!(of("argoproj.io", "rollouts", Some("shop")));
        assert!(!of("apps", "replicasets", Some("shop")) && !of("batch", "jobs", Some("shop")));
    }
}
