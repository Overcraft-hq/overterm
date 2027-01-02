//! What leads from an object to the Database page, a browser and Docker's page.

use gpui::TestAppContext;
use overterm_kube_fake::Reply;
use serde_json::{Value, json};

use super::changing::allows;
use super::*;
use crate::leading::Here;

const CART: &str = "/api/v1/namespaces/shop/pods/cart-7f9";
const FRONT: &str = "/apis/networking.k8s.io/v1/namespaces/shop/ingresses/front";

impl Stage {
    /// On the pod of the list, which is this.
    fn on_a_pod(spec: Value, options: Options, cx: &mut TestAppContext) -> Self {
        let mut stage = Self::with(options, cx);
        stage.fake.serves(overterm_kube_fake::api::acme_with_ingresses());
        allows(&stage.fake, true);
        let pod = json!({
            "apiVersion": "v1", "kind": "Pod",
            "metadata": { "name": "cart-7f9", "namespace": "shop", "uid": "u-1" },
            "spec": spec, "status": { "phase": "Running" },
        });
        stage.fake.says(CART, Some(Reply::json(200, pod.to_string())));
        stage.toggle();
        stage.until("its pods are there", |it| !it.names().is_empty());
        stage.update(|it, _, cx| it.pick_context("fake-dev", cx));
        stage.until("its pods", |it| it.names().first().is_some_and(|it| it == "cart-7f9"));
        stage.keys("down");
        stage
    }

    fn leads(&mut self, many: usize) -> Typed {
        self.until("it leads there", |it| it.host.typed.borrow().len() == many);
        self.host.typed.borrow().last().unwrap().clone()
    }

    fn said_of_it(&mut self) -> String {
        self.until("something is said", |it| {
            it.update(|it, _, _| it.changing.is_none() && it.says.is_some())
        });
        self.update(|it, _, _| it.says.clone().unwrap())
    }
}

#[gpui::test]
fn a_database_opens_in_its_page_without_its_password(cx: &mut TestAppContext) {
    let secret = json!({ "secretKeyRef": { "name": "db-auth", "key": "password" } });
    let env = json!([{ "name": "POSTGRES_USER", "value": "shop" },
        { "name": "POSTGRES_DB", "value": "orders" }, { "name": "POSTGRES_PASSWORD", "valueFrom": secret }]);
    let spec = json!({ "containers": [{ "name": "db", "image": "postgres:16", "env": env }] });
    let mut stage = Stage::on_a_pod(spec, options(), cx);
    stage.types("d");
    let Typed::Database(found) = stage.leads(1) else { panic!("the form") };
    let made = stage.doors.lock().unwrap().forwards.clone();
    let [made] = &made[..] else { panic!("one forward") };
    let it = &found.connection;
    assert_eq!((&*it.host, &*it.user, &*it.database), ("127.0.0.1", "shop", "orders"));
    assert_eq!(found.password, None);
    let origin = it.origin.as_ref().unwrap().said();
    assert_eq!(origin, "pod/cart-7f9 in shop · fake-dev", "it is found again by that");
    let note = found.note.clone().unwrap();
    assert!(note.contains("Secret db-auth (password)"), "{note}");
    assert_eq!(stage.asked("/secrets"), 0, "no Secret is read");
    let local = it.port;
    // The one that is there already does the next time.
    stage.types("d");
    let Typed::Database(again) = stage.leads(2) else { panic!("the form") };
    assert_eq!(again.connection.port, local);
    assert_eq!(stage.doors.lock().unwrap().forwards.len(), 1);
    assert!(made.is_running());
}

/// Its pods go and come by other names, so what is remembered, and forwarded to, is their
/// Deployment.
#[gpui::test]
fn a_deployments_pod_is_remembered_by_its_deployment(cx: &mut TestAppContext) {
    let spec = json!({ "containers": [{ "name": "db", "image": "postgres:16" }] });
    let mut stage = Stage::on_a_pod(spec.clone(), options(), cx);
    let owner = json!({ "kind": "ReplicaSet", "name": "cart-7f9c", "controller": true });
    let pod = json!({
        "apiVersion": "v1", "kind": "Pod",
        "metadata": { "name": "cart-7f9", "namespace": "shop", "uid": "u-1",
            "labels": { "app": "cart", "pod-template-hash": "7f9c" }, "ownerReferences": [owner] },
        "spec": spec, "status": { "phase": "Running" },
    });
    stage.fake.says(CART, Some(Reply::json(200, pod.to_string())));
    let cart = json!({
        "apiVersion": "apps/v1", "kind": "Deployment",
        "metadata": { "name": "cart", "namespace": "shop", "uid": "d-1" },
        "spec": { "selector": { "matchLabels": { "app": "cart" } } },
    });
    let path = "/apis/apps/v1/namespaces/shop/deployments/cart";
    stage.fake.says(path, Some(Reply::json(200, cart.to_string())));
    stage.types("d");
    let origin = |stage: &Stage| {
        stage.clusters.read_with(&stage.cx, |it, _| {
            it.forwards().iter().map(|it| it.kept.goes.target.to_string()).collect::<Vec<_>>()
        })
    };
    stage.until("it is forwarded", |it| !origin(it).is_empty());
    assert_eq!(origin(&stage), ["deploy/cart"]);
}

