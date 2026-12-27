//! What a pod's spec names, and where a rule sends to.

use serde_json::Value;

use super::Root;
use crate::object::{each, said, text, whole};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Use {
    pub kind: &'static str,
    pub name: String,
    /// Every way it is used.
    pub how: Vec<String>,
    /// The pod starts without it.
    pub is_optional: bool,
}

/// The most that are looked for: no pod names as many.
const MOST: usize = 200;

pub(super) fn template(root: Root, object: &Value) -> &Value {
    match root {
        Root::Pod => object,
        Root::CronJob => &object["spec"]["jobTemplate"]["spec"]["template"],
        _ => &object["spec"]["template"],
    }
}

/// The ConfigMaps, Secrets, claims and the account that a pod's spec names, each once.
pub(super) fn all(spec: &Value) -> Vec<Use> {
    let mut found = Vec::<Use>::new();
    let mut add = |kind, of: &Value, key: &str, how: &str| {
        let Some(name) = text(&of[key]) else { return };
        let is_optional = of["optional"] == true;
        if let Some(one) = found.iter_mut().find(|it| it.kind == kind && it.name == name) {
            if !one.how.iter().any(|it| it == how) {
                one.how.push(how.into());
            }
            one.is_optional &= is_optional;
        } else if found.len() < MOST {
            found.push(Use { kind, name: name.into(), how: vec![how.into()], is_optional });
        }
    };
    for volume in each(&spec["volumes"]) {
        let how = format!("volume {}", said(&volume["name"]));
        add("ConfigMap", &volume["configMap"], "name", &how);
        add("Secret", &volume["secret"], "secretName", &how);
        add("PersistentVolumeClaim", &volume["persistentVolumeClaim"], "claimName", &how);
        for source in each(&volume["projected"]["sources"]) {
            add("ConfigMap", &source["configMap"], "name", &how);
            add("Secret", &source["secret"], "name", &how);
        }
    }
    for container in each(&spec["initContainers"]).chain(each(&spec["containers"])) {
        for source in each(&container["envFrom"]) {
            add("ConfigMap", &source["configMapRef"], "name", "envFrom");
            add("Secret", &source["secretRef"], "name", "envFrom");
        }
        for variable in each(&container["env"]) {
            let how = format!("env {}", said(&variable["name"]));
            add("ConfigMap", &variable["valueFrom"]["configMapKeyRef"], "name", &how);
            add("Secret", &variable["valueFrom"]["secretKeyRef"], "name", &how);
        }
    }
    for pull in each(&spec["imagePullSecrets"]) {
        add("Secret", pull, "name", "imagePullSecrets");
    }
    let account = text(&spec["serviceAccountName"]).or_else(|| text(&spec["serviceAccount"]));
    let account = serde_json::json!({ "name": account.unwrap_or("default") });
    add("ServiceAccount", &account, "name", "serviceAccount");
    let order = ["ConfigMap", "Secret", "PersistentVolumeClaim", "ServiceAccount"];
    found.sort_by_key(|it| order.iter().position(|kind| *kind == it.kind));
    found
}

/// The names of a StatefulSet's claim templates.
pub(super) fn claims(root: Root, object: &Value) -> Vec<&str> {
    let templates = each(&object["spec"]["volumeClaimTemplates"]);
    let names = templates.filter_map(|it| text(&it["metadata"]["name"]));
    if root == Root::StatefulSet { names.collect() } else { Vec::new() }
}

/// Where a rule sends: a Service, and its port by number or name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Backend {
    pub service: String,
    pub port: Option<String>,
    /// `shop.acme.example/api → 8080`.
    pub words: String,
}

impl Backend {
    fn new(service: &str, port: Option<String>, place: &str) -> Self {
        let to = port.as_ref().map(|it| format!(" → {it}")).unwrap_or_default();
        Self { service: service.into(), port, words: format!("{place}{to}") }
    }
}

pub(super) fn backends(kind: &str, object: &Value) -> Vec<Backend> {
    let spec = &object["spec"];
    let mut all = Vec::new();
    if kind == "HTTPRoute" {
        for rule in each(&spec["rules"]) {
            let paths = each(&rule["matches"]).filter_map(|it| text(&it["path"]["value"]));
            let place = paths.collect::<Vec<_>>().join(", ");
            let place = if place.is_empty() { "/" } else { &place };
            for to in each(&rule["backendRefs"]) {
                let is_service = text(&to["group"]).is_none()
                    && text(&to["kind"]).is_none_or(|kind| kind == "Service");
                if let Some(name) = text(&to["name"]).filter(|_| is_service) {
                    all.push(Backend::new(
                        name,
                        whole(&to["port"]).map(|it| it.to_string()),
                        place,
                    ));
                }
            }
        }
        return all;
    }
    let mut add = |backend: &Value, place: &str| {
        let service = &backend["service"];
        let Some(name) = text(&service["name"]) else { return };
        let port = &service["port"];
        let port = whole(&port["number"])
            .map(|it| it.to_string())
            .or_else(|| Some(text(&port["name"])?.into()));
        all.push(Backend::new(name, port, place));
    };
    add(&spec["defaultBackend"], "default");
    for rule in each(&spec["rules"]) {
        let host = text(&rule["host"]).unwrap_or("*");
        for path in each(&rule["http"]["paths"]) {
            let place = format!("{host}{}", text(&path["path"]).unwrap_or("/"));
            add(&path["backend"], &place);
        }
    }
    all
}

/// The Secrets that an Ingress has its certificates from.
pub(super) fn certificates(ingress: &Value) -> Vec<&str> {
    let mut names = Vec::new();
    for name in each(&ingress["spec"]["tls"]).filter_map(|it| text(&it["secretName"])) {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

pub(super) fn has_port(service: &Value, port: &str) -> bool {
    each(&service["spec"]["ports"])
        .any(|it| it["name"] == port || whole(&it["port"]).is_some_and(|it| it.to_string() == port))
}

/// `80/TCP, 443/TCP`.
pub(super) fn ports(service: &Value) -> Option<String> {
    let port = |it: &Value| {
        Some(format!("{}/{}", whole(&it["port"])?, text(&it["protocol"]).unwrap_or("TCP")))
    };
    let ports: Vec<_> = each(&service["spec"]["ports"]).filter_map(port).collect();
    (!ports.is_empty()).then(|| ports.join(", "))
}

/// What a route's gateways say of it, or the one called `gateway`: `None` where none does.
pub(super) fn accepted(route: &Value, gateway: Option<&str>) -> Option<Result<(), String>> {
    let is_its = |it: &&Value| gateway.is_none_or(|name| it["parentRef"]["name"] == name);
    let mut parents = each(&route["status"]["parents"]).filter(is_its).peekable();
    parents.peek()?;
    let refused = parents.flat_map(|it| each(&it["conditions"])).find(|it| {
        matches!(it["type"].as_str(), Some("Accepted" | "ResolvedRefs")) && it["status"] == "False"
    });
    Some(refused.map_or(Ok(()), |it| {
        let kind = text(&it["type"]).unwrap_or_default();
        Err(format!("{kind}: {}", text(&it["reason"]).unwrap_or("False")))
    }))
}
