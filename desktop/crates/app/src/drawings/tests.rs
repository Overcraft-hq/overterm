use overterm_docker::compose::ComposeConfig;
use overterm_kube_detail::object::Link;
use overterm_kube_detail::tree::{Health, Node};
use serde_json::{Value, json};

use super::*;

/// Each box by its lines, with where it comes from; then the arrows by the boxes' names.
fn said(it: &Diagram) -> (Vec<String>, Vec<String>) {
    let boxes = it.boxes().iter().map(|it| {
        let link = it.link.as_ref().map(|it| format!(" <{it}>"));
        it.lines.join(" | ") + &link.unwrap_or_default()
    });
    let name = |id: &str| it.boxes().iter().find(|it| it.id == id).unwrap().lines[0].clone();
    let arrows = it.arrows().iter().map(|it| {
        let label = it.label.as_ref().map(|it| format!(" ({it})"));
        format!("{} -> {}{}", name(&it.from), name(&it.to), label.unwrap_or_default())
    });
    (boxes.collect(), arrows.collect())
}

fn change(address: &str, actions: &[&str], more: &Value) -> Value {
    let kind = address.rsplit('.').nth(1).unwrap();
    let name = address.rsplit('.').next().unwrap().split('[').next().unwrap();
    let mut it = json!({
        "address": address, "mode": "managed", "type": kind, "name": name,
        "provider_name": "registry.terraform.io/acme/acme",
        "change": { "actions": actions, "before": null, "after": null, "after_unknown": {} },
    });
    it.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    it
}

fn read(changes: &[Value], configuration: &Value) -> Plan {
    let plan = json!({
        "format_version": "1.2", "terraform_version": "1.9.0", "complete": true,
        "resource_changes": changes, "configuration": { "root_module": configuration },
    });
    Plan::read(plan.to_string().as_bytes()).unwrap()
}

fn block(address: &str, reads: &[&str]) -> Value {
    json!({ "address": address, "mode": "managed",
        "expressions": { "on": { "references": reads } } })
}

#[test]
fn a_plan_is_what_it_changes_and_what_that_reads() {
    let inner = json!({ "resources": [
        block("acme_net.a", &["acme_zone.a.id", "acme_zone.a"]), block("acme_zone.a", &["var.x"]),
    ] });
    let configuration = json!({
        "resources": [
            block("acme_app.web", &["acme_disk.data[0].id", "acme_disk.data", "acme_app.we", "data.acme_key.k"]),
            block("acme_disk.data", &["acme_same.x.id"]),
        ],
        "module_calls": { "net": { "module": inner } },
    });
    let none = json!({});
    let changes = [
        change(
            "acme_app.web",
            &["delete", "create"],
            &json!({ "previous_address": "acme_app.old" }),
        ),
        change("acme_disk.data[0]", &["create"], &none),
        change("acme_disk.data[1]", &["update"], &none),
        change("acme_same.x", &["no-op"], &none),
        change("module.net.acme_net.a", &["create"], &json!({ "module_address": "module.net" })),
        change("module.net.acme_zone.a", &["delete"], &json!({ "module_address": "module.net" })),
    ];
    let drawn = plan(&read(&changes, &configuration), "envs/dev", "blue").unwrap();
    assert_eq!(drawn.title, "Terraform plan envs/dev @blue");
    let (boxes, arrows) = said(&drawn);
    assert_eq!(
        boxes,
        [
            "acme_app.web | replace · moved from acme_app.old",
            "acme_disk.data[0] | create",
            "acme_disk.data[1] | update",
            "module.net.acme_net.a | create",
            "module.net.acme_zone.a | delete",
        ]
    );
    assert_eq!(
        arrows,
        [
            "acme_app.web -> acme_disk.data[0]",
            "acme_app.web -> acme_disk.data[1]",
            "module.net.acme_net.a -> module.net.acme_zone.a",
        ]
    );
    let same = read(&changes[3..4], &configuration);
    assert!(plan(&same, "", "default").is_none());
    let top = plan(&read(&changes[..1], &configuration), "", "default").unwrap();
    assert_eq!(top.title, "Terraform plan @default");
}

/// What a value says is in no box.
#[test]
fn a_plans_values_are_not_drawn() {
    let change = change(
        "acme_app.web",
        &["create"],
        &json!({ "change": {
        "actions": ["create"], "before": null, "after_unknown": {},
        "after": { "password": "hunter22", "size": "giant" }, "after_sensitive": { "password": true },
    } }),
    );
    let drawn = plan(&read(&[change], &json!({})), ".", "default").unwrap();
    let all = format!("{drawn:?}");
    assert!(!all.contains("hunter22") && !all.contains("giant"), "{all}");
}

