//! What the page offers of a cluster: every kind whose list can be kept as the server has
//! it, each in its section and under the name people know it by.

use std::collections::HashSet;

use overterm_kube_rows::discovery::{Discovery, Served};
use overterm_kube_rows::kind::Kind;

/// The page's sections, by the keys `1` to `9` and `g`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Section {
    Overview,
    Workloads,
    Network,
    Config,
    Storage,
    Cluster,
    Custom,
    Helm,
    GitOps,
    Forwards,
}

impl Section {
    pub const ALL: [Self; 10] = [
        Self::Overview,
        Self::Workloads,
        Self::Network,
        Self::Config,
        Self::Storage,
        Self::Cluster,
        Self::Custom,
        Self::Helm,
        Self::GitOps,
        Self::Forwards,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Workloads => "Workloads",
            Self::Network => "Network",
            Self::Config => "Config",
            Self::Storage => "Storage",
            Self::Cluster => "Cluster",
            Self::Custom => "Custom Resources",
            Self::Helm => "Helm",
            Self::GitOps => "GitOps",
            Self::Forwards => "Forwards",
        }
    }

    /// Nought is all namespaces' already, so GitOps has a letter.
    pub fn key(self) -> &'static str {
        match self {
            Self::Overview => "1",
            Self::Workloads => "2",
            Self::Network => "3",
            Self::Config => "4",
            Self::Storage => "5",
            Self::Cluster => "6",
            Self::Custom => "7",
            Self::Helm => "8",
            Self::GitOps => "g",
            Self::Forwards => "9",
        }
    }

    /// Whether it is kinds to pick from. The others say something of their own.
    pub fn lists_kinds(self) -> bool {
        !matches!(self, Self::Overview | Self::Helm | Self::GitOps | Self::Forwards)
    }

    /// Why it can't be opened, where it isn't there yet.
    pub fn missing(self) -> Option<&'static str> {
        match self {
            Self::Overview => Some("The cluster's overview isn't in this version yet."),
            Self::Helm => Some("Helm's releases aren't in this version yet."),
            Self::GitOps => Some(
                "What Argo CD and Flux deploy isn't summed up in this version yet. Their own \
                 kinds are under Custom Resources.",
            ),
            Self::Forwards => Some("Port forwards aren't in this version yet."),
            _ => None,
        }
    }

    /// Kubernetes' own kinds in it, by `kubectl`'s full name, in the order they show. One
    /// that a cluster doesn't serve is passed over; of two that are one kind (`events` of
    /// two groups) the first that is served counts.
    fn named(self) -> &'static [&'static str] {
        match self {
            Self::Workloads => &[
                "pods",
                "deployments.apps",
                "statefulsets.apps",
                "daemonsets.apps",
                "replicasets.apps",
                "jobs.batch",
                "cronjobs.batch",
                "horizontalpodautoscalers.autoscaling",
                "replicationcontrollers",
            ],
            Self::Network => &[
                "services",
                "endpoints",
                "endpointslices.discovery.k8s.io",
                "ingresses.networking.k8s.io",
                "ingressclasses.networking.k8s.io",
                "networkpolicies.networking.k8s.io",
                "gateways.gateway.networking.k8s.io",
                "httproutes.gateway.networking.k8s.io",
                "gatewayclasses.gateway.networking.k8s.io",
                "grpcroutes.gateway.networking.k8s.io",
            ],
            Self::Config => &[
                "configmaps",
                "secrets",
                "resourcequotas",
                "limitranges",
                "poddisruptionbudgets.policy",
                "priorityclasses.scheduling.k8s.io",
                "runtimeclasses.node.k8s.io",
                "leases.coordination.k8s.io",
                "mutatingwebhookconfigurations.admissionregistration.k8s.io",
                "validatingwebhookconfigurations.admissionregistration.k8s.io",
                "validatingadmissionpolicies.admissionregistration.k8s.io",
                "validatingadmissionpolicybindings.admissionregistration.k8s.io",
            ],
            Self::Storage => &[
                "persistentvolumeclaims",
                "persistentvolumes",
                "storageclasses.storage.k8s.io",
                "volumeattachments.storage.k8s.io",
                "csidrivers.storage.k8s.io",
                "csinodes.storage.k8s.io",
                "csistoragecapacities.storage.k8s.io",
            ],
            Self::Cluster => &[
                "nodes",
                "namespaces",
                "events.events.k8s.io",
                "events",
                "serviceaccounts",
                "roles.rbac.authorization.k8s.io",
                "rolebindings.rbac.authorization.k8s.io",
                "clusterroles.rbac.authorization.k8s.io",
                "clusterrolebindings.rbac.authorization.k8s.io",
                "customresourcedefinitions.apiextensions.k8s.io",
                "apiservices.apiregistration.k8s.io",
            ],
            _ => &[],
        }
    }
}

