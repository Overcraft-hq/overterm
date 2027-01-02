//! What a made-up server says of what it serves, in both ways it can be said.

use serde_json::{Value, json};

/// One kind in one version.
#[derive(Clone)]
pub struct Resource {
    pub plural: &'static str,
    pub name: &'static str,
    pub namespaced: bool,
    pub short: &'static [&'static str],
    pub categories: &'static [&'static str],
    pub verbs: &'static [&'static str],
    /// Each with what may be done with it.
    pub subresources: &'static [(&'static str, &'static [&'static str])],
}

#[derive(Clone)]
pub struct Version {
    pub name: &'static str,
    pub is_down: bool,
    pub resources: Vec<Resource>,
}

#[derive(Clone)]
pub struct Group {
    pub name: &'static str,
    /// As the server prefers them, but in the older way that is said apart.
    pub versions: Vec<Version>,
}

#[derive(Clone)]
pub struct Api {
    pub is_aggregated: bool,
    pub minor: &'static str,
    /// The core group is the first, and has no name.
    pub groups: Vec<Group>,
}

pub const ALL: &[&str] =
    &["create", "delete", "deletecollection", "get", "list", "patch", "update", "watch"];

pub fn resource(
    plural: &'static str,
    name: &'static str,
    short: &'static [&'static str],
) -> Resource {
    Resource {
        plural,
        name,
        namespaced: true,
        short,
        categories: &[],
        verbs: ALL,
        subresources: &[],
    }
}

pub fn version(name: &'static str, resources: Vec<Resource>) -> Version {
    Version { name, is_down: false, resources }
}

/// A small cluster with some of what is hard: two `events`, a kind that only an
/// alpha version has, measurements from a server of their own.
pub fn acme() -> Api {
    let pods = Resource {
        categories: &["all"],
        subresources: &[
            ("log", &["get"]),
            ("exec", &["create", "get"]),
            ("status", &["get", "patch"]),
        ],
        ..resource("pods", "Pod", &["po"])
    };
    let nodes = Resource {
        namespaced: false,
        subresources: &[("proxy", &["get"])],
        ..resource("nodes", "Node", &["no"])
    };
    let bindings = Resource { verbs: &["create"], ..resource("bindings", "Binding", &[]) };
    let deployments = Resource {
        categories: &["all"],
        subresources: &[("scale", &["get", "patch", "update"])],
        ..resource("deployments", "Deployment", &["deploy"])
    };
    let definitions = Resource {
        namespaced: false,
        ..resource("customresourcedefinitions", "CustomResourceDefinition", &["crd", "crds"])
    };
    let measured = Resource { verbs: &["get", "list"], ..resource("pods", "PodMetrics", &[]) };
    let group = |name, versions| Group { name, versions };
    Api {
        is_aggregated: true,
        minor: "34",
        groups: vec![
            group(
                "",
                vec![version(
                    "v1",
                    vec![bindings, resource("events", "Event", &["ev"]), pods, nodes],
                )],
            ),
            group("apps", vec![version("v1", vec![deployments])]),
            group("events.k8s.io", vec![version("v1", vec![resource("events", "Event", &["ev"])])]),
            group(
                "gateway.acme.example",
                vec![
                    version("v1", vec![resource("gateways", "Gateway", &["gtw"])]),
                    version(
                        "v1alpha2",
                        vec![
                            resource("gateways", "Gateway", &["gtw"]),
                            resource("tcproutes", "TCPRoute", &[]),
                        ],
                    ),
                ],
            ),
            group("apiextensions.k8s.io", vec![version("v1", vec![definitions])]),
            group("metrics.k8s.io", vec![version("v1beta1", vec![measured])]),
        ],
    }
}

/// The same with the doors that lead in.
pub fn acme_with_ingresses() -> Api {
    let mut api = acme();
    let kinds = vec![resource("ingresses", "Ingress", &["ing"])];
    api.groups.push(Group { name: "networking.k8s.io", versions: vec![version("v1", kinds)] });
    api
}

/// The same with what runs once, what runs by the clock, and the namespaces.
pub fn acme_with_jobs() -> Api {
    let mut api = acme();
    let kinds = vec![resource("cronjobs", "CronJob", &["cj"]), resource("jobs", "Job", &[])];
    api.groups.push(Group { name: "batch", versions: vec![version("v1", kinds)] });
    let namespaces = Resource { namespaced: false, ..resource("namespaces", "Namespace", &["ns"]) };
    api.group("").versions[0].resources.push(namespaces);
    api
}

