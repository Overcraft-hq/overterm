//! What is reached, by whom and where.

use std::fmt::Write as _;

use serde_json::Value;

use super::{Item, Overview, Tone};
use crate::object::{Link, each, is_empty, map, said, selector, text, texts, whole};

/// What reading a policy doesn't say.
pub const SCOPE: &str = "Only standard NetworkPolicies (networking.k8s.io/v1) are read. Cilium, \
                     Calico and other plugins' policies, a service mesh's, and whether this \
                     cluster's network plugin enforces NetworkPolicy at all are not — the \
                     cluster may allow or block more than this says.";

/// Where a load balancer answers.
fn addresses(status: &Value) -> Vec<&str> {
    each(&status["loadBalancer"]["ingress"])
        .filter_map(|it| text(&it["hostname"]).or_else(|| text(&it["ip"])))
        .collect()
}

impl Overview {
    pub(super) fn service(&mut self, object: &Value) {
        let (spec, status) = (&object["spec"], &object["status"]);
        let sort = text(&spec["type"]).unwrap_or("ClusterIP");
        self.fact(Item::new("Type", sort));
        let mut own = texts(&spec["clusterIPs"]);
        if own.is_empty() {
            own.extend(text(&spec["clusterIP"]));
        }
        if !own.is_empty() {
            self.fact(Item::new("Cluster IP", own.join(", ")).mono());
        }
        if let Some(name) = text(&spec["externalName"]) {
            self.fact(Item::new("External name", name).mono());
        }
        let outside = [texts(&spec["externalIPs"]), addresses(status)].concat();
        if !outside.is_empty() {
            self.fact(Item::new("External", outside.join(", ")).mono());
        } else if sort == "LoadBalancer" {
            self.fact(Item::new("External", "pending").tone(Tone::Waiting));
        }
        if spec["sessionAffinity"] != "None" {
            self.fact_of("Session affinity", &spec["sessionAffinity"]);
        }
        let port = |port: &Value| {
            let number = whole(&port["port"]).map_or_else(|| "?".into(), |it| it.to_string());
            let mut words = format!("{number}/{}", text(&port["protocol"]).unwrap_or("TCP"));
            if !port["targetPort"].is_null() {
                let _ = write!(words, " → {}", said(&port["targetPort"]));
            }
            if let Some(node) = whole(&port["nodePort"]) {
                let _ = write!(words, " · node port {node}");
            }
            Item::new(text(&port["name"]).unwrap_or("port"), words).mono().port(port)
        };
        self.section_of("Ports", each(&spec["ports"]).map(port).collect());
        match selector(&spec["selector"]) {
            Some(selector) => {
                self.section_of("Selector", vec![Item::new("Selector", selector).mono()]);
                self.pods = Some(spec["selector"].clone());
            }
            None if sort != "ExternalName" => {
                let words = "none: its endpoints are kept by hand";
                self.fact(Item::new("Selector", words).tone(Tone::Dim));
            }
            None => {}
        }
    }

    pub(super) fn ingress(&mut self, object: &Value) {
        let namespace = object["metadata"]["namespace"].as_str();
        let spec = &object["spec"];
        self.fact_of("Class", &spec["ingressClassName"]);
        let addresses = addresses(&object["status"]);
        self.fact(if addresses.is_empty() {
            Item::new("Address", "none yet").tone(Tone::Waiting)
        } else {
            Item::new("Address", addresses.join(", ")).mono()
        });
        let to = |label: String, backend: &Value| {
            let (service, other) = (&backend["service"], &backend["resource"]);
            let item = if let Some(name) = text(&service["name"]) {
                let port = &service["port"];
                let port = if port["name"].is_null() { &port["number"] } else { &port["name"] };
                let port = if port.is_null() { String::new() } else { format!(":{}", said(port)) };
                let link = Link::new("v1", "Service", namespace, name);
                Item::new(label, format!("{name}{port}")).link(Some(link))
            } else if other.is_object() {
                Item::new(label, format!("{}/{}", said(&other["kind"]), said(&other["name"])))
            } else {
                Item::new(label, "")
            };
            item.mono()
        };
        let mut rules = Vec::new();
        for rule in each(&spec["rules"]) {
            let host = text(&rule["host"]).unwrap_or("*");
            for path in each(&rule["http"]["paths"]) {
                let label = format!("{host}{}", text(&path["path"]).unwrap_or("/"));
                rules.push(to(label, &path["backend"]).detail(text(&path["pathType"])));
            }
        }
        if spec["defaultBackend"].is_object() {
            rules.push(to("default".into(), &spec["defaultBackend"]));
        }
        self.section_of("Rules", rules);
        let tls = |entry: &Value| {
            let label = text(&entry["secretName"]).unwrap_or("TLS");
            Item::new(label, texts(&entry["hosts"]).join(", ")).mono()
        };
        self.section_of("TLS", each(&spec["tls"]).map(tls).collect());
    }