/// Kubernetes' own groups: the core one, `*.k8s.io`, and those it has had without a name
/// behind them. All others are a cluster's own.
pub(crate) fn is_built_in(group: &str) -> bool {
    const OLD: [&str; 5] = ["apps", "batch", "autoscaling", "policy", "extensions"];
    group.is_empty() || group == "k8s.io" || group.ends_with(".k8s.io") || OLD.contains(&group)
}

const SHORT: &[(&str, &str)] = &[
    ("horizontalpodautoscalers.autoscaling", "HPAs"),
    ("poddisruptionbudgets.policy", "PDBs"),
    ("persistentvolumeclaims", "PVCs"),
    ("persistentvolumes", "PVs"),
    ("customresourcedefinitions.apiextensions.k8s.io", "CRDs"),
    ("mutatingwebhookconfigurations.admissionregistration.k8s.io", "Mutating Webhooks"),
    ("validatingwebhookconfigurations.admissionregistration.k8s.io", "Validating Webhooks"),
    ("validatingadmissionpolicies.admissionregistration.k8s.io", "Admission Policies"),
    ("validatingadmissionpolicybindings.admissionregistration.k8s.io", "Admission Policy Bindings"),
];

/// `Deployments`, `NetworkPolicies`, `Ingresses`; shorter where everybody says it so.
pub fn title(served: &Served) -> String {
    let full = served.kind.to_string();
    if let Some((_, short)) = SHORT.iter().find(|(name, _)| *name == full) {
        return (*short).to_owned();
    }
    let name = if served.name.is_empty() { &served.kind.resource } else { &served.name };
    if name.to_lowercase() == served.kind.resource { name.clone() } else { plural(name) }
}

fn plural(word: &str) -> String {
    let small = word.to_lowercase();
    if let Some(stem) = small.strip_suffix('y')
        && !stem.ends_with(['a', 'e', 'i', 'o', 'u'])
        && !stem.is_empty()
    {
        return format!("{}ies", &word[..word.len() - 1]);
    }
    let hisses = ["s", "x", "z", "ch", "sh"].iter().any(|end| small.ends_with(end));
    format!("{word}{}", if hisses { "es" } else { "s" })
}

/// One kind on the page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offered {
    pub served: Served,
    pub title: String,
    pub section: Section,
}

impl Offered {
    pub fn kind(&self) -> &Kind {
        &self.served.kind
    }

    /// Every name it goes by, in small letters, the plural first.
    fn names(&self) -> Vec<String> {
        let (served, full) = (&self.served, self.served.kind.to_string());
        let mut names = vec![served.kind.resource.clone(), served.singular.to_lowercase()];
        names.extend(served.short.iter().map(|short| short.to_lowercase()));
        names.push(served.name.to_lowercase());
        names.extend(ALIASES.iter().filter(|(_, of)| *of == full).map(|(name, _)| (*name).into()));
        names.push(full);
        let mut seen = HashSet::new();
        names.retain(|name| !name.is_empty() && seen.insert(name.clone()));
        names
    }
}

/// What k9s calls some, where `kubectl` has no short name for them.
const ALIASES: &[(&str, &str)] = &[
    ("dp", "deployments.apps"),
    ("sec", "secrets"),
    ("jo", "jobs.batch"),
    ("np", "networkpolicies.networking.k8s.io"),
    ("cr", "clusterroles.rbac.authorization.k8s.io"),
    ("crb", "clusterrolebindings.rbac.authorization.k8s.io"),
    ("rb", "rolebindings.rbac.authorization.k8s.io"),
    ("ro", "roles.rbac.authorization.k8s.io"),
];

/// How well something is found by a name: whole, at its beginning, or within.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Fits {
    Whole,
    Begins,
    Within,
}

/// What a cluster serves, as the page shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Catalog(Vec<Offered>);

impl Catalog {
    pub fn new(discovery: &Discovery) -> Self {
        let offered: Vec<_> = discovery.kinds().iter().filter(|it| it.is_followed()).collect();
        let mut all = Vec::with_capacity(offered.len());
        let (mut placed, mut names) = (HashSet::new(), HashSet::new());
        let mut place = |served: &Served, section| {
            if placed.insert(served.kind.clone()) {
                all.push(Offered { served: served.clone(), title: title(served), section });
            }
        };
        for section in Section::ALL {
            for name in section.named() {
                let served = offered.iter().find(|it| it.kind.to_string() == *name);
                // The core group's events aren't shown beside events.k8s.io's.
                if let Some(served) = served.filter(|it| names.insert(it.name.clone())) {
                    place(served, section);
                }
            }
        }
        let mut rest: Vec<_> = offered.into_iter().map(|it| (title(it), it)).collect();
        rest.sort_by_cached_key(|(title, it)| (it.kind.group.clone(), title.to_lowercase()));
        let (mut own, custom): (Vec<_>, Vec<_>) =
            rest.into_iter().partition(|(_, it)| is_built_in(&it.kind.group));
        own.sort_by_cached_key(|(title, _)| title.to_lowercase());
        for (_, served) in own {
            if names.insert(served.name.clone()) {
                place(served, Section::Cluster);
            }
        }
        custom.into_iter().for_each(|(_, served)| place(served, Section::Custom));
        all.sort_by_key(|it| Section::ALL.iter().position(|section| *section == it.section));
        Self(all)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn iter(&self) -> std::slice::Iter<'_, Offered> {
        self.0.iter()
    }