impl Api {
    /// The same, where a pod gets another CPU and memory while it runs.
    pub fn that_resizes(mut self) -> Self {
        let pods = self.group("").versions[0].resources.iter_mut().find(|it| it.plural == "pods");
        pods.expect("it has pods").subresources = &[
            ("log", &["get"]),
            ("exec", &["create", "get"]),
            ("status", &["get", "patch"]),
            ("resize", &["get", "patch", "update"]),
        ];
        self
    }

    pub fn group(&mut self, name: &str) -> &mut Group {
        self.groups.iter_mut().find(|group| group.name == name).expect("a group it has")
    }

    /// What it answers to a GET of `path`, and whether that says it is down.
    pub fn answer(&self, path: &str, accept: &str) -> (u16, Value) {
        let is_aggregated = self.is_aggregated && accept.contains("as=APIGroupDiscoveryList");
        let (core, others) = self.groups.split_first().expect("the core group");
        let parts: Vec<_> = path.trim_start_matches('/').split('/').collect();
        match parts[..] {
            ["version"] => {
                let full = format!("v1.{}.2-acme", self.minor.trim_end_matches('+'));
                (200, json!({"major": "1", "minor": self.minor, "gitVersion": full}))
            }
            ["api"] if is_aggregated => (200, aggregated(std::slice::from_ref(core))),
            ["apis"] if is_aggregated => (200, aggregated(others)),
            ["api"] => (200, json!({"kind": "APIVersions", "versions": ["v1"]})),
            ["apis"] => {
                let groups: Vec<_> = others.iter().map(named).collect();
                (200, json!({"kind": "APIGroupList", "groups": groups}))
            }
            ["api", version] => list(core, version),
            ["apis", group, version] => others
                .iter()
                .find(|has| has.name == group)
                .map_or((404, Value::Null), |group| list(group, version)),
            _ => (404, Value::Null),
        }
    }
}

fn aggregated(groups: &[Group]) -> Value {
    let resource = |has: &Resource| {
        let subresources: Vec<_> = has
            .subresources
            .iter()
            .map(|(name, verbs)| json!({"subresource": name, "responseKind": {"kind": "X"}, "verbs": verbs}))
            .collect();
        json!({"resource": has.plural, "responseKind": {"group": "", "version": "", "kind": has.name},
            "scope": if has.namespaced { "Namespaced" } else { "Cluster" }, "singularResource": has.name.to_lowercase(),
            "verbs": has.verbs, "shortNames": has.short, "categories": has.categories, "subresources": subresources})
    };
    let version = |has: &Version| {
        let resources: Vec<_> = has.resources.iter().map(resource).collect();
        // One that is down still says what it had when it last answered.
        json!({"version": has.name, "resources": resources, "freshness": if has.is_down { "Stale" } else { "Current" }})
    };
    let items: Vec<_> = groups
        .iter()
        .map(|group| {
            let versions: Vec<_> = group.versions.iter().map(version).collect();
            json!({"metadata": {"name": group.name, "creationTimestamp": null}, "versions": versions})
        })
        .collect();
    json!({"kind": "APIGroupDiscoveryList", "apiVersion": "apidiscovery.k8s.io/v2", "metadata": {}, "items": items})
}

/// A group in the older way: its versions in any order, the preferred one apart.
fn named(group: &Group) -> Value {
    let version = |has: &Version| json!({"groupVersion": format!("{}/{}", group.name, has.name), "version": has.name});
    let versions: Vec<_> = group.versions.iter().rev().map(version).collect();
    json!({"name": group.name, "versions": versions, "preferredVersion": version(&group.versions[0])})
}

fn list(group: &Group, version: &str) -> (u16, Value) {
    let Some(has) = group.versions.iter().find(|has| has.name == version) else {
        return (404, Value::Null);
    };
    if has.is_down {
        return (
            503,
            json!({"kind": "Status", "code": 503, "message": "the server is currently unable to handle the request"}),
        );
    }
    let mut resources = Vec::new();
    for has in &has.resources {
        // A subresource may come before what it is of.
        for (name, verbs) in has.subresources {
            resources.push(json!({"name": format!("{}/{name}", has.plural), "singularName": "", "namespaced": has.namespaced, "kind": "X", "verbs": verbs}));
        }
        resources.push(json!({"name": has.plural, "singularName": has.name.to_lowercase(), "namespaced": has.namespaced, "kind": has.name,
            "verbs": has.verbs, "shortNames": has.short, "categories": has.categories}));
    }
    let of = if group.name.is_empty() {
        version.to_owned()
    } else {
        format!("{}/{version}", group.name)
    };
    (200, json!({"kind": "APIResourceList", "groupVersion": of, "resources": resources}))
}