    /// Which pods it applies to, which ways it closes, and each rule in words.
    pub(super) fn network_policy(&mut self, object: &Value) {
        let spec = &object["spec"];
        let Some(namespace) = object["metadata"]["namespace"].as_str() else { return };
        let pods = &spec["podSelector"];
        self.fact(match selector(pods) {
            _ if is_all(pods) => Item::new("Applies to", format!("every pod in {namespace}")),
            None => {
                let words = "pods by a selector Overterm can't read";
                Item::new("Applies to", words).tone(Tone::Bad)
            }
            Some(selector) => {
                Item::new("Applies to", format!("pods {selector} in {namespace}")).mono()
            }
        });
        if selector(pods).is_some() || is_all(pods) {
            self.pods = Some(pods.clone());
        }
        // Without a list of its own a policy is for what comes in, and for what goes out
        // where it has rules for that.
        let types = &spec["policyTypes"];
        let is_for = |name: &str, usual: bool| {
            if types.is_array() { texts(types).contains(&name) } else { usual }
        };
        let (in_, out) = (is_for("Ingress", true), is_for("Egress", !spec["egress"].is_null()));
        let words = match (in_, out) {
            (true, true) => "ingress and egress",
            (true, false) => "ingress",
            (false, true) => "egress",
            (false, false) => "nothing: it lists no policy type",
        };
        self.fact(
            Item::new("Isolates", words).tone_if(!in_ && !out, Tone::Dim).detail(Some(SCOPE)),
        );
        for (is_shown, key, title, none) in [
            (in_, "ingress", "Ingress: who may reach them", "nothing may reach these pods"),
            (
                out,
                "egress",
                "Egress: where they may reach",
                "these pods may reach nothing (DNS included)",
            ),
        ] {
            if !is_shown {
                continue;
            }
            let way = if key == "ingress" { "from" } else { "to" };
            let mut items: Vec<_> = each(&spec[key])
                .enumerate()
                .map(|(at, rule)| {
                    let ports = format!("on {}", ports(&rule["ports"]));
                    let words = format!("{way} {}", peers(&rule[way], namespace));
                    Item::new(format!("Rule {}", at + 1), words).detail(Some(ports))
                })
                .collect();
            if items.is_empty() {
                items.push(Item::new("No rule", none).tone(Tone::Waiting));
            }
            self.section_of(title, items);
        }
    }
}

/// Whether a selector picks everything there is.
pub(crate) fn is_all(selector: &Value) -> bool {
    is_empty(&selector["matchLabels"]) && list(&selector["matchExpressions"]).next().is_none()
}

/// All of a list, for one that can't be read allows nothing: an empty list allows all.
pub(crate) fn list(list: &Value) -> std::slice::Iter<'_, Value> {
    list.as_array().map_or(&[][..], Vec::as_slice).iter()
}

pub(crate) fn peers(peers: &Value, namespace: &str) -> String {
    let all: Vec<_> = list(peers).map(|it| peer(it, namespace)).collect();
    if all.is_empty() { "every pod and address".into() } else { all.join("; ") }
}

