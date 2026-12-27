//! An object of Argo CD's or Flux's beside the list: how it stands, and why.

use overterm_kube_detail::object::Link;
use overterm_kube_fake::Reply;
use overterm_kube_fake::api::{Group, resource, version};
use serde_json::{Value, json};

use super::metrics::stamp;
use super::*;

const FLEET: &str =
    "/apis/source.toolkit.fluxcd.io/v1/namespaces/flux-system/gitrepositories/fleet";
const SHOP: &str =
    "/apis/kustomize.toolkit.fluxcd.io/v1/namespaces/flux-system/kustomizations/shop";

fn ready(reason: &str, message: &str) -> Value {
    json!([{ "type": "Ready", "status": "False", "reason": reason, "message": message,
        "lastTransitionTime": stamp(clusters::wall() / 1_000 - 600) }])
}

/// A Kustomization that waits for its repository, which can't be fetched.
pub fn deploys(fake: &Fake) -> Link {
    let mut api = shop();
    let mut add = |name, resources| {
        api.groups.push(Group { name, versions: vec![version("v1", resources)] });
    };
    add("kustomize.toolkit.fluxcd.io", vec![resource("kustomizations", "Kustomization", &[])]);
    add("source.toolkit.fluxcd.io", vec![resource("gitrepositories", "GitRepository", &[])]);
    fake.serves(api);
    let fleet = json!({ "apiVersion": "source.toolkit.fluxcd.io/v1", "kind": "GitRepository",
        "metadata": { "name": "fleet", "namespace": "flux-system" },
        "spec": { "url": "https://ali:ghp_fake@git.acme.example/acme/fleet.git",
            "ref": { "branch": "main" } },
        "status": { "conditions": ready("GitOperationFailed", "failed to checkout: timed out") } });
    let applied = "main@sha1:5d0c1e2f3a4b5c6d7e8f9a0b1c2d3e4f5a6b7c8d";
    let inventory = json!({ "entries": [{ "id": "shop_cart_apps_Deployment", "v": "v1" }] });
    let shop = json!({ "apiVersion": "kustomize.toolkit.fluxcd.io/v1", "kind": "Kustomization",
        "metadata": { "name": "shop", "namespace": "flux-system", "resourceVersion": "3" },
        "spec": { "path": "./shop", "prune": true, "interval": "10m0s",
            "sourceRef": { "kind": "GitRepository", "name": "fleet" } },
        "status": { "lastAppliedRevision": applied, "inventory": inventory,
            "conditions": ready("ArtifactFailed", "Source artifact not found, retrying in 30s") } });
    fake.says(FLEET, Some(Reply::json(200, fleet.to_string())));
    fake.says(SHOP, Some(Reply::json(200, shop.to_string())));
    Link::new("kustomize.toolkit.fluxcd.io/v1", "Kustomization", Some("flux-system"), "shop")
}

#[gpui::test]
fn it_leads_to_what_it_waits_for(cx: &mut TestAppContext) {
    let mut stage = Stage::with(options(), cx);
    let shop = deploys(&stage.fake);
    stage.toggle();
    stage.until("its pods are there", |it| !it.names().is_empty());
    assert_eq!(stage.asked("flux-system"), 0);
    stage.update(|it, _, cx| it.follow_link(&shop, cx));
    let cause = |it: &mut Stage| {
        it.update(|it, _, _| {
            let header = it.opened_detail()?.kept.read(|it| it.deploys(clusters::wall()))?;
            Some((header.sentence, header.cause?.link?))
        })
    };
    stage.until("its source is read", |it| cause(it).is_some());
    let (sentence, source) = cause(&mut stage).unwrap();
    assert!(sentence.starts_with("Blocked: ") || sentence.starts_with("Failed: "), "{sentence}");
    stage.until("it is drawn", |it| it.cx.debug_bounds("deploys").is_some());
    assert_eq!(stage.asked(FLEET), 1);
    stage.update(|it, _, cx| it.follow_link(&source, cx));
    let name =
        |it: &mut Stage| it.update(|it, _, _| it.opened_detail().map(|it| it.place.name.clone()));
    stage.until("the source", |it| name(it).as_deref() == Some("fleet"));
}