    pub fn of(&self, section: Section) -> impl Iterator<Item = &Offered> {
        self.0.iter().filter(move |it| it.section == section)
    }

    /// The one with `kind`'s name, in whatever version it is served.
    pub fn get(&self, kind: &Kind) -> Option<&Offered> {
        let is_it = |it: &&Offered| {
            (&it.kind().group, &it.kind().resource) == (&kind.group, &kind.resource)
        };
        self.0.iter().find(is_it)
    }

    pub fn by_full_name(&self, name: &str) -> Option<&Offered> {
        self.0.iter().find(|it| it.kind().to_string() == name)
    }

    /// What a name typed in the command bar means: k9s's, or any of `kubectl`'s. Of two
    /// that are one kind it is the one that the page shows.
    pub fn resolve(&self, name: &str, discovery: &Discovery) -> Option<&Offered> {
        let name = name.trim().to_lowercase();
        let known = ALIASES.iter().find(|(alias, _)| *alias == name).map(|(_, full)| *full);
        let found =
            known.and_then(|full| discovery.find(full)).or_else(|| discovery.find(&name))?;
        self.get(&found.kind).or_else(|| {
            let is_it =
                |it: &&Offered| it.served.name == found.name && is_built_in(&it.kind().group);
            self.0.iter().filter(|_| is_built_in(&found.kind.group)).find(is_it)
        })
    }

    /// Those with all of the words of `text` in a name: a short name typed whole first,
    /// then what begins so.
    pub fn matches(&self, text: &str) -> Vec<&Offered> {
        let text = text.to_lowercase();
        let words: Vec<_> = text.split_whitespace().collect();
        let whole = words.join(" ");
        let rank = |it: &Offered| {
            let (title, full) = (it.title.to_lowercase(), it.kind().to_string());
            let is_short = |word: &str| it.served.short.iter().any(|of| of.to_lowercase() == word);
            let has = |word: &&str| title.contains(word) || full.contains(word) || is_short(word);
            words.iter().all(has).then(|| match () {
                () if is_short(&whole) => Fits::Whole,
                () if title.starts_with(&whole) || full.starts_with(&whole) => Fits::Begins,
                () => Fits::Within,
            })
        };
        let mut found: Vec<_> = self.0.iter().filter_map(|it| Some((rank(it)?, it))).collect();
        found.sort_by_key(|(rank, _)| *rank);
        found.into_iter().map(|(_, it)| it).filter(|_| !words.is_empty()).collect()
    }

    /// How a name being typed in the command bar fits each, best first.
    pub fn named_as(&self, typed: &str) -> Vec<(Fits, &Offered)> {
        let fits = |it: &Offered| {
            let names = it.names();
            let any = |is: &dyn Fn(&String) -> bool| names.iter().any(is);
            match () {
                () if typed.is_empty() => Some(Fits::Within),
                () if any(&|name| name == typed) => Some(Fits::Whole),
                () if any(&|name| name.starts_with(typed)) => Some(Fits::Begins),
                () if any(&|name| name.contains(typed)) => Some(Fits::Within),
                () => None,
            }
        };
        let mut found: Vec<_> = self.0.iter().filter_map(|it| Some((fits(it)?, it))).collect();
        found.sort_by_key(|(fits, _)| *fits);
        found
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn a_kind_is_called_what_people_call_it() {
        let said = ["Deployment", "NetworkPolicy", "Ingress", "Gateway", "y", "Search"].map(plural);
        let wanted = ["Deployments", "NetworkPolicies", "Ingresses", "Gateways", "ys", "Searches"];
        assert_eq!(said, wanted);
    }

    #[test]
    fn a_group_is_kubernetes_own_or_the_clusters() {
        let own = ["", "apps", "networking.k8s.io", "k8s.io"];
        assert!(own.iter().all(|group| is_built_in(group)));
        assert!(!["argoproj.io", "notk8s.io", "acme.example"].iter().any(|it| is_built_in(it)));
    }
}
