//! What a page of numbers asks: a pod's, a workload's, an autoscaler's, a node's, a
//! namespace's.
//!
//! What it asks follows from what the server holds. A container's CPU is read from the rules
//! where there are some and the stretch is long, and else from cAdvisor's own series. What
//! can't be read is refused with a sentence that says why, and stands where the chart would.
//!
//! The largest of many come in two steps: first which they are ([`ranking`](Page::ranking)),
//! by one question over the whole stretch, and then their lines by name. `topk` in a question
//! about a stretch would pick others at every point.

mod namespace;
mod node;
mod owners;
mod pod;
mod ranking;
mod workload;

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::overview::Source;
use crate::profile::{self, Profile};
use crate::query::{self, Resource, all, duration, is, union};
use crate::span::Span;

pub use owners::{By, pods_named};
pub(crate) use owners::{of_namespace, with_owners};
pub use ranking::{Counted, Ranked, Ranking, kind, read_ranking};

/// Whose numbers.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Subject {
    Pod {
        namespace: String,
        name: String,
        /// One of its containers may be held back.
        has_cpu_limit: bool,
        /// Its traffic is the node's.
        is_on_nodes_network: bool,
    },
    Workload {
        namespace: String,
        kind: String,
        name: String,
        /// The autoscaler that scales it.
        scaler: Option<String>,
    },
    Scaler {
        namespace: String,
        name: String,
    },
    Node(String),
    Namespace(String),
}

/// One of a page's charts, or a part of one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Topic {
    Cpu,
    /// The highest of short rates, where a point is of many minutes.
    CpuPeaks,
    Memory,
    ResidentMemory,
    Throttling,
    Network,
    Storage,
    Restarts,
    OutOfMemory,
    Replicas,
    /// CPU of each of a Deployment's ReplicaSets.
    Revisions,
    Scaler,
    ScalerMetrics,
    /// How many pods a node has.
    Pods,
    Conditions,
    /// Each pod of a node.
    CpuOfPods,
    MemoryOfPods,
    /// How many of a namespace's pods run, wait, failed.
    Phases,
    Quota,
    /// What is asked for and not used.
    Idle,
    Disks,
    NodeNetwork,
    Gpus,
    /// What the person wrote for this context.
    Saved,
}

/// What is asked for one page.
#[derive(Clone, Debug)]
pub struct Page<'a> {
    pub subject: &'a Subject,
    pub topics: &'a BTreeSet<Topic>,
    pub span: Span,
    /// The person's own queries, as they are written ([`saved`](crate::saved)).
    pub saved: &'a [String],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Query {
    /// By which its answer is known on this page.
    pub id: Cow<'static, str>,
    pub topic: Topic,
    pub text: String,
    /// It is asked for the end of the stretch, and not over it.
    pub is_instant: bool,
}

/// What a page asks, and what it doesn't and why.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    pub queries: Vec<Query>,
    pub refused: BTreeMap<Topic, String>,
    /// Why one of the person's own isn't asked, by its place among them.
    pub refused_saved: BTreeMap<usize, String>,
    /// Out of what it is read what is used.
    pub source: Option<Source>,
    /// How it is known whose the pods are.
    pub by: Option<By>,
    pub notes: Vec<String>,
}

const NO_STATES: &str =
    "kube-state-metrics isn't in this Prometheus: no requests, limits, replicas or restarts here.";
const OLD_STATES: &str =
    "This cluster's kube-state-metrics is older than 2.0: its old names are read.";
const NO_NODES: &str = "node-exporter's series can't be mapped to nodes here (no node_uname_info).";

/// A plan as it is made.
struct Planner<'a> {
    profile: &'a Profile,
    page: &'a Page<'a>,
    plan: Plan,
}

impl Page<'_> {
    /// The queries. `ranking`: which are the largest, once that was asked; before, only what
    /// they are together is.
    pub fn plan(&self, profile: &Profile, ranking: Option<&Ranking>) -> Plan {
        let mut planner = Planner { profile, page: self, plan: Plan::default() };
        if profile.has_no_states() {
            planner.note(NO_STATES);
            for topic in [
                Topic::Restarts,
                Topic::OutOfMemory,
                Topic::Replicas,
                Topic::Scaler,
                Topic::ScalerMetrics,
                Topic::Pods,
                Topic::Conditions,
                Topic::Phases,
                Topic::Quota,
                Topic::Idle,
            ] {
                planner.refuse(topic, NO_STATES);
            }
        } else if profile.states_version() == Some(1) {
            planner.note(OLD_STATES);
        }
        match self.subject {
            Subject::Pod { namespace, name, has_cpu_limit, is_on_nodes_network } => {
                let scope = all(&[is("namespace", namespace), is("pod", name)]);
                planner.pod(&scope, *has_cpu_limit, *is_on_nodes_network);
                planner.gpus_of_pod(namespace, name);
            }
            Subject::Workload { namespace, kind, name, scaler } => {
                planner.workload(&Workload { namespace, kind, name }, ranking);
                if let Some(scaler) = scaler {
                    planner.scaler(namespace, scaler);
                }
            }
            Subject::Scaler { namespace, name } => planner.scaler(namespace, name),
            Subject::Node(name) => planner.node(name),
            Subject::Namespace(name) => planner.namespace(name, ranking),
        }
        planner.plan
    }
}

