//! The Job that a CronJob is told to run now, as `kubectl create job --from` makes it.

use overterm_kube_detail::object::Place;
use overterm_kube_rows::kind::Kind;
use serde_json::{Map, Value, json};

use super::Manifest;

pub const INSTANTIATED: &str = "cronjob.kubernetes.io/instantiate";
/// The longest name of a Job whose pods can be found by it.
const LONGEST: usize = 63;
/// What a name may be made of, without what could spell a word.
const LETTERS: &[u8; 27] = b"bcdfghjklmnpqrstvwxz2456789";

/// Its name, and all of it: what the CronJob would make, marked as made by hand and with the
/// CronJob as its owner. What is in it goes back to where it was read, and nowhere else.
///
/// `now`: milliseconds since 1970.
pub fn made(whole: &[u8], from: &Place, now: i64) -> Option<(String, Manifest)> {
    let whole: Value = serde_json::from_slice(whole).ok()?;
    let uid = whole["metadata"]["uid"].as_str()?;
    let template = &whole["spec"]["jobTemplate"];
    let spec = template["spec"].as_object()?;
    let name = name(&from.name, now);
    let mut annotations = Map::from_iter([(INSTANTIATED.to_owned(), json!("manual"))]);
    let own = template["metadata"]["annotations"].as_object();
    annotations.extend(own.cloned().unwrap_or_default());
    let mut metadata = json!({
        "name": name, "annotations": annotations,
        "ownerReferences": [{
            "apiVersion": format!("batch/{}", from.kind.version), "kind": "CronJob",
            "name": from.name, "uid": uid, "controller": true, "blockOwnerDeletion": true,
        }],
    });
    if let Some(namespace) = &from.namespace {
        metadata["namespace"] = namespace.as_str().into();
    }
    if let Some(labels) = template["metadata"]["labels"].as_object() {
        metadata["labels"] = labels.clone().into();
    }
    let job = json!({
        "apiVersion": "batch/v1", "kind": "Job", "metadata": metadata, "spec": spec,
    });
    Some((name, Manifest(job.to_string().into_bytes())))
}

/// The CronJob's, and by when it was asked for: another one is taken in the next tenth of a
/// second, and the same not for two weeks.
fn name(of: &str, now: i64) -> String {
    let mut left = now.unsigned_abs() / 100;
    let mut tail = String::from("-manual-");
    for _ in 0..5 {
        tail.push(char::from(LETTERS[(left % 27) as usize]));
        left /= 27;
    }
    let mut head: String = of.chars().take(LONGEST - tail.len()).collect();
    head.truncate(head.trim_end_matches(['-', '.']).len());
    head + &tail
}

pub fn place(from: &Place, name: &str) -> Place {
    Place::new(Kind::new("batch", "v1", "jobs", true), "Job", from.namespace.as_deref(), name)
}

/// Where Jobs are made.
pub fn path(from: &Place) -> String {
    let whole = place(from, "it").path();
    whole.trim_end_matches("/it").to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nightly(name: &str) -> Place {
        let kind = Kind::new("batch", "v1", "cronjobs", true);
        Place::new(kind, "CronJob", Some("shop"), name)
    }

    #[test]
    fn it_is_what_kubectl_makes() {
        let whole = json!({
            "metadata": { "name": "nightly", "namespace": "shop", "uid": "u-9", "labels": { "of": "the CronJob" } },
            "spec": { "schedule": "0 3 * * *", "jobTemplate": {
                "metadata": { "labels": { "app": "nightly" }, "annotations": { "team": "shop" } },
                "spec": { "backoffLimit": 2, "template": { "spec": { "containers": [{ "name": "run" }] } } },
            } },
        });
        let (name, made) = made(whole.to_string().as_bytes(), &nightly("nightly"), 0).unwrap();
        assert_eq!(name, "nightly-manual-bbbbb");
        let job: Value = serde_json::from_slice(&made.0).unwrap();
        assert_eq!(
            job,
            json!({
                "apiVersion": "batch/v1", "kind": "Job",
                "metadata": {
                    "name": name, "namespace": "shop", "labels": { "app": "nightly" },
                    "annotations": { "cronjob.kubernetes.io/instantiate": "manual", "team": "shop" },
                    "ownerReferences": [{
                        "apiVersion": "batch/v1", "kind": "CronJob", "name": "nightly", "uid": "u-9",
                        "controller": true, "blockOwnerDeletion": true,
                    }],
                },
                "spec": { "backoffLimit": 2, "template": { "spec": { "containers": [{ "name": "run" }] } } },
            })
        );
        assert_eq!(path(&nightly("nightly")), "/apis/batch/v1/namespaces/shop/jobs");
        for no in ["{}", "[]", "{\"metadata\": {\"uid\": \"u\"}, \"spec\": {}}"] {
            assert!(super::made(no.as_bytes(), &nightly("nightly"), 0).is_none(), "{no}");
        }
    }

    #[test]
    fn a_name_is_no_longer_than_a_jobs_may_be() {
        let now = 1_790_000_000_000;
        assert_ne!(name("nightly", now), name("nightly", now + 100));
        let long = format!("{}-{}", "a".repeat(49), "b".repeat(12));
        let made = name(&long, now);
        assert!(made.starts_with(&("a".repeat(49) + "-manual-")), "{made}");
        assert!(name(&"c".repeat(60), now).len() == LONGEST);
    }
}
