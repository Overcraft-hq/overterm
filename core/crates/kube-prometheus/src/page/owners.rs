//! Whose a pod is.
//!
//! The rules of the mixin say it, kube-state-metrics does, and where neither is there a pod's
//! name must do: whoever makes it names it after itself.

use std::fmt;

use super::Workload;
use crate::profile::{Profile, WORKLOAD_RULE};
use crate::query::{all, is, is_one_of, matches, pattern};

/// How it is known whose the pods are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum By {
    Rule,
    Owner,
    Name,
}

impl fmt::Display for By {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Self::Rule => "by owner (recording rules)",
            Self::Owner => "by owner",
            Self::Name => "pods matched by name",
        })
    }
}

/// What Kubernetes makes the ends of names of: no vowel, so that no word comes of it.
const RANDOM: &str = "[bcdfghjklmnpqrstvwxz2456789]";

/// What the names of a workload's pods look like, as a pattern.
pub fn pods_named(kind: &str, name: &str) -> String {
    let name = pattern(name);
    match kind {
        "Deployment" => format!("{name}-{RANDOM}{{1,10}}-{RANDOM}{{5}}"),
        "StatefulSet" => format!("{name}-[0-9]+"),
        _ => format!("{name}-{RANDOM}{{5}}"),
    }
}

/// A ReplicaSet's name, out of its pods'.
pub(super) fn replica_set() -> String {
    format!("(.+)-{RANDOM}{{5}}")
}

impl Workload<'_> {
    pub(super) fn by(&self, profile: &Profile) -> By {
        let is_deployment = self.kind == "Deployment";
        let is_in_rule = is_deployment || ["StatefulSet", "DaemonSet"].contains(&self.kind);
        if is_in_rule && profile.has(WORKLOAD_RULE) {
            By::Rule
        } else if !profile.has_no_states()
            && profile.may_have("kube_pod_owner")
            && (!is_deployment || profile.may_have("kube_replicaset_owner"))
        {
            By::Owner
        } else {
            By::Name
        }
    }

    /// The series that may be its pods'. Whoever makes a pod begins its name with its own, cut
    /// to 58 characters: so a big namespace isn't read as a whole only to throw most of it
    /// away. `db-extra`'s pass here for `db`'s, and not [`pods`](Self::pods).
    pub(super) fn scope(&self, by: By) -> String {
        let pods = match by {
            By::Name => pods_named(self.kind, self.name),
            _ => {
                let begins: String = format!("{}-", self.name).chars().take(58).collect();
                pattern(&begins) + ".+"
            }
        };
        all(&[is("namespace", self.namespace), matches("pod", &pods)])
    }

    /// Its pods, 1 for each; those of a Deployment with their ReplicaSet, if it is by owner.
    /// `None` where the names say it all.
    pub(super) fn pods(&self, by: By, profile: &Profile) -> Option<String> {
        let namespace = is("namespace", self.namespace);
        let owned = |kind: &str| all(&[&*namespace, &is("owner_kind", kind)]);
        let of = |kind: &str| all(&[owned(kind), is("owner_name", self.name)]);
        match by {
            By::Name => None,
            By::Rule => {
                let kind = is("workload_type", &self.kind.to_lowercase());
                let scope = all(&[&namespace, &is("workload", self.name), &kind]);
                Some(format!("max by (namespace,pod)({WORKLOAD_RULE}{{{scope}}})"))
            }
            By::Owner if self.kind == "Deployment" => {
                let pods = profile.states(&owned("ReplicaSet"));
                let sets = profile.states(&of("Deployment"));
                Some(format!(
                    "max by (namespace,pod,replicaset)(label_replace(kube_pod_owner{{{pods}}},\
                     \"replicaset\",\"$1\",\"owner_name\",\"(.*)\") \
                     * on(namespace,replicaset) group_left() \
                     max by (namespace,replicaset)(kube_replicaset_owner{{{sets}}}))"
                ))
            }
            By::Owner => {
                let pods = profile.states(&of(self.kind));
                Some(format!("max by (namespace,pod)(kube_pod_owner{{{pods}}})"))
            }
        }
    }
}

/// How the workloads of a namespace's pods are known, if they are.
pub(super) fn of_namespace(profile: &Profile) -> Option<By> {
    if profile.has(WORKLOAD_RULE) {
        Some(By::Rule)
    } else if !profile.has_no_states()
        && profile.may_have("kube_pod_owner")
        && profile.may_have("kube_replicaset_owner")
    {
        Some(By::Owner)
    } else {
        None
    }
}

/// The pods of `namespace`, 1 for each, with the workload they belong to: all of them, or
/// those of the workloads with these names. A ReplicaSet's are its Deployment's.
pub(super) fn with_owners(
    namespace: &str,
    by: By,
    names: Option<&[&str]>,
    profile: &Profile,
) -> String {
    let namespace = is("namespace", namespace);
    let picked = |label| names.map(|names| is_one_of(label, names)).unwrap_or_default();
    const BY: &str = "namespace,pod,workload,workload_type";
    if by == By::Rule {
        let scope = all(&[namespace, picked("workload")]);
        return format!("max by ({BY})({WORKLOAD_RULE}{{{scope}}})");
    }
    let of = |kinds: &str, picked: &str| profile.states(&all(&[&*namespace, kinds, picked]));
    let sets = of("owner_kind=\"ReplicaSet\"", "");
    let deployments = of("owner_kind=\"Deployment\"", &picked("owner_name"));
    let others = of("owner_kind=~\"StatefulSet|DaemonSet|Job\"", &picked("owner_name"));
    let name =
        |query: &str| format!("label_replace({query},\"workload\",\"$1\",\"owner_name\",\"(.*)\")");
    let through_sets = name(&format!(
        "label_replace(kube_pod_owner{{{sets}}},\"replicaset\",\"$1\",\"owner_name\",\"(.*)\") \
         * on(namespace,replicaset) group_left(owner_name) \
         max by (namespace,replicaset,owner_name)(kube_replicaset_owner{{{deployments}}})"
    ));
    let direct = name(&format!("kube_pod_owner{{{others}}}"));
    format!(
        "max by ({BY})(label_replace({through_sets},\"workload_type\",\"deployment\",\"\",\"\") or \
         label_replace({direct},\"workload_type\",\"$1\",\"owner_kind\",\"(.*)\"))"
    )
}
