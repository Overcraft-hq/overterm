//! A kind of object a cluster serves, and where its objects are.

use std::fmt::{self, Write as _};

/// What discovery says of a kind, as much of it as a list needs.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Kind {
    /// Empty for the core group.
    pub group: String,
    pub version: String,
    /// The plural in paths: `pods`, `deployments`.
    pub resource: String,
    pub namespaced: bool,
}

/// The kinds whose rows say more than their cells, by `kubectl`'s full name.
/// Another group's `pods` are none of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Known {
    Pods,
    Nodes,
    Namespaces,
    Claims,
    Volumes,
    Secrets,
    Deployments,
    StatefulSets,
    ReplicaSets,
    DaemonSets,
    Jobs,
    /// Flux's sources: their address may have a password in it.
    FluxSource,
    Other,
}

impl Kind {
    pub fn new(group: &str, version: &str, resource: &str, namespaced: bool) -> Self {
        Self { group: group.into(), version: version.into(), resource: resource.into(), namespaced }
    }

    pub fn pods() -> Self {
        Self::new("", "v1", "pods", true)
    }

    pub(crate) fn known(&self) -> Known {
        match (&*self.group, &*self.resource) {
            ("", "pods") => Known::Pods,
            ("", "nodes") => Known::Nodes,
            ("", "namespaces") => Known::Namespaces,
            ("", "persistentvolumeclaims") => Known::Claims,
            ("", "persistentvolumes") => Known::Volumes,
            ("", "secrets") => Known::Secrets,
            ("apps", "deployments") => Known::Deployments,
            ("apps", "statefulsets") => Known::StatefulSets,
            ("apps", "replicasets") => Known::ReplicaSets,
            ("apps", "daemonsets") => Known::DaemonSets,
            ("batch", "jobs") => Known::Jobs,
            ("source.toolkit.fluxcd.io", _) => Known::FluxSource,
            _ => Known::Other,
        }
    }

    /// The path of its list, in `namespace` where the kind lives in one.
    pub fn path(&self, namespace: Option<&str>) -> String {
        let mut path = String::from(if self.group.is_empty() { "/api" } else { "/apis" });
        let group = Some(&*self.group).filter(|group| !group.is_empty());
        for part in group.into_iter().chain([&*self.version]) {
            path = path + "/" + &escaped(part);
        }
        if let Some(namespace) = namespace.filter(|_| self.namespaced) {
            path = path + "/namespaces/" + &escaped(namespace);
        }
        path + "/" + &escaped(&self.resource)
    }
}

/// `kubectl`'s full name: `pods`, `deployments.apps`.
impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.resource)?;
        if self.group.is_empty() { Ok(()) } else { write!(f, ".{}", self.group) }
    }
}

/// One part of a path or a query, all but RFC 3986's unreserved characters
/// escaped: a `/` in a name can't make it another path.
pub fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(byte.into());
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_only_ever_one_part_of_a_path() {
        assert_eq!(Kind::pods().path(None), "/api/v1/pods");
        assert_eq!(Kind::pods().path(Some("a/b?ç")), "/api/v1/namespaces/a%2Fb%3F%C3%A7/pods");
        assert_eq!(Kind::new("", "v1", "namespaces", false).path(Some("x")), "/api/v1/namespaces");
        assert_eq!(
            Kind::new("apps", "v1", "deployments", true).path(Some("shop")),
            "/apis/apps/v1/namespaces/shop/deployments"
        );
        assert_eq!(Kind::new("apps", "v1", "deployments", true).to_string(), "deployments.apps");
    }
}