fn peer(peer: &Value, namespace: &str) -> String {
    const UNREADABLE: &str = "a peer Overterm can't read (allows nothing here)";
    let block = &peer["ipBlock"];
    if block.is_object() {
        let Some(cidr) = text(&block["cidr"]) else { return UNREADABLE.into() };
        let except = texts(&block["except"]).join(", ");
        let except = if except.is_empty() { except } else { format!(" except {except}") };
        return format!("addresses {cidr}{except}");
    }
    let (pods, spaces) = (&peer["podSelector"], &peer["namespaceSelector"]);
    if !pods.is_object() && !spaces.is_object() {
        return UNREADABLE.into();
    }
    let words = |of: &Value| {
        if is_all(of) { Some(None) } else { selector(of).map(Some) }
    };
    let (Some(some), Some(within)) = (words(pods), words(spaces)) else {
        return UNREADABLE.into();
    };
    let some = some.map_or_else(|| "every pod".to_owned(), |it| format!("pods {it}"));
    if !spaces.is_object() {
        return format!("{some} in {namespace}");
    }
    let within = within.map_or_else(|| "every namespace".into(), |it| format!("namespaces {it}"));
    format!("{some} in {within}")
}

pub(crate) fn ports(ports: &Value) -> String {
    let one = |port: &Value| {
        let of = text(&port["protocol"]).unwrap_or("TCP");
        if port["port"].is_null() {
            return format!("any {of} port");
        }
        let number = said(&port["port"]);
        match whole(&port["endPort"]) {
            Some(end) => format!("{of} {number}-{end}"),
            None => format!("{of} {number}"),
        }
    };
    let all: Vec<_> = list(ports).map(one).collect();
    if all.is_empty() { "every port".into() } else { all.join(", ") }
}

/// The webhooks of a configuration: whom each one calls, for what, and what happens when
/// it doesn't answer.
impl Overview {
    pub(super) fn webhooks(&mut self, object: &Value) {
        for hook in each(&object["webhooks"]) {
            let mut items = Vec::new();
            let (service, url) = (&hook["clientConfig"]["service"], &hook["clientConfig"]["url"]);
            if let Some(name) = text(&service["name"]) {
                let namespace = text(&service["namespace"]);
                let within = namespace.map(|it| format!("{it}/")).unwrap_or_default();
                let item = Item::new("Calls", format!("Service {within}{name}"))
                    .link(Some(Link::new("v1", "Service", namespace, name)));
                items.push(item.detail(text(&service["path"])));
            } else if let Some(url) = text(url) {
                items.push(Item::new("Calls", super::other::shown(url, &["url"])).mono());
            }
            let refuses = hook["failurePolicy"] != "Ignore";
            let words = if refuses { "the request is refused" } else { "the request goes on" };
            items.push(Item::new("When it fails", words).tone_if(refuses, Tone::Waiting));
            for rule in each(&hook["rules"]) {
                let words = |key: &str| {
                    let words = texts(&rule[key]).into_iter();
                    words.map(|it| if it.is_empty() { "core" } else { it }).collect::<Vec<_>>()
                };
                let item = Item::new(words("operations").join(", "), words("resources").join(", "));
                items.push(item.detail(Some(format!("in {}", words("apiGroups").join(", ")))));
            }
            let within = selector(&hook["namespaceSelector"]);
            items.extend(within.map(|it| Item::new("Namespaces", it).mono()));
            if let Some(waits) = whole(&hook["timeoutSeconds"]) {
                items.push(Item::new("Waits", format!("{waits} s")));
            }
            self.section_of(text(&hook["name"]).unwrap_or("Webhook"), items);
        }
    }
}

/// A node's labels that say its role: `node-role.kubernetes.io/control-plane`.
pub(super) fn roles(labels: &Value) -> Vec<&str> {
    let mut roles: Vec<_> =
        map(labels).filter_map(|it| it.0.strip_prefix("node-role.kubernetes.io/")).collect();
    roles.sort_unstable();
    roles
}
