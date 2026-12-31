//! A compose project's services as a graph (Swift's `ComposeGraph`,
//! DOCK-N8): a node a service, an edge each `depends_on`, the services
//! nothing waits on to the right of those they wait for; each node its state
//! and published ports. Only for finding one's way: most stacks are a
//! handful of services.

use std::collections::{BTreeSet, HashMap, HashSet};

use crate::briefing::status_word;
use crate::compose::{ComposeProject, ComposeService};
use crate::models::ContainerSummary;
use crate::stats::PublishedPort;

/// How a node's dot is: Swift's `StatusDotKind`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Good,
    Pending,
    Failed,
    Idle,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub name: String,
    /// Its column: 0 for a service that waits for nothing, else one past the
    /// furthest of those it waits for.
    pub layer: usize,
    /// Its place in the column, by name.
    pub row: usize,
    pub kind: Kind,
    pub word: String,
    /// `8080→80`, as published now or as the files say.
    pub ports: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Edge {
    /// The service that waits…
    pub from: String,
    /// …for this one.
    pub to: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Graph {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
}

impl Graph {
    pub fn layers(&self) -> usize {
        self.nodes.iter().map(|it| it.layer + 1).max().unwrap_or(0)
    }

    /// The most nodes any column holds.
    pub fn rows(&self) -> usize {
        let mut counts: HashMap<usize, usize> = HashMap::new();
        for node in &self.nodes {
            *counts.entry(node.layer).or_default() += 1;
        }
        counts.into_values().max().unwrap_or(0)
    }

    pub fn node(&self, name: &str) -> Option<&Node> {
        self.nodes.iter().find(|it| it.name == name)
    }

    pub fn of(project: &ComposeProject, remote_host: Option<&str>) -> Graph {
        let names: HashSet<&str> = project.services.iter().map(|it| it.name.as_str()).collect();
        let mut waits: HashMap<&str, Vec<&str>> = HashMap::new();
        for service in &project.services {
            waits.entry(&service.name).or_insert_with(|| {
                service
                    .depends_on
                    .iter()
                    .map(String::as_str)
                    .filter(|it| names.contains(it))
                    .collect()
            });
        }
        let mut layer: HashMap<&str, usize> = HashMap::new();
        for service in &project.services {
            depth(&service.name, &waits, &mut layer, &mut Vec::new());
        }
        let mut columns: HashMap<usize, Vec<&ComposeService>> = HashMap::new();
        for service in &project.services {
            let column = layer.get(service.name.as_str()).copied().unwrap_or(0);
            columns.entry(column).or_default().push(service);
        }
        let mut nodes = Vec::new();
        for (column, mut members) in columns {
            members.sort_by(|a, b| a.name.cmp(&b.name));
            for (row, service) in members.into_iter().enumerate() {
                let (kind, word) = status(service, project.planned);
                nodes.push(Node {
                    name: service.name.clone(),
                    layer: column,
                    row,
                    kind,
                    word,
                    ports: ports(service, remote_host),
                });
            }
        }
        nodes.sort_by_key(|it| (it.layer, it.row));
        let mut edges: Vec<Edge> = project
            .services
            .iter()
            .flat_map(|service| {
                waits
                    .get(service.name.as_str())
                    .into_iter()
                    .flatten()
                    .map(|to| Edge { from: service.name.clone(), to: (*to).to_owned() })
            })
            .collect();
        edges.sort();
        Graph { nodes, edges }
    }
}

/// Depth by the longest chain below; a cycle (Compose refuses one, a label
/// can still say it) is cut where it closes.
fn depth<'a>(
    name: &'a str,
    waits: &HashMap<&'a str, Vec<&'a str>>,
    layer: &mut HashMap<&'a str, usize>,
    visiting: &mut Vec<&'a str>,
) -> usize {
    if let Some(known) = layer.get(name) {
        return *known;
    }
    if visiting.contains(&name) {
        return 0;
    }
    visiting.push(name);
    let below = waits
        .get(name)
        .into_iter()
        .flatten()
        .map(|it| depth(it, waits, layer, visiting) + 1)
        .max()
        .unwrap_or(0);
    visiting.pop();
    layer.insert(name, below);
    below
}

/// A container's dot and word, as Swift's `DockerStatusStyle.status`.
pub fn container_status(container: &ContainerSummary) -> (Kind, String) {
    let word = status_word(container);
    let kind = match word.as_str() {
        "Unhealthy" | "Dead" => Kind::Failed,
        it if it.starts_with("Exited with code") => Kind::Failed,
        "Running" => Kind::Good,
        "Stopped" => Kind::Idle,
        _ => Kind::Pending,
    };
    (kind, word)
}

/// The service's containers together, one-offs left out: any failed is red,
/// all running green, some or on the way orange, else grey.
pub fn status(service: &ComposeService, planned: bool) -> (Kind, String) {
    if planned {
        return (Kind::Idle, "Not created".into());
    }
    let states: Vec<(Kind, String)> =
        service.containers.iter().filter(|it| !it.is_one_off()).map(container_status).collect();
    if let Some(failed) = states.iter().find(|it| it.0 == Kind::Failed) {
        return failed.clone();
    }
    if states.is_empty() {
        return (Kind::Idle, "No container".into());
    }
    if states.iter().all(|it| it.0 == Kind::Good) {
        return (Kind::Good, "Running".into());
    }
    if states.iter().any(|it| it.0 == Kind::Good) {
        return (Kind::Pending, "Partly running".into());
    }
    if let Some(pending) = states.iter().find(|it| it.0 == Kind::Pending) {
        return pending.clone();
    }
    (Kind::Idle, "Stopped".into())
}

/// What it publishes: its containers' ports while there are any, else what
/// its files say.
pub fn ports(service: &ComposeService, remote_host: Option<&str>) -> Vec<String> {
    let live: BTreeSet<(i64, i64, String)> = service
        .containers
        .iter()
        .flat_map(|it| PublishedPort::of(it.ports.as_deref().unwrap_or_default(), remote_host))
        .map(|it| (it.host_port, it.container_port, it.proto))
        .collect();
    let mut said: Vec<String> = Vec::new();
    if !live.is_empty() {
        for (host, container, proto) in live {
            let proto = if proto == "tcp" { String::new() } else { format!("/{proto}") };
            let text = format!("{host}→{container}{proto}");
            if !said.contains(&text) {
                said.push(text);
            }
        }
        return said;
    }
    for port in service.spec.iter().flat_map(|it| &it.ports) {
        if port.published.is_some() && !said.contains(&port.label()) {
            said.push(port.label());
        }
    }
    said
}
