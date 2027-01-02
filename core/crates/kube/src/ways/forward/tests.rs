//! Whom a forward means, by a made-up cluster, and the `kubectl` it is, which is a script.

use futures::executor::block_on;
use overterm_kube_fake::Reply;
use serde_json::json;

use super::*;
use crate::change::REVIEWS;
use crate::forward::Pinned;
use crate::proxy::tests as proxies;
use crate::ways::tests::World;

const SERVICE: &str = "/api/v1/namespaces/shop/services/web";
const PODS: &str = "/api/v1/namespaces/shop/pods";
const SLICES: &str = "/apis/discovery.k8s.io/v1/namespaces/shop/endpointslices";

fn target(to: To) -> Target {
    Target { to, namespace: "shop".into(), name: "web".into() }
}

fn pod(name: &str, port: &str) -> Value {
    json!({
        "metadata": {"name": name, "uid": format!("u-{name}")},
        "spec": {"containers": [{"name": "web", "ports": [
            {"name": port, "containerPort": 8080},
        ]}]},
        "status": {"phase": "Running", "conditions": [{"type": "Ready", "status": "True"}]},
    })
}

fn says(world: &World, path: &str, body: &Value) {
    world.fake.says(path, Some(Reply::json(200, body.to_string())));
}

fn points(world: &World, to: To, port: u16, before: Option<&str>) -> Result<Points, Failed> {
    block_on(world.ways.points(world.context("shop"), &target(to), port, before))
}

fn at(name: &str, port: u16) -> Result<Points, Failed> {
    Ok(Points::At(Pinned { pod: name.into(), uid: format!("u-{name}"), port }))
}

#[test]
fn a_service_leads_to_one_of_its_pods() {
    let world = World::new();
    assert_eq!(points(&world, To::Service, 80, None), Ok(Points::Gone("svc/web is gone".into())));
    let ports = json!([{"port": 80, "targetPort": "http"}]);
    says(&world, SERVICE, &json!({"metadata": {"name": "web"}, "spec": {"ports": ports}}));
    let gone = Points::Gone("svc/web has no port 81 any more".into());
    assert_eq!(points(&world, To::Service, 81, None), Ok(gone));
    let behind = |names: &[&str]| {
        let of = |it: &&str| json!({"targetRef": {"kind": "Pod", "name": it}});
        json!({"items": [{"endpoints": names.iter().map(of).collect::<Vec<_>>()}]})
    };
    says(&world, SLICES, &behind(&["a", "b", "old"]));
    let nowhere = Points::Nowhere("svc/web has no ready endpoint".into());
    assert_eq!(points(&world, To::Service, 80, None), Ok(nowhere), "none of them is there");
    says(&world, &format!("{PODS}/old"), &pod("old", "web"));
    let nowhere = Points::Nowhere("pod old has no port that svc/web:80 goes to".into());
    assert_eq!(points(&world, To::Service, 80, None), Ok(nowhere));
    for name in ["a", "b"] {
        says(&world, &format!("{PODS}/{name}"), &pod(name, "http"));
    }
    assert_eq!(points(&world, To::Service, 80, None), at("a", 8080));
    assert_eq!(points(&world, To::Service, 80, Some("b")), at("b", 8080));
    let asked = world.fake.requests();
    assert!(asked.iter().all(|it| it.method == "GET"));
    let label = "labelSelector=kubernetes.io%2Fservice-name%3Dweb";
    assert!(asked.iter().any(|it| it.path.contains(label)), "{asked:?}");
}

#[test]
fn a_cluster_without_slices_is_asked_the_old_way() {
    let world = World::new();
    says(&world, SERVICE, &json!({"spec": {"ports": [{"port": 80}]}}));
    let endpoints = "/api/v1/namespaces/shop/endpoints/web";
    let addresses = json!([{"targetRef": {"kind": "Pod", "name": "a"}}]);
    says(&world, endpoints, &json!({"subsets": [{"addresses": addresses}]}));
    says(&world, &format!("{PODS}/a"), &pod("a", "http"));
    assert_eq!(points(&world, To::Service, 80, None), at("a", 80));
}

#[test]
fn a_workload_leads_to_a_pod_it_selects() {
    let world = World::new();
    let path = "/apis/apps/v1/namespaces/shop/deployments/web";
    let selector = json!({"matchLabels": {"app": "web"}});
    says(&world, path, &json!({"spec": {"selector": selector}}));
    says(&world, PODS, &json!({"items": [pod("a", "http")]}));
    assert_eq!(points(&world, To::Deployment, 8080, None), at("a", 8080));
    let asked = world.fake.requests();
    assert!(asked.iter().any(|it| it.path.contains("labelSelector=app%3Dweb&limit=")));
    says(&world, path, &json!({"spec": {"selector": {}}}));
    assert!(matches!(points(&world, To::Deployment, 1, None), Ok(Points::Gone(_))));
}