/// A workload, wherever it is written about here.
#[derive(Clone, Copy)]
pub(crate) struct Workload<'a> {
    pub(crate) namespace: &'a str,
    pub(crate) kind: &'a str,
    pub(crate) name: &'a str,
}

/// What containers use, a series for each.
pub(crate) struct Usage {
    pub(crate) cpu: String,
    pub(crate) memory: String,
}

impl Planner<'_> {
    fn wants(&self, topic: Topic) -> bool {
        self.page.topics.contains(&topic)
    }

    fn add(&mut self, topic: Topic, id: impl Into<Cow<'static, str>>, text: String) {
        if self.wants(topic) {
            let id = id.into();
            self.plan.queries.push(Query { id, topic, text, is_instant: false });
        }
    }

    fn refuse(&mut self, topic: Topic, why: impl Into<String>) {
        if self.wants(topic) {
            self.plan.refused.insert(topic, why.into());
        }
    }

    fn note(&mut self, note: &str) {
        self.plan.notes.push(note.into());
    }

    /// Containers are read from rules, or from their own series.
    fn reads(&mut self, has_rules: bool) {
        self.plan.source = Some(if has_rules { Source::Rules } else { Source::Containers });
    }

    fn has_states(&self) -> bool {
        !self.profile.has_no_states()
    }

    fn step(&self) -> i64 {
        self.page.span.step
    }

    /// Over how long a rate is taken here.
    fn window(&self) -> String {
        self.profile.window(self.step())
    }

    /// A number that goes up and down, as it was at each point. Where a point stands for many
    /// samples it is the highest of them: what was used up just before the end is to be seen.
    fn highest(&self, series: &str) -> String {
        highest(series, self.step())
    }

    fn usage(&self, scope: &str, has_rules: bool) -> Usage {
        self.profile.usage(scope, has_rules, self.step(), |series| self.highest(series))
    }

    /// How often the containers of `scope` were started again since the point before: the
    /// count against itself a step ago. A range of one step would hold one sample, and a rise
    /// between two of them would be in neither.
    fn restarts(&self, scope: &str) -> String {
        let series = self.profile.states(scope);
        let of = format!("kube_pod_container_status_restarts_total{{{series}}}");
        let before = duration(self.step());
        let by = "max by (namespace,pod,container)";
        format!("clamp_min({by}({of}) - {by}({of} offset {before}), 0)")
    }

    /// The points at which a container was started again after it ran out of memory.
    /// kube-state-metrics says why it ended last and never when; cAdvisor counts them.
    fn out_of_memory(&self, scope: &str, by: &str, owned: impl Fn(String) -> String) -> String {
        let states = self.profile.states(&all(&["reason=\"OOMKilled\"", scope]));
        let query = owned(format!(
            "({} > 0) and on(namespace,pod,container) \
             (kube_pod_container_status_last_terminated_reason{{{states}}} == 1)",
            self.restarts(scope)
        ));
        let query = format!("max by ({by})({query})");
        if !self.profile.may_have("container_oom_events_total") {
            return query;
        }
        // One that is counted at a point is so for each container that ever was: over a step
        // and a scrape there are always two samples.
        let window = duration(self.step() + self.profile.scrape());
        let series = self.profile.containers(scope);
        let events =
            owned(format!("increase(container_oom_events_total{{{series}}}[{window}]) > 0"));
        format!("{query} or max by ({by})({events})")
    }

    /// DCGM's labels, where it can be asked for GPUs.
    fn gpu_labels(&mut self, needs_pods: bool) -> Option<profile::GpuLabels> {
        if !self.wants(Topic::Gpus) || !self.profile.is_known() {
            return None;
        }
        let why = match &self.profile.gpus {
            _ if !self.profile.has_gpus() => {
                "No DCGM exporter in this Prometheus: Kubernetes knows who holds a GPU, not how \
                 busy it is."
            }
            None => "DCGM exporter's labels couldn't be read: asked again with the next look.",
            Some(gpus) if needs_pods && !gpus.names_pods => {
                "This DCGM exporter doesn't say which pod uses a GPU: run it with \
                 DCGM_EXPORTER_KUBERNETES=true."
            }
            Some(gpus) => return Some(gpus.clone()),
        };
        self.refuse(Topic::Gpus, why);
        None
    }

    /// The GPUs of `scope`, each once however often it is scraped. A part of a GPU has only
    /// how busy its engine is.
    fn gpus(&self, scope: &str, by: &str) -> String {
        let by = format!("gpu,GPU_I_PROFILE,GPU_I_ID,modelName,{by}");
        let of = |metric: &str| {
            let series = self.highest(&format!("{metric}{{{scope}}}"));
            format!("max by ({by})({series})")
        };
        let has = |metric: &str| self.profile.has(metric);
        const MIB: u32 = 1 << 20;
        let (used, free) = (profile::GPU_MEMORY, profile::GPU_FREE);
        let mut parts = Vec::new();
        if has(profile::GPU_USED) {
            parts.push((format!("{} / 100", of(profile::GPU_USED)), "busy"));
        }
        if has(profile::GPU_ACTIVE) {
            parts.push((of(profile::GPU_ACTIVE), "engine"));
        }
        parts.push((format!("{} * {MIB}", of(used)), "used"));
        if has(free) {
            // Of the same sample: the highest of what is used and what is free now are
            // together more than there is.
            let both = format!("{used}{{{scope}}} + {free}{{{scope}}}");
            parts.push((format!("max by ({by})({both}) * {MIB}"), "total"));
        }
        if has(profile::GPU_POWER) {
            parts.push((of(profile::GPU_POWER), "power"));
        }
        if has(profile::GPU_HEAT) {
            parts.push((of(profile::GPU_HEAT), "heat"));
        }
        union(&parts)
    }
}

