//! What an object belongs together with: down to what it owns, a Deployment's ReplicaSets,
//! their pods, their containers; and across to what its pods use, the Services that select
//! them and the routes to those. Each says how it is, and what is named but isn't there is
//! said to be missing.
//!
//! It is read once, in the object's own namespace, with a bound on every list. Secrets,
//! ConfigMaps, claims and service accounts are asked for as a Table and nothing else: their
//! names, a Secret's type, a claim's state.

mod build;
mod health;
pub(crate) mod reads;
#[cfg(test)]
mod tests;
pub(crate) mod uses;

pub(crate) use build::build;
pub(crate) use reads::{Read, Reads, What, first};

use crate::object::{Link, Place};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Health {
    Good,
    Waiting,
    Bad,
    /// It is named, and there is none.
    Missing,
    /// It wasn't read, or only in part.
    Unknown,
    /// There is nothing to say: scaled to 0, done, suspended.
    Dim,
}

impl Health {
    pub fn is_problem(self) -> bool {
        matches!(self, Self::Bad | Self::Missing)
    }

    /// For who can't tell the colors apart.
    pub fn word(self) -> &'static str {
        match self {
            Self::Good => "Healthy",
            Self::Waiting => "Progressing",
            Self::Bad => "Failing",
            Self::Missing => "Missing",
            Self::Unknown => "Unknown",
            Self::Dim => "Inactive",
        }
    }
}

/// How one hangs on the one above it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Relation {
    Root,
    Owns,
    Container,
    Uses,
    Selects,
    Routes,
}

impl Relation {
    pub fn word(self) -> &'static str {
        match self {
            Self::Root | Self::Container => "",
            Self::Owns => "owns",
            Self::Uses => "uses",
            Self::Selects => "selects",
            Self::Routes => "routes",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub kind: String,
    pub name: String,
    /// `None` of a container, and of what isn't known by its whole name.
    pub link: Option<Link>,
    pub relation: Relation,
    /// `envFrom`, `volume tls`, `/api → 80`.
    pub how: Option<String>,
    pub health: Health,
    /// `CrashLoopBackOff`, `3/3 ready`, `not found`.
    pub status: Option<String>,
    pub children: Vec<Node>,
}

impl Node {
    fn new(kind: &str, name: &str, relation: Relation) -> Self {
        Self {
            kind: kind.into(),
            name: name.into(),
            link: None,
            relation,
            how: None,
            health: Health::Unknown,
            status: None,
            children: Vec::new(),
        }
    }

    fn is(&mut self, health: Health, status: impl Into<String>) {
        self.health = health;
        self.status = Some(status.into()).filter(|it| !it.is_empty());
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tree {
    pub root: Node,
    /// What couldn't be read, and what is left out.
    pub notes: Vec<String>,
}

impl Tree {
    /// Each line with how deep it is, as they are drawn.
    pub fn lines(&self) -> Vec<(usize, &Node)> {
        fn walk<'a>(node: &'a Node, depth: usize, lines: &mut Vec<(usize, &'a Node)>) {
            lines.push((depth, node));
            node.children.iter().for_each(|it| walk(it, depth + 1, lines));
        }
        let mut lines = Vec::new();
        walk(&self.root, 0, &mut lines);
        lines
    }

    pub fn problems(&self) -> usize {
        self.lines().iter().filter(|it| it.1.health.is_problem()).count()
    }
}

/// The kinds that have a tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Root {
    Pod,
    Deployment,
    StatefulSet,
    DaemonSet,
    ReplicaSet,
    Job,
    CronJob,
    Service,
    Ingress,
    Route,
}

impl Root {
    pub fn of(place: &Place) -> Option<Self> {
        place.namespace.as_ref()?;
        Some(match (&*place.kind.group, &*place.kind.resource) {
            ("", "pods") => Self::Pod,
            ("", "services") => Self::Service,
            ("apps", "deployments") => Self::Deployment,
            ("apps", "statefulsets") => Self::StatefulSet,
            ("apps", "daemonsets") => Self::DaemonSet,
            ("apps", "replicasets") => Self::ReplicaSet,
            ("batch", "jobs") => Self::Job,
            ("batch", "cronjobs") => Self::CronJob,
            ("networking.k8s.io", "ingresses") => Self::Ingress,
            ("gateway.networking.k8s.io", "httproutes") => Self::Route,
            _ => return None,
        })
    }
}