#[test]
fn a_pod_that_went_is_told_from_one_that_has_its_name() {
    let world = World::new();
    let path = format!("{PODS}/web");
    says(&world, &path, &pod("web", "http"));
    assert_eq!(points(&world, To::Pod, 8080, None), at("web", 8080));
    let to = Pinned { pod: "web".into(), uid: "u-web".into(), port: 8080 };
    let line = Line { namespace: "shop".into(), to, local: 30_000 };
    let looks = || {
        let (context, target) = (world.context("shop"), target(To::Pod));
        block_on(world.ways.leads_nowhere(context, &target, &line))
    };
    assert_eq!(looks(), None);
    let mut other = pod("web", "http");
    other["metadata"]["uid"] = "u-2".into();
    says(&world, &path, &other);
    assert_eq!(looks().as_deref(), Some("pod web was made anew"));
    world.fake.says(&path, None);
    assert_eq!(looks().as_deref(), Some("pod web went"));
    // The cluster that doesn't answer says nothing of the pod.
    world.fake.says(&path, Some(Reply::json(500, "{}")));
    assert_eq!(looks(), None);
}

#[test]
fn a_refusal_is_for_good() {
    let world = World::new();
    let refused = |code| {
        let why = "{\"kind\": \"Status\", \"message\": \"no\", \"reason\": \"Forbidden\"}";
        world.fake.says(&format!("{PODS}/web"), Some(Reply::json(code, why)));
        points(&world, To::Pod, 80, None).unwrap_err().is_for_good
    };
    assert!(refused(403) && !refused(500));
    // Of the pod itself, or of any in the namespace.
    let reviews = |allowed: bool| {
        let body = format!("{{\"status\": {{\"allowed\": {allowed}}}}}");
        world.fake.takes("POST", REVIEWS, move |_| Some(Reply::json(201, body.clone())));
    };
    let may = |to| block_on(world.ways.may_forward(world.context("shop"), &target(to)));
    reviews(false);
    assert!(may(To::Pod).unwrap_err().contains("create pods/portforward in shop"));
    let known = world.ways.refused_forward(world.context("shop"), &target(To::Pod));
    assert!(known.is_some());
    reviews(true);
    assert_eq!(may(To::Service), Ok(None));
    let bodies: Vec<_> =
        world.fake.requests().into_iter().filter(|it| it.method == "POST").collect();
    let body = String::from_utf8(bodies.last().unwrap().body.clone()).unwrap();
    assert!(body.contains("\"name\":\"\"") && body.contains("portforward"), "{body}");
}

// The program.

const PLAIN: &str = "contexts: [{name: shop, context: {cluster: shop, user: nobody}}]\n";

fn line() -> Line {
    let to = Pinned { pod: "web-0".into(), uid: String::new(), port: 80 };
    Line { namespace: "shop".into(), to, local: 30_123 }
}

fn kubectls(world: &proxies::World, set: &str) -> Kubectls {
    Kubectls {
        platform: world.platform.clone(),
        processes: world.processes.clone(),
        environment: world.environment.clone(),
        helm: None,
        set: Some(set.to_owned()),
    }
}

#[test]
fn one_that_ends_says_why() {
    let world = proxies::World::new(PLAIN);
    let contexts = world.contexts();
    let shop = contexts.get("shop").unwrap();
    let fails = |says: &str| {
        let program = world.program("own/kubectl", says);
        let kubectls = kubectls(&world, program.to_str().unwrap());
        kubectls.forwards(shop, &line(), &Cancel::new()).err().expect("it ends at once")
    };
    let busy = "error: unable to listen on any of the requested ports";
    assert_eq!(fails(busy), Failed::for_now(busy));
    assert!(fails("error: getting credentials: exec: executable aws failed").is_for_good);
    let none = kubectls(&world, "/nowhere/kubectl");
    assert!(none.forwards(shop, &line(), &Cancel::new()).err().unwrap().is_for_good);
}

#[cfg(unix)]
#[test]
fn it_is_told_one_pod_and_this_computer_alone() {
    use std::os::unix::fs::PermissionsExt;
    let world = proxies::World::new(PLAIN);
    let contexts = world.contexts();
    let shop = contexts.get("shop").unwrap();
    let (program, told) = (world.home.join("kubectl"), world.home.join("told"));
    let script = format!(
        "#!/bin/sh\nprintf '%s\\n' \"$@\" \"$KUBECONFIG\" > '{}'\n\
         echo 'Forwarding from 127.0.0.1:30123 -> 80'\nexec sleep 60\n",
        told.display()
    );
    std::fs::write(&program, script).unwrap();
    std::fs::set_permissions(&program, PermissionsExt::from_mode(0o755)).unwrap();
    let kubectls = kubectls(&world, program.to_str().unwrap());
    let forward = kubectls.forwards(shop, &line(), &Cancel::new()).expect("it listens");
    assert!(forward.is_running() && forward.pid() > 0);
    let told = std::fs::read_to_string(told).unwrap();
    let file = world.home.join("contexts");
    let wanted = [
        "--context=shop",
        "port-forward",
        "--namespace=shop",
        "--address=127.0.0.1",
        "pod/web-0",
        "30123:80",
        file.to_str().unwrap(),
    ];
    assert_eq!(told.lines().collect::<Vec<_>>(), wanted);
    forward.close();
    crate::ways::tests::until("it is over", || !forward.is_running());
}
