//! One revision of a workload's pods, and what is new in it.

use serde_json::Value;

use super::{Kind, Source, owned, some};
use crate::object::{each, text, time, whole};

const RESTARTED: &str = "kubectl.kubernetes.io/restartedAt";

/// The template of a workload's pods as it was: a Deployment's ReplicaSet has it, a
/// StatefulSet's or DaemonSet's ControllerRevision.
#[derive(Clone, Debug, PartialEq)]
pub struct Revision {
    pub number: i64,
    /// Of what has it.
    pub name: String,
    pub created: Option<i64>,
    /// The numbers it had before: a rollback made it the newest again.
    pub was: Vec<i64>,
    pub images: Vec<Image>,
    /// As the cluster has it: it is shown only by [`compare`](super::compare), which masks.
    pub(super) template: Value,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    pub container: String,
    pub image: String,
}

/// As many paths are looked for.
const PATHS: usize = 12;

impl Revision {
    /// The oldest first.
    pub(super) fn all(source: Source, list: &Value, owner: Option<&str>) -> Vec<Self> {
        let read = |item: &Value| {
            let annotations = &item["metadata"]["annotations"];
            let (number, template) = match source {
                Source::ReplicaSets => {
                    let number = text(&annotations["deployment.kubernetes.io/revision"])
                        .or_else(|| text(&annotations["rollout.argoproj.io/revision"]));
                    (number?.parse().ok()?, &item["spec"]["template"])
                }
                Source::ControllerRevisions => {
                    (whole(&item["revision"])?, &item["data"]["spec"]["template"])
                }
                Source::Writers => return None,
            };
            let was = text(&annotations["deployment.kubernetes.io/revision-history"]);
            let was = was.into_iter().flat_map(|it| it.split(','));
            let template = own(template);
            let spec = &template["spec"];
            let containers = each(&spec["initContainers"]).chain(each(&spec["containers"]));
            let image = |it: &Value| {
                let (container, image) = (text(&it["name"])?, text(&it["image"])?);
                Some(Image { container: container.into(), image: image.into() })
            };
            Some(Self {
                number,
                name: text(&item["metadata"]["name"])?.into(),
                created: time(&item["metadata"]["creationTimestamp"]),
                was: was.filter_map(|it| it.trim().parse().ok()).collect(),
                images: containers.filter_map(image).collect(),
                template,
            })
        };
        let mut all: Vec<_> = owned(list, owner).filter_map(read).collect();
        all.sort_by_key(|it| it.number);
        all
    }

    fn restarted(&self) -> Option<&str> {
        text(&self.template["metadata"]["annotations"][RESTARTED])
    }

    /// What is new since the one before: which it is, its title, and more of it.
    pub(super) fn since(&self, before: Option<&Self>) -> (Kind, String, Option<String>) {
        let number = self.number;
        let images = || match &*self.images {
            [] => "no image".into(),
            images => {
                let said = |it: &Image| format!("{}: {}", it.container, it.image);
                images.iter().map(said).collect::<Vec<_>>().join(" · ")
            }
        };
        if !self.was.is_empty() {
            let was: Vec<_> = self.was.iter().map(|it| format!("revision {it}")).collect();
            let detail = format!("The template of {} again · {}", was.join(", "), images());
            return (Kind::Rollback, format!("Rolled back: revision {number}"), Some(detail));
        }
        let Some(before) = before else {
            return (Kind::Revision, format!("Revision {number}"), Some(images()));
        };
        let image_of = |all: &[Image], container: &str| {
            all.iter().find(|it| it.container == container).map(|it| it.image.clone())
        };
        let mut changed = Vec::new();
        for Image { container, image } in &self.images {
            match image_of(&before.images, container) {
                Some(old) if old == *image => {}
                Some(old) => changed.push(format!("{container}: {old} → {image}")),
                None => changed.push(format!("{container}: {image} (new)")),
            }
        }
        for Image { container, .. } in &before.images {
            if image_of(&self.images, container).is_none() {
                changed.push(format!("{container} removed"));
            }
        }
        let restarted = self.restarted().filter(|it| Some(*it) != before.restarted());
        let mut paths = Vec::new();
        changes(&without_restart(before), &without_restart(self), "", &mut paths);
        if let Some(at) = restarted.filter(|_| paths.is_empty()) {
            let detail = format!("kubectl rollout restart (restartedAt {at})");
            return (Kind::Restart, format!("Restarted: revision {number}"), Some(detail));
        }
        if changed.is_empty() {
            let restarted = if restarted.is_some() { " · restarted" } else { "" };
            let detail = (!paths.is_empty()).then(|| format!("{}{restarted}", some(&paths, 3)));
            return (Kind::Revision, format!("Revision {number}: template changed"), detail);
        }
        paths.retain(|it| !it.ends_with(".image"));
        let images = if changed.len() == 1 { "image" } else { "images" };
        let mut detail = changed.join(" · ");
        if !paths.is_empty() {
            detail = format!("{detail} · also {}", some(&paths, 3));
        }
        (Kind::Revision, format!("Revision {number}: {images} changed"), Some(detail))
    }
}

/// A template without what its controller adds to tell its own apart.
fn own(template: &Value) -> Value {
    let mut template = if template.is_object() { template.clone() } else { serde_json::json!({}) };
    crate::object::strip(&mut template);
    if let Some(all) = template.as_object_mut() {
        all.remove("$patch");
    }
    let Some(Value::Object(metadata)) = template.get_mut("metadata") else { return template };
    metadata.remove("creationTimestamp");
    if let Some(Value::Object(labels)) = metadata.get_mut("labels") {
        for label in ["pod-template-hash", "controller-revision-hash", "rollouts-pod-template-hash"]
        {
            labels.remove(label);
        }
        if labels.is_empty() {
            metadata.remove("labels");
        }
    }
    template
}

fn without_restart(revision: &Revision) -> Value {
    let mut template = revision.template.clone();
    let Some(Value::Object(metadata)) = template.get_mut("metadata") else { return template };
    if let Some(Value::Object(annotations)) = metadata.get_mut("annotations") {
        annotations.remove(RESTARTED);
        if annotations.is_empty() {
            metadata.remove("annotations");
        }
    }
    if metadata.is_empty() {
        template.as_object_mut().and_then(|it| it.remove("metadata"));
    }
    template
}

/// Where two are not the same, `spec.containers[web].env[LOG_LEVEL].value`: names only.
fn changes(a: &Value, b: &Value, path: &str, out: &mut Vec<String>) {
    if a == b || out.len() >= PATHS {
        return;
    }
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            let mut keys: Vec<_> = x.keys().chain(y.keys()).collect();
            keys.sort_unstable();
            keys.dedup();
            for key in keys {
                let path = if path.is_empty() { key.clone() } else { format!("{path}.{key}") };
                changes(&a[key], &b[key], &path, out);
            }
        }
        (Value::Array(x), Value::Array(y))
            if x.iter().chain(y).all(|it| it["name"].is_string()) =>
        {
            let mut names = Vec::new();
            for name in x.iter().chain(y).filter_map(|it| it["name"].as_str()) {
                if !names.contains(&name) {
                    names.push(name);
                }
            }
            let of = |list: &[Value], name: &str| {
                list.iter().find(|it| it["name"] == name).cloned().unwrap_or_default()
            };
            for name in names {
                changes(&of(x, name), &of(y, name), &format!("{path}[{name}]"), out);
            }
        }
        _ => out.push(path.to_owned()),
    }
}