fn node(kind: &str, name: &str, relation: Relation, children: Vec<Node>) -> Node {
    Node {
        kind: kind.into(),
        name: name.into(),
        link: Some(Link::new("v1", kind, Some("shop"), name)),
        relation,
        how: Some("env PASSWORD of hunter22".into()),
        health: Health::Good,
        status: Some("the cluster says hunter22".into()),
        children,
    }
}

#[test]
fn a_tree_is_drawn_by_kinds_and_names_alone() {
    let mut app = node("Container", "app", Relation::Container, vec![]);
    app.link = None;
    let pod = node("Pod", "cart-7-a", Relation::Owns, vec![app]);
    let set = node("ReplicaSet", "cart-7", Relation::Owns, vec![pod]);
    let mut secret = node("Secret", "keys", Relation::Uses, vec![]);
    secret.health = Health::Missing;
    let route = node("Ingress", "shop", Relation::Routes, vec![]);
    let service = node("Service", "cart", Relation::Selects, vec![route]);
    let root = node("Deployment", "cart", Relation::Root, vec![set, secret, service]);
    let drawn = tree(&Tree { root, notes: vec!["hunter22".into()] });
    assert_eq!(drawn.title, "Kubernetes: Deployment cart");
    let (boxes, arrows) = said(&drawn);
    assert_eq!(
        boxes,
        [
            "Deployment cart | Healthy · shop",
            "ReplicaSet cart-7 | Healthy · shop",
            "Pod cart-7-a | Healthy · shop",
            "Container app | Healthy",
            "Secret keys | Missing · shop",
            "Service cart | Healthy · shop",
            "Ingress shop | Healthy · shop",
        ]
    );
    assert_eq!(
        arrows,
        [
            "Deployment cart -> ReplicaSet cart-7",
            "ReplicaSet cart-7 -> Pod cart-7-a",
            "Pod cart-7-a -> Container app",
            "Deployment cart -> Secret keys (uses)",
            "Deployment cart -> Service cart (selects)",
            "Service cart -> Ingress shop (routes)",
        ]
    );
    assert!(!format!("{drawn:?}").contains("hunter22"));
}

const COMPOSE: &str = "name: shop\n\n# services: none yet\nservices:\n  # web: not here\n  web:\n    image: nginx\n    depends_on: [db, api]\n  \"db\":\n    image: postgres\n  api:\n    build: ./api\nvolumes:\n  data:\n";

#[test]
fn a_stack_is_its_services_and_what_they_wait_for() {
    let folder = tempfile::tempdir().unwrap();
    let checkout = folder.path().join("shop");
    std::fs::create_dir(&checkout).unwrap();
    std::fs::write(checkout.join("compose.yaml"), COMPOSE.replace('\n', "\r\n")).unwrap();
    let config = json!({ "name": "shop", "services": {
        "web": { "image": "nginx", "depends_on": { "db": {}, "api": {} },
            "ports": [{ "target": 80, "published": "8080", "protocol": "tcp" }],
            "environment": { "PASSWORD": "hunter22" } },
        "db": { "image": "postgres" },
        "api": { "build": { "context": "/work/shop/api" } },
    } });
    let config = ComposeConfig::parse(&config.to_string()).unwrap();
    let mut project = config.project("/work/shop");
    let (boxes, arrows) = said(&stack(&project, &BTreeMap::new()));
    assert_eq!(boxes.len(), 3, "{boxes:?}");
    assert!(boxes.contains(&"api | built from ./api".to_owned()), "{boxes:?}");
    assert!(boxes.iter().any(|it| it.starts_with("web | nginx | 8080")), "{boxes:?}");
    assert_eq!(arrows, ["web -> api (depends on)", "web -> db (depends on)"]);

    // Each links to its line in the checkout's file.
    project.working_dir = Some(checkout.to_string_lossy().into_owned());
    let links = lines(&project, &checkout);
    let all: Vec<_> = links.iter().map(|(name, line)| format!("{name} {line}")).collect();
    assert_eq!(all, ["api compose.yaml:11", "db compose.yaml:9", "web compose.yaml:6"]);
    let drawn = stack(&project, &links);
    assert_eq!(drawn.title, "Compose: shop");
    assert!(said(&drawn).0.contains(&"db | postgres <compose.yaml:9>".to_owned()));
    assert!(!format!("{drawn:?}").contains("hunter22"));

    // One outside the checkout isn't read.
    let elsewhere = folder.path().join("other.yaml");
    std::fs::write(&elsewhere, COMPOSE).unwrap();
    project.config_files = vec![elsewhere.to_string_lossy().into_owned()];
    assert!(lines(&project, &checkout).is_empty());
}

#[test]
fn a_service_is_found_only_under_services() {
    assert_eq!(line_of("web", COMPOSE), Some(6));
    assert_eq!(line_of("db", COMPOSE), Some(9));
    for not in ["data", "image", "shop", "none"] {
        assert_eq!(line_of(not, COMPOSE), None, "{not}");
    }
    assert_eq!(line_of("web", "web:\n  image: a\n"), None);
}
