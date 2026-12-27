//! Many objects at once: which kinds there are, what belongs in a namespace.

mod common;

use std::collections::BTreeSet;
use std::time::Duration;

use common::*;
use overterm_kube_gitops::ladder::State;
use overterm_kube_gitops::object::{Object, Role, Tool};
use overterm_kube_gitops::summary::{is_any_served, is_in, judged, kept, served};
use overterm_kube_rows::discovery::Discovery;
use overterm_kube_rows::kind::Kind;
use overterm_kube_rows::scope::Scope;
use overterm_kube_rows::walk::Walk;
use overterm_kube_rows::wire::{Heard, Now, Step};
use serde_json::{Value, json};

fn names(objects: &[Object], scope: &Scope) -> BTreeSet<String> {
    let kept = kept(objects, scope).into_iter();
    kept.map(|object| format!("{} {}", object.key.role.kind(), object.key.name)).collect()
}

#[test]
fn a_scope_has_what_lives_there_and_what_deploys_into_it() {
    let all = all();
    let shop = names(&all, &Scope::of(["shop"]));
    for (name, why) in [
        ("Application acme-shop-prod", "by what it deploys there"),
        ("Kustomization acme-apps", "it names no namespace: by its inventory"),
        ("Application acme-admin", "nothing deployed yet: by its destination"),
        ("Kustomization acme-cron", "and by its targetNamespace"),
        ("HelmRelease acme-payments", "a release"),
        ("GitRepository acme-fleet", "a source something there takes from"),
        ("GitRepository acme-broken", "one that is unwell too"),
        ("HelmChart flux-system-acme-payments", "a release's chart"),
        ("HelmRepository acme-charts", "and what that takes from"),
        ("OCIRepository globex-charts", "a chart that is named"),
    ] {
        assert!(shop.contains(name), "{name}: {why}");
    }
    for (name, why) in [
        ("Application acme-remote", "it deploys to another cluster"),
        ("Kustomization globex-remote", "so does this"),
        ("OCIRepository acme-manifests", "nothing there takes from it"),
        ("ApplicationSet acme-envs", "it made nothing there"),
    ] {
        assert!(!shop.contains(name), "{name}: {why}");
    }
    let dev = names(&all, &Scope::of(["envs-dev"]));
    let made = ["Application acme-envs-dev", "ApplicationSet acme-envs"];
    assert_eq!(dev, made.map(Into::into).into());
    assert_eq!(kept(&all, &Scope::all()).len(), all.len());
    assert!(names(&all, &Scope::of(["argocd"])).contains("Application acme-remote"));
    assert!(names(&all, &Scope::of(["nowhere"])).is_empty());
}

#[test]
fn a_destination_counts_only_until_something_is_deployed() {
    let resource = json!({ "kind": "Deployment", "name": "web", "namespace": "other" });
    let spec = json!({ "destination": { "namespace": "shop" } });
    let of = |resources: Value| {
        read(&application("acme-shop", spec.clone(), json!({ "resources": resources })))
    };
    let moved = of(json!([resource]));
    assert!(!is_in(&moved, &Scope::of(["shop"])));
    assert!(is_in(&moved, &Scope::of(["other", "x"])));
    assert!(is_in(&of(json!([])), &Scope::of(["shop"])));
    // What it deployed is in no namespace: a ClusterRole.
    assert!(is_in(&of(json!([{ "kind": "ClusterRole", "name": "x" }])), &Scope::of(["shop"])));
}

#[test]
fn sources_that_take_from_each_other_end() {
    let chart = |name: &str, from: &str| {
        let spec = json!({ "chart": "x", "sourceRef": { "kind": "HelmChart", "name": from } });
        read(&flux(Role::HelmChart, name, spec, json!({})))
    };
    let all = [chart("a", "b"), chart("b", "a"), chart("c", "a")];
    assert_eq!(kept(&all, &Scope::of(["flux-system"])).len(), 3);
}