pub(crate) fn highest(series: &str, step: i64) -> String {
    match step >= 300 {
        true => format!("max_over_time({series}[{}])", duration(step)),
        false => series.into(),
    }
}

/// The containers in a rule's series, which has those of a pod too that have no name.
pub(crate) const IN_RULES: &str = "container!=\"\",container!=\"POD\"";

impl Profile {
    /// What each container of `scope` uses, by namespace, pod and container. `memory`: how its
    /// series are read at a point.
    pub(crate) fn usage(
        &self,
        scope: &str,
        has_rules: bool,
        step: i64,
        memory: impl Fn(&str) -> String,
    ) -> Usage {
        const BY: &str = "namespace,pod,container";
        if let Some(rule) = self.cpu_rule().filter(|_| has_rules) {
            let scope = all(&[scope, IN_RULES]);
            let memory = memory(&format!("{}{{{scope}}}", profile::MEMORY_RULE));
            return Usage {
                cpu: format!("max by ({BY})({rule}{{{scope}}})"),
                memory: format!("max by ({BY})({memory})"),
            };
        }
        let containers = self.containers(scope);
        let memory = memory(&format!("{}{{{containers}}}", profile::MEMORY));
        let window = self.window(step);
        Usage {
            cpu: format!("sum by ({BY})(rate({}{{{containers}}}[{window}]))", profile::CPU),
            memory: format!("max by ({BY})({memory})"),
        }
    }

    /// Whether a pod's or a workload's containers are read from rules. Over an hour their own
    /// series are few, and a mean of five minutes would hide what is looked for.
    fn is_read_by_rules(&self, span: &Span) -> bool {
        self.has_container_rules() && span.length() > 3_600
    }
}

impl fmt::Display for Subject {
    /// `Deployment/shop/api`: which object it is, whatever is known of it.
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Pod { namespace, name, .. } => write!(f, "Pod/{namespace}/{name}"),
            Self::Workload { namespace, kind, name, .. } => write!(f, "{kind}/{namespace}/{name}"),
            Self::Scaler { namespace, name } => {
                write!(f, "HorizontalPodAutoscaler/{namespace}/{name}")
            }
            Self::Node(name) => write!(f, "Node/{name}"),
            Self::Namespace(name) => write!(f, "Namespace/{name}"),
        }
    }
}

/// `name="…",value` for a label of kube-state-metrics' objects.
fn named(profile: &Profile, metric: &str, scope: &str) -> String {
    format!("max({metric}{{{}}})", profile.states(scope))
}

fn requests(profile: &Profile, resource: Resource, scope: &str, among: &str) -> String {
    profile.sum_of(query::Share::Requests, resource, scope, among)
}

#[cfg(test)]
mod tests;
