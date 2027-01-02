//! What a window shows that needs numbers, and what is asked for that.

use std::collections::BTreeSet;
use std::time::Duration;

use overterm_kube_rows::ask::{Ask, Listing};
use overterm_kube_rows::discovery::{Discovery, Stands, Verb};
use overterm_kube_rows::kind::{Kind, escaped};
use overterm_kube_rows::scope::Scope;

use crate::objects::{KEEP, PLACED};
use crate::ring::{PodKey, WorkloadKey};

/// Something that somebody looks at.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Shown {
    /// The list of pods, of these namespaces (none: all) and with these labels.
    Pods {
        namespaces: BTreeSet<String>,
        labels: Option<String>,
    },
    /// The list of nodes, or the cluster as a whole.
    Nodes,
    Pod(PodKey),
    Node(Box<str>),
    /// A HorizontalPodAutoscaler.
    Scaler(PodKey),
    /// A workload, which pods are its by their labels, and where its object is asked for.
    Workload {
        of: WorkloadKey,
        labels: String,
        path: String,
    },
    Namespace(Box<str>),
    /// The pods of a node that ask for the most, each by itself.
    Largest(Box<str>),
}

/// One thing that is asked for again and again.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Target {
    /// Of one namespace, or of all.
    Pods {
        namespace: Option<Box<str>>,
        labels: Option<String>,
    },
    Nodes,
    /// What each node has.
    Rooms,
    Pod(PodKey),
    Node(Box<str>),
    Scaler(PodKey),
    Replicas {
        of: WorkloadKey,
        path: String,
    },
    /// A node's pods, and what they ask for.
    Placed(Box<str>),
    /// A namespace's pods, and whose they are.
    Owned(Box<str>),
}

/// How often what is used is asked for: metrics-server looks as often, unless it is told
/// otherwise.
pub(crate) const USUAL: Duration = Duration::from_secs(15);

const METRICS: &str = "/apis/metrics.k8s.io/v1beta1";
pub(crate) const LIST_PODS: &str = "list pods.metrics.k8s.io";

impl Shown {
    pub(crate) fn is_list(&self) -> bool {
        matches!(self, Self::Pods { .. } | Self::Nodes)
    }

    pub(crate) fn targets(&self) -> Vec<Target> {
        let of_pods = |namespace: Option<&str>, labels: Option<&String>| Target::Pods {
            namespace: namespace.map(Into::into),
            labels: labels.cloned(),
        };
        match self {
            // Each by itself, so that one which refuses is left out alone, unless they are
            // too many.
            Self::Pods { namespaces, labels } => {
                let scope = Scope::of(namespaces);
                let of = |namespace| of_pods(namespace, labels.as_ref());
                scope.reads(&Kind::pods()).into_iter().map(of).collect()
            }
            Self::Nodes => vec![Target::Nodes, Target::Rooms],
            Self::Pod(pod) => vec![Target::Pod(pod.clone())],
            Self::Node(node) => {
                vec![Target::Node(node.clone()), Target::Rooms, Target::Placed(node.clone())]
            }
            Self::Scaler(of) => vec![Target::Scaler(of.clone())],
            Self::Workload { of, labels, path } => vec![
                of_pods(Some(&of.namespace), Some(labels)),
                Target::Replicas { of: of.clone(), path: path.clone() },
            ],
            Self::Namespace(name) => vec![of_pods(Some(name), None), Target::Owned(name.clone())],
            // Where the largest are is known once the node's pods are.
            Self::Largest(node) => vec![Target::Placed(node.clone())],
        }
    }
}

impl Target {
    /// Whether metrics-server answers it. The others are the API server's own.
    pub(crate) fn is_measured(&self) -> bool {
        matches!(self, Self::Pods { .. } | Self::Nodes | Self::Pod(_) | Self::Node(_))
    }

    /// How often it is asked for. What an object says of itself changes less often than what
    /// it uses, and costs the server more to say.
    pub(crate) fn every(&self) -> Duration {
        match self {
            Self::Replicas { .. } | Self::Owned(_) => USUAL * 4,
            Self::Rooms | Self::Placed(_) => USUAL * 20,
            _ => USUAL,
        }
    }