#[test]
fn of_those_in_one_state_the_oldest_is_first() {
    let of = |name: &str, since: Option<i64>, created: Option<i64>| {
        let mut condition = ready("False", "BuildFailed", "", since.unwrap_or(0));
        if since.is_none() {
            condition["lastTransitionTime"] = Value::Null;
        }
        let whole =
            flux(Role::Kustomization, name, json!({}), json!({ "conditions": [condition] }));
        read(&with_metadata(whole, json!({ "creationTimestamp": created.map(ago) })))
    };
    let all = [
        of("never", None, None),
        of("new", Some(10), Some(9_000)),
        of("by-age", None, Some(500)),
        of("old", Some(1_000), None),
        of("a-new", Some(10), None),
    ];
    let judged = judged(&all, NOW, &[]);
    let names: Vec<&str> = judged.iter().map(|one| &*one.object.key.name).collect();
    assert_eq!(names, ["old", "by-age", "a-new", "new", "never"]);
    assert!(judged.iter().all(|one| one.verdict.state == State::Failed));
}

fn discovered(kinds: &[(&str, &str, &str, &[&str])]) -> Discovery {
    let groups: Vec<Value> = kinds
        .iter()
        .map(|(group, resource, kind, verbs)| {
            json!({
                "metadata": { "name": group },
                "versions": [{ "version": "v1", "freshness": "Current", "resources": [{
                    "resource": resource, "scope": "Namespaced", "verbs": verbs,
                    "responseKind": { "group": group, "version": "v1", "kind": kind },
                }] }],
            })
        })
        .collect();
    let answer = json!({
        "kind": "APIGroupDiscoveryList", "apiVersion": "apidiscovery.k8s.io/v2", "items": groups,
    });
    // As a page reads it: whatever is asked, one after another.
    let mut walk = Walk::new(1);
    let now = Now { since: Duration::ZERO, clock: NOW };
    while let Some(step) = walk.next(now) {
        let Step::Ask { request, ask, .. } = step else { continue };
        let body = match &*ask.path {
            "/version" => json!({ "minor": "34", "gitVersion": "v1.34.2" }),
            "/apis" => answer.clone(),
            _ => json!({ "kind": "APIGroupDiscoveryList", "items": [] }),
        };
        let body = body.to_string();
        let heard = Heard::Answer { code: 200, retry_after: None, body: body.as_bytes() };
        walk.heard(request, heard, now);
    }
    walk.outcome().unwrap().unwrap().discovery
}

#[test]
fn what_a_cluster_has_of_them() {
    const VERBS: &[&str] = &["list", "watch"];
    let applications = ("argoproj.io", "applications", "Application", VERBS);
    let sets = ("argoproj.io", "applicationsets", "ApplicationSet", &["get"][..]);
    let projects = ("argoproj.io", "appprojects", "AppProject", VERBS);
    let git = ("source.toolkit.fluxcd.io", "gitrepositories", "GitRepository", VERBS);
    let pods = ("example.com", "pods", "Pod", VERBS);
    let is_any = |kinds: &[_]| is_any_served(&discovered(kinds));
    assert!(!is_any(&[]) && !is_any(&[pods, projects]));
    assert!(is_any(&[applications]) && is_any(&[pods, git]));

    let both = discovered(&[pods, projects, applications, sets, git]);
    let roles: Vec<Role> = served(&both).map(|(role, _)| role).collect();
    assert_eq!(roles, [Role::Application, Role::GitRepository], "a set can't be listed here");
    let tools: BTreeSet<Tool> = roles.into_iter().map(Role::tool).collect();
    assert_eq!(tools, [Tool::ArgoCd, Tool::Flux].into());
}

#[test]
fn a_role_is_of_one_kind() {
    for role in Role::ALL {
        let kind = |group: &str| Role::of_kind(&Kind::new(group, "v9", role.resource(), true));
        assert_eq!((kind(role.group()), kind("example.com")), (Some(role), None));
        assert_eq!(role.is_source(), role.group() == "source.toolkit.fluxcd.io");
    }
}
