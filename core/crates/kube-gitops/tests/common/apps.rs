//! Objects that carry Argo CD's marks, as they are read, and the apps they make.

use overterm_kube_gitops::app::{AppKey, Member, MemberKey};
use overterm_kube_gitops::apps::Apps;
use overterm_kube_gitops::health::{Finding, Health, Kind};
use overterm_kube_gitops::marked::Marked;
use overterm_kube_gitops::tracking::{Identity, Instance};
use serde_json::value::to_raw_value;
use serde_json::{Value, json};

pub fn kind(name: &str) -> Kind {
    let group = match name {
        "Rollout" => "argoproj.io",
        "CronJob" | "Job" => "batch",
        "Ingress" => "networking.k8s.io",
        "HorizontalPodAutoscaler" => "autoscaling",
        "PodDisruptionBudget" => "policy",
        "ClusterRole" => "rbac.authorization.k8s.io",
        "Service" | "PersistentVolumeClaim" | "ServiceAccount" | "Pod" => "",
        _ => "apps",
    };
    Kind::of(group, name)
}

/// An object with these annotations and labels, read as a real one's are.
pub fn marked(
    kind: Kind,
    place: (Option<&str>, &str),
    annotations: &[(&str, &str)],
    labels: &[(&str, &str)],
) -> Member {
    let (namespace, name) = place;
    let on = Identity { group: kind.group(), kind: kind.name(), namespace, name };
    let map = |of: &[(&str, &str)]| {
        let entries = of.iter().map(|&(key, value)| (key.to_owned(), json!(value)));
        Value::Object(entries.collect())
    };
    let metadata = json!({ "annotations": map(annotations), "labels": map(labels) });
    let marks = Marked::of_metadata(&to_raw_value(&metadata).unwrap(), &on);
    let finding = found(Health::Healthy, "ready");
    let key = MemberKey { kind, namespace: namespace.map(Into::into), name: name.into() };
    Member { key, marks, finding, images: vec![], created: None, stands_for: None }
}

pub const TRACKING: &str = "argocd.argoproj.io/tracking-id";
pub const INSTALLATION: &str = "argocd.argoproj.io/installation-id";
pub const ARGO: &str = "argocd.argoproj.io/instance";
pub const LABEL: &str = "app.kubernetes.io/instance";

pub fn tracked_in(namespace: &str, name: &str, of: &str, app: &str) -> Member {
    let kind = kind(of);
    let mark = format!("{app}:{}/{}:{namespace}/{name}", kind.group(), kind.name());
    marked(kind, (Some(namespace), name), &[(TRACKING, &mark)], &[])
}

pub fn tracked(of: &str, name: &str, app: &str) -> Member {
    tracked_in("acme-pay", name, of, app)
}

pub fn found(health: Health, why: &str) -> Option<Finding> {
    Some(Finding { health: Some(health), why: why.into(), ..Default::default() })
}

pub fn with(member: Member, health: Health, why: &str) -> Member {
    Member { finding: found(health, why), ..member }
}

pub fn unread(member: Member, why: &str) -> Member {
    Member { finding: Some(Finding { why: why.into(), ..Default::default() }), ..member }
}

pub fn by_row(mut member: Member) -> Member {
    member.finding.as_mut().unwrap().is_from_row = true;
    member
}

pub fn all(members: impl IntoIterator<Item = Member>) -> Apps {
    let mut apps = Apps::default();
    apps.merge(members.into_iter().collect(), &[]);
    apps
}

pub fn key(app: &str) -> AppKey {
    AppKey { installation: None, app: Instance::of(app).unwrap() }
}

/// The same app of another Argo CD.
pub fn of_hub(app: &str) -> AppKey {
    AppKey { installation: Some("globex-hub-b".into()), ..key(app) }
}