#[gpui::test]
fn no_database_and_no_page_for_it_are_said(cx: &mut TestAppContext) {
    let spec = json!({ "containers": [{ "name": "app", "image": "cart:1" }] });
    let mut stage = Stage::on_a_pod(spec, options(), cx);
    stage.types("d");
    let said = stage.said_of_it();
    assert!(said.contains("runs no database"), "{said}");
    stage.clusters.update(&mut stage.cx, |it, cx| {
        it.set(Options { has_databases: false, has_docker: false, ..options() }, cx);
    });
    stage.types("d");
    assert!(stage.said_of_it().contains("Settings ▸ Database"));
    stage.update(|it, window, cx| {
        let of = it.target(cx).unwrap();
        it.here(Here::Runs, &of, window, cx);
    });
    assert!(stage.said_of_it().contains("Settings ▸ Docker"));
    assert!(stage.host.typed.borrow().is_empty());
}

#[gpui::test]
fn an_ingress_opens_its_host(cx: &mut TestAppContext) {
    let mut stage = Stage::on_a_pod(json!({ "containers": [] }), options(), cx);
    let front = json!({
        "apiVersion": "networking.k8s.io/v1", "kind": "Ingress",
        "metadata": { "name": "front", "namespace": "shop", "uid": "i" },
        "spec": { "tls": [{ "hosts": ["shop.acme.example"] }], "rules": [{ "host": "shop.acme.example" }] },
    });
    stage.fake.list("/apis/networking.k8s.io/v1/ingresses", |it| {
        it.put("shop", "front", "nginx");
    });
    stage.fake.says(FRONT, Some(Reply::json(200, front.to_string())));
    stage.types(":");
    stage.types("ingresses");
    stage.keys("enter");
    stage.until("it is listed", |it| it.names() == ["front"]);
    stage.keys("down");
    stage.types("o");
    assert_eq!(stage.leads(1), Typed::Address("https://shop.acme.example/".into()));
    assert!(stage.doors.lock().unwrap().forwards.is_empty(), "by no forward");
}

/// Of several containers the person says which; nothing of it runs by itself.
#[gpui::test]
fn a_container_goes_to_this_computers_docker(cx: &mut TestAppContext) {
    let env =
        json!([{ "name": "LOG", "value": "info" }, { "name": "API_KEY", "value": "hunter22" }]);
    let spec = json!({ "containers": [
        { "name": "app", "image": "cart:1", "env": env }, { "name": "side", "image": "side:2" }] });
    let mut stage = Stage::on_a_pod(spec, options(), cx);
    stage.keys("enter");
    let run: &'static str = format!("verb {}", Here::Runs.title()).leak();
    stage.until("its page", |it| it.cx.debug_bounds(run).is_some());
    stage.press(run);
    stage.until("which one", |it| it.update(|it, _, _| it.over.is_some()));
    stage.keys("enter");
    stage.until("it is asked", |it| it.question_of().is_some());
    let asked = stage.question_of().unwrap();
    let lines = asked.lines.join("\n");
    assert!(lines.contains("API_KEY") && !lines.contains("hunter22"), "{lines}");
    assert!(stage.host.typed.borrow().is_empty());
    stage.keys("enter");
    let words = ["run", "--rm", "-it", "-e", "LOG=info", "-e", "API_KEY", "cart:1"];
    let words = words.map(ToOwned::to_owned).to_vec();
    assert_eq!(stage.leads(1), Typed::Program { program: "docker", words });
    stage.press(format!("verb {}", Here::Scans.title()).leak());
    stage.until("which one", |it| it.update(|it, _, _| it.over.is_some()));
    stage.keys("down enter");
    assert_eq!(stage.leads(2), Typed::Image { name: "side:2".into(), digest: None });
}
