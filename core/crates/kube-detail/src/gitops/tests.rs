use std::sync::Arc;

use overterm_kube_fake::api::{Group, acme, resource, version};
use overterm_kube_rows::kind::Kind;
use overterm_kube_rows::wire::{Heard, Now, Request, Step};
use serde_json::json;

use super::*;
use crate::detail::Detail as Opened;
use crate::health::tests::discovery;
use crate::tab::Tab;

/// 2027-01-15T08:00:00Z.
const NOW: i64 = 1_800_000_000_000;
const KUSTOMIZE: &str = "kustomize.toolkit.fluxcd.io";
const SOURCE: &str = "source.toolkit.fluxcd.io";

fn now(seconds: u64) -> Now {
    Now { since: Duration::from_secs(seconds), clock: NOW }
}

fn flux(name: &str, spec: &Value, is_ready: bool, message: &str) -> Value {
    json!({ "apiVersion": format!("{KUSTOMIZE}/v1"), "kind": "Kustomization",
        "metadata": { "name": name, "namespace": "flux-system", "resourceVersion": "4" },
        "spec": spec,
        "status": { "conditions": [{ "type": "Ready", "message": message,
            "status": if is_ready { "True" } else { "False" },
            "reason": if is_ready { "ReconciliationSucceeded" } else { "DependencyNotReady" },
            "lastTransitionTime": "2027-01-15T07:55:00Z" }] } })
}

fn repository() -> Value {
    json!({ "apiVersion": format!("{SOURCE}/v1"), "kind": "GitRepository",
        "metadata": { "name": "fleet", "namespace": "flux-system" },
        "spec": { "url": "https://ali:ghp_fake@git.acme.example/acme/fleet.git",
            "ref": { "branch": "main" } },
        "status": { "conditions": [{ "type": "Ready", "status": "False",
            "reason": "GitOperationFailed", "lastTransitionTime": "2027-01-15T07:50:00Z",
            "message": "authentication required, password=hunter22" }] } })
}

fn opened(kind: Kind, title: &str, name: &str) -> Opened {
    let mut api = acme();
    let mut add = |name, of, resources| {
        api.groups.push(Group { name, versions: vec![version(of, resources)] });
    };
    add(KUSTOMIZE, "v1", vec![resource("kustomizations", "Kustomization", &[])]);
    add(SOURCE, "v1", vec![resource("gitrepositories", "GitRepository", &[])]);
    let place = Place::new(kind, title, Some("flux-system"), name);
    let mut it = Opened::new(place, Some(Arc::new(discovery(&api))), 20);
    it.look(Tab::Overview, true);
    it
}

/// Whom it asks for now, but for the watch.
fn asks(it: &mut Opened, seconds: u64) -> Vec<(Request, String)> {
    let step = |step| match step {
        Step::Ask { request, ask, streams: false } => Some((request, ask.path)),
        _ => None,
    };
    std::iter::from_fn(|| it.next(now(seconds))).filter_map(step).collect()
}

fn says(it: &mut Opened, request: Request, code: u16, body: &Value, seconds: u64) {
    let body = body.to_string();
    let heard = Heard::Answer { code, retry_after: None, body: body.as_bytes() };
    it.heard(request, heard, now(seconds));
}

const FLEET: &str = "/apis/source.toolkit.fluxcd.io/v1/namespaces/flux-system/gitrepositories";
const ALL: &str = "/apis/kustomize.toolkit.fluxcd.io/v1/namespaces/flux-system/kustomizations";