    /// What to ask, from its beginning or from where a page ended.
    pub(crate) fn ask(&self, next: Option<&str>) -> Ask {
        let named = |place: &str, namespace: &str, what: &str, name: &str| {
            format!("{place}/namespaces/{}/{what}/{}", escaped(namespace), escaped(name))
        };
        let path = match self {
            Self::Pods { namespace, labels } => {
                let place = namespace.as_ref().map(|name| format!("/namespaces/{}", escaped(name)));
                let labels = labels.as_ref().map(|it| format!("?labelSelector={}", escaped(it)));
                let place = place.unwrap_or_default();
                format!("{METRICS}{place}/pods{}", labels.unwrap_or_default())
            }
            Self::Nodes => format!("{METRICS}/nodes"),
            Self::Rooms => {
                let next = next.map(|next| format!("&continue={}", escaped(next)));
                format!("/api/v1/nodes?limit=500{}", next.unwrap_or_default())
            }
            Self::Pod(pod) => named(METRICS, &pod.namespace, "pods", &pod.name),
            Self::Node(name) => format!("{METRICS}/nodes/{}", escaped(name)),
            Self::Scaler(of) => {
                named("/apis/autoscaling/v2", &of.namespace, "horizontalpodautoscalers", &of.name)
            }
            Self::Replicas { path, .. } => path.clone(),
            Self::Placed(node) => {
                let on = escaped(&format!("spec.nodeName={node}"));
                format!("/api/v1/pods?fieldSelector={on}&limit={PLACED}")
            }
            Self::Owned(namespace) => {
                return Listing::new(Kind::pods(), Some(namespace)).keeping(KEEP).page(next);
            }
        };
        Ask { path, accept: "application/json" }
    }

    /// What a server says that refuses it.
    pub(crate) fn refusal(&self) -> String {
        let who = if self.is_measured() { "metrics-server" } else { "The server" };
        let may = match self {
            Self::Pods { namespace: Some(name), .. } => format!("{LIST_PODS} in {name}"),
            Self::Pods { .. } => format!("{LIST_PODS} across the cluster"),
            Self::Nodes => "list nodes.metrics.k8s.io".into(),
            Self::Pod(pod) => format!("get pods.metrics.k8s.io in {}", pod.namespace),
            Self::Node(_) => "get nodes.metrics.k8s.io".into(),
            Self::Rooms => "list nodes, so what they have isn't known".into(),
            Self::Scaler(of) => {
                format!("get horizontalpodautoscalers.autoscaling in {}", of.namespace)
            }
            Self::Replicas { of, .. } => format!("get this {} in {}", of.kind, of.namespace),
            Self::Placed(_) => {
                "list pods across the cluster, so what the node's pods ask for isn't known".into()
            }
            Self::Owned(namespace) => format!("list pods in {namespace}"),
        };
        format!("{who} answered 403: you can't {may}.")
    }
}

/// Whether there is a metrics-server, as the cluster's own list of kinds says it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Measured {
    /// Nobody knows yet.
    #[default]
    Unknown,
    Yes,
    No,
    /// It is there and doesn't answer.
    Down,
}

impl Measured {
    pub fn of(discovery: &Discovery) -> Self {
        match discovery.stands(&Kind::new("metrics.k8s.io", "v1beta1", "pods", true)) {
            Stands::Served(served) if served.verbs.has(Verb::List) => Self::Yes,
            Stands::Unknown => Self::Down,
            _ => Self::No,
        }
    }

    /// Why there are no numbers, where that is known.
    pub fn why(self) -> Option<&'static str> {
        match self {
            Self::Yes | Self::Unknown => None,
            Self::No => Some(
                "No metrics-server: this cluster doesn't serve metrics.k8s.io (EKS has none \
                 unless somebody installs it). Overterm installs nothing.",
            ),
            Self::Down => Some("metrics-server is there, and doesn't answer."),
        }
    }
}