#[test]
fn why_it_is_blocked_is_found_along_its_chain() {
    let kind = Kind::new(KUSTOMIZE, "v1", "kustomizations", true);
    let mut it = opened(kind, "Kustomization", "shop");
    let source = json!({ "kind": "GitRepository", "name": "fleet" });
    let shop = json!({ "path": "./shop", "sourceRef": source, "prune": true, "interval": "10m",
        "dependsOn": [{ "name": "base" }] });
    let shop = flux("shop", &shop, false, "dependency 'flux-system/base' is not ready");
    let first = asks(&mut it, 0);
    says(&mut it, first[0].0, 200, &shop, 0);
    let mut asked = Vec::new();
    loop {
        let one = asks(&mut it, 1);
        assert!(one.len() < 2, "one at a time");
        let Some((request, path)) = one.into_iter().next() else { break };
        let base = json!({ "path": "./base", "sourceRef": source });
        let base = flux("base", &base, false, "it failed");
        let (code, body) = match &*path {
            it if it == format!("{FLEET}/fleet") => (200, repository()),
            it if it == format!("{ALL}/base") => (200, base),
            _ => (404, json!({})),
        };
        says(&mut it, request, code, &body, 1);
        asked.push(path);
    }
    assert_eq!(asked, [format!("{FLEET}/fleet"), format!("{ALL}/base")]);
    let header = it.deploys(NOW).unwrap();
    assert_eq!(header.tone, Tone::Bad);
    assert!(header.sentence.starts_with("Blocked: "), "{}", header.sentence);
    let cause = header.cause.clone().unwrap();
    assert_eq!(cause.value, "GitRepository flux-system/fleet");
    assert!(cause.detail.unwrap().starts_with("Failed: "));
    let fact = |label| &*header.facts.iter().find(|it| it.label == label).unwrap().value;
    assert_eq!(fact("Source"), "git.acme.example/acme/fleet ./shop @main");
    assert_eq!(fact("Prune"), "on: what leaves git is deleted");
    let chain: Vec<_> = header.sections[0].items.iter().map(|it| &*it.value).collect();
    let all = ["GitRepository flux-system/fleet", "Kustomization flux-system/base"];
    assert_eq!((&*header.sections[0].title, &*chain), ("Chain", &all[..]));
    let said = format!("{header:?}");
    assert!(!said.contains("ghp_fake") && !said.contains("hunter22"), "{said}");

    // Read again, all of them are; what is known stays until then.
    it.refresh();
    assert_eq!(it.deploys(NOW).as_ref(), Some(&header));
    let again = asks(&mut it, 2);
    assert!(again.iter().any(|it| it.1.starts_with(FLEET) || it.1.ends_with("/base")), "{again:?}");
}

#[test]
fn an_applications_header() {
    let kind = Kind::new("argoproj.io", "v1alpha1", "applications", true);
    let mut it = opened(kind, "Application", "shop");
    let resources = json!([{ "group": "apps", "version": "v1", "kind": "Deployment",
        "namespace": "shop", "name": "cart", "status": "OutOfSync",
        "health": { "status": "Degraded" } },
        { "version": "v1", "kind": "Service", "namespace": "shop", "name": "old",
            "status": "OutOfSync", "requiresPruning": true }]);
    let source = json!({ "repoURL": "https://git.acme.example/acme/fleet.git", "path": "shop",
        "targetRevision": "main" });
    let app = json!({ "apiVersion": "argoproj.io/v1alpha1", "kind": "Application",
        "metadata": { "name": "shop", "namespace": "argocd", "resourceVersion": "9" },
        "spec": { "source": source, "destination": { "namespace": "shop",
            "server": "https://kubernetes.default.svc" } },
        "status": { "sync": { "status": "OutOfSync" }, "health": { "status": "Degraded" },
            "resources": resources,
            "history": [{ "id": 0, "revision": "1b".repeat(20), "deployedAt": "2027-01-14T08:00:00Z" },
                { "id": 1, "revision": "2a".repeat(20), "deployedAt": "2027-01-15T07:00:00Z" }],
            "operationState": { "phase": "Failed", "startedAt": "2027-01-15T07:58:00Z",
                "message": "one or more tasks failed", "syncResult": { "resources": [
                    { "group": "", "version": "v1", "kind": "Service", "namespace": "shop",
                        "name": "cart", "status": "SyncFailed", "message": "port 80 is taken" }] } } } });
    let first = asks(&mut it, 0);
    says(&mut it, first[0].0, 200, &app, 0);
    assert!(asks(&mut it, 1).is_empty(), "it names nobody");
    let header = it.deploys(NOW).unwrap();
    let said: Vec<_> = header
        .sections
        .iter()
        .flat_map(|of| of.items.iter().map(|it| format!("{}: {} {}", of.title, it.label, it.value)))
        .collect();
    assert_eq!(
        said,
        [
            "Last operation: Phase Failed",
            "Last operation: Message one or more tasks failed",
            "Last operation: Failed Service shop/cart",
            "Out of sync: Deployment shop/cart",
            "Out of sync: Service shop/old",
            "History: Live 2a2a2a2",
            "History:  1b1b1b1",
        ]
    );
    let out = &header.sections[1].items;
    assert_eq!(out[0].link.as_ref().unwrap().version, "apps/v1");
    assert_eq!(out[1].detail.as_deref(), Some("OutOfSync · needs pruning"));
}

#[test]
fn what_deploys_nothing_has_no_header() {
    for version in ["v1", "apps/v1", "toolkit.fluxcd.io/v1", ""] {
        let json = json!({ "apiVersion": version, "kind": "Application",
            "metadata": { "name": "shop" } });
        assert!(Deploys::of(&json, None, NOW, Duration::ZERO).is_none(), "{version}");
    }
}
