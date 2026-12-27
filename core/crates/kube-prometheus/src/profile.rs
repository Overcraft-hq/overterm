//! What a cluster's Prometheus holds, asked once and again after an hour ([`Probe`]).
//!
//! No two are set up alike. One scrapes the kubelet twice, and says every container's CPU
//! twice. One has kube-state-metrics of years ago, with other names. One has the rules of
//! the kubernetes-mixin, which make a week's chart cheap, and one keeps two days. So it is
//! asked first, and every query is made for what it said. Where it said nothing the usual is
//! taken for granted, and no rule.

use std::collections::{BTreeMap, BTreeSet};

use crate::answer::{Answer, Failed, Failure};
use crate::query::{is, pattern, quoted, union};

/// What is known of one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Profile {
    /// Each metric that was asked about, and how many series it has. `None` where that
    /// couldn't be read.
    pub metrics: Option<BTreeMap<String, usize>>,
    /// Of cAdvisor's series, which come from two places, only this one's are read.
    pub cadvisor_path: Option<String>,
    pub cadvisor_job: Option<String>,
    /// Two jobs say what cAdvisor does.
    pub is_cadvisor_twice: bool,
    /// kube-state-metrics', where two jobs say the same.
    pub states_job: Option<String>,
    /// What names the node on cAdvisor's series.
    pub node_label: Option<&'static str>,
    /// How many seconds there are between two samples of cAdvisor's.
    pub scrape: Option<i64>,
    /// From when on there is anything, in seconds since 1970.
    pub kept_from: Option<i64>,
    pub gpus: Option<GpuLabels>,
    /// How many of cAdvisor's series each namespace has, once somebody counted.
    pub namespaces: BTreeMap<String, usize>,
    /// The namespaces of which nobody could say it this time.
    pub uncounted: BTreeSet<String>,
}

/// How DCGM's exporter names whose a GPU is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GpuLabels {
    pub pod: &'static str,
    pub namespace: &'static str,
    pub container: &'static str,
    /// It names them at all: that has to be turned on.
    pub names_pods: bool,
    pub node: Option<&'static str>,
    /// Some are cut into several.
    pub has_instances: bool,
}

/// How long a profile is good for, in seconds.
pub const LIFETIME: i64 = 3_600;
/// What is taken for granted of a server that doesn't say how often it scrapes.
const USUAL_SCRAPE: i64 = 60;

pub const CPU: &str = "container_cpu_usage_seconds_total";
pub const MEMORY: &str = "container_memory_working_set_bytes";
const REQUESTS: &str = "kube_pod_container_resource_requests";
const OLD_REQUESTS: &str = "kube_pod_container_resource_requests_cpu_cores";
const CPU_RULE: &str = "node_namespace_pod_container:container_cpu_usage_seconds_total:sum_rate5m";
const OLD_CPU_RULE: &str =
    "node_namespace_pod_container:container_cpu_usage_seconds_total:sum_irate";
pub const MEMORY_RULE: &str = "node_namespace_pod_container:container_memory_working_set_bytes";
/// Which workload each pod belongs to.
pub const WORKLOAD_RULE: &str = "namespace_workload_pod:kube_pod_owner:relabel";
const ACTIVE_RULE: &str = "cluster:namespace:pod_cpu:active:kube_pod_container_resource_requests";
pub const NODE_CPU_RULE: &str = "instance:node_cpu_utilisation:rate5m";
pub const NODE_MEMORY_RULE: &str = "instance:node_memory_utilisation:ratio";
pub const NODE_CPUS_RULE: &str = "instance:node_num_cpu:sum";
pub const GPU_USED: &str = "DCGM_FI_DEV_GPU_UTIL";
pub const GPU_ACTIVE: &str = "DCGM_FI_PROF_GR_ENGINE_ACTIVE";
pub const GPU_MEMORY: &str = "DCGM_FI_DEV_FB_USED";
pub const GPU_FREE: &str = "DCGM_FI_DEV_FB_FREE";
pub const GPU_POWER: &str = "DCGM_FI_DEV_POWER_USAGE";
pub const GPU_HEAT: &str = "DCGM_FI_DEV_GPU_TEMP";
const OLDEST: &str = "prometheus_tsdb_lowest_timestamp_seconds";

/// Everything that any query reads, and what may stand in its place.
const METRICS: [&str; 42] = [
    CPU,
    MEMORY,
    "container_memory_rss",
    "container_cpu_cfs_throttled_periods_total",
    "container_cpu_cfs_periods_total",
    "container_fs_usage_bytes",
    "container_network_receive_bytes_total",
    "container_oom_events_total",
    "kube_pod_status_phase",
    REQUESTS,
    OLD_REQUESTS,
    "kube_pod_container_status_last_terminated_reason",
    "kube_pod_owner",
    "kube_replicaset_owner",
    "kube_node_status_allocatable",
    "kube_horizontalpodautoscaler_status_current_replicas",
    "kube_hpa_status_current_replicas",
    "kube_horizontalpodautoscaler_status_target_metric",
    "kube_resourcequota",
    "node_cpu_seconds_total",
    "node_memory_MemAvailable_bytes",
    "node_memory_MemTotal_bytes",
    "node_uname_info",
    "node_filesystem_avail_bytes",
    "node_network_receive_bytes_total",
    "kubelet_volume_stats_used_bytes",
    "kubelet_volume_stats_inodes_used",
    CPU_RULE,
    OLD_CPU_RULE,
    MEMORY_RULE,
    WORKLOAD_RULE,
    ACTIVE_RULE,
    NODE_CPU_RULE,
    NODE_MEMORY_RULE,
    NODE_CPUS_RULE,
    GPU_USED,
    GPU_ACTIVE,
    GPU_MEMORY,
    GPU_FREE,
    GPU_POWER,
    GPU_HEAT,
    OLDEST,
];

impl Profile {
    /// Whether it said what it holds.
    pub fn is_known(&self) -> bool {
        self.metrics.is_some()
    }

    pub fn count(&self, metric: &str) -> Option<usize> {
        self.metrics.as_ref()?.get(metric).copied()
    }

    /// Whether it said that it has `metric`.
    pub fn has(&self, metric: &str) -> bool {
        self.count(metric).is_some_and(|count| count > 0)
    }

    /// The same, unless it said nothing: then the usual is taken for granted.
    pub fn may_have(&self, metric: &str) -> bool {
        !self.is_known() || self.has(metric)
    }

    /// Seconds between two samples.
    pub fn scrape(&self) -> i64 {
        self.scrape.unwrap_or(USUAL_SCRAPE)
    }

    /// kube-state-metrics' major version, as far as that makes a difference: 1 has other
    /// names. `None` where there is none, or nobody knows.
    pub fn states_version(&self) -> Option<u8> {
        if self.has(REQUESTS) { Some(2) } else { self.has(OLD_REQUESTS).then_some(1) }
    }

    /// It said what it holds, and nothing of kube-state-metrics'.
    pub fn has_no_states(&self) -> bool {
        self.is_known() && self.states_version().is_none()
    }

    /// The rule for a container's CPU, by its newer or its older name.
    pub fn cpu_rule(&self) -> Option<&'static str> {
        [CPU_RULE, OLD_CPU_RULE].into_iter().find(|rule| self.has(rule))
    }

    pub fn has_container_rules(&self) -> bool {
        self.cpu_rule().is_some() && self.has(MEMORY_RULE)
    }

    pub(crate) fn has_active_rules(&self) -> bool {
        self.has(ACTIVE_RULE)
    }

    pub fn has_node_rules(&self) -> bool {
        [NODE_CPU_RULE, NODE_MEMORY_RULE, NODE_CPUS_RULE, "node_memory_MemTotal_bytes"]
            .into_iter()
            .all(|metric| self.has(metric))
    }

    pub fn has_node_exporter(&self) -> bool {
        ["node_cpu_seconds_total", "node_memory_MemAvailable_bytes", "node_memory_MemTotal_bytes"]
            .into_iter()
            .all(|metric| self.has(metric))
    }

    /// Whether node-exporter says which node each of its instances is.
    pub fn knows_nodes(&self) -> bool {
        self.has("node_uname_info")
    }

    pub fn has_throttling(&self) -> bool {
        self.may_have("container_cpu_cfs_throttled_periods_total")
            && self.may_have("container_cpu_cfs_periods_total")
    }

    /// Whether DCGM's exporter is scraped: what it says of memory a part of a GPU says too.
    pub fn has_gpus(&self) -> bool {
        self.has(GPU_MEMORY)
    }

    /// What names a node on cAdvisor's series; `None` where nothing does.
    pub fn label_of_node(&self) -> Option<&'static str> {
        if self.is_known() { self.node_label } else { Some("node") }
    }
}

/// The questions that make a [`Profile`], one after another.
#[derive(Clone, Debug, Default)]
pub struct Probe {
    profile: Profile,
    asks: Option<Question>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Question {
    What,
    Twice,
    Scrape,
    Oldest,
    Gpus,
}

/// What came of it.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// `problem`: why it is empty, where it is.
    Profile { profile: Box<Profile>, problem: Option<String> },
    /// It only passes on what it scrapes, and answers nobody.
    Agent,
    /// Nothing can be asked now. It says why, and is worth trying when that has changed.
    Not(Failure),
}

impl Probe {
    pub fn new() -> Self {
        Self { asks: Some(Question::What), ..Self::default() }
    }

    /// What to ask next, each at this moment.
    pub fn query(&self) -> Option<String> {
        Some(match self.asks? {
            Question::What => what(),
            Question::Twice => twice(),
            // Every target's would be the slowest's of the server, often one of two minutes.
            Question::Scrape => {
                let job = self.profile.cadvisor_job.as_deref().unwrap_or_default();
                format!("600 / max(count_over_time(up{{{}}}[10m]))", is("job", job))
            }
            Question::Oldest => format!("min({OLDEST})"),
            Question::Gpus => gpus(),
        })
    }

    /// What was answered. Something once all is asked.
    pub fn heard(&mut self, answer: Result<&Answer, &Failure>) -> Option<Outcome> {
        let asked = self.asks?;
        match answer {
            Ok(answer) => self.profile.learn(asked, answer),
            Err(failure) => match (failure.kind, asked) {
                // Nothing would come of the others either.
                (Failed::Forbidden | Failed::Busy(_), _) => {
                    return self.over(Outcome::Not(failure.clone()));
                }
                (Failed::Agent | Failed::NotThere, Question::What) => {
                    return self.over(Outcome::Agent);
                }
                (_, Question::What) => {
                    let profile = Box::default();
                    let problem = Some(failure.why.clone());
                    return self.over(Outcome::Profile { profile, problem });
                }
                // That part stays unknown.
                _ => {}
            },
        }
        self.asks = self.after(asked);
        if self.asks.is_some() {
            return None;
        }
        let profile = Box::new(std::mem::take(&mut self.profile));
        Some(Outcome::Profile { profile, problem: None })
    }

    fn over(&mut self, outcome: Outcome) -> Option<Outcome> {
        self.asks = None;
        Some(outcome)
    }

    fn after(&self, asked: Question) -> Option<Question> {
        use Question::*;
        let all = [What, Twice, Scrape, Oldest, Gpus];
        let is_asked = |question: &Question| match question {
            What | Twice => true,
            Scrape => self.profile.cadvisor_job.is_some(),
            Oldest => self.profile.has(OLDEST),
            Gpus => self.profile.has_gpus(),
        };
        all.into_iter().skip_while(|it| *it != asked).skip(1).find(is_asked)
    }
}

/// What there is, and how many series each has: one look at each of them.
fn what() -> String {
    let names = METRICS.map(pattern).join("|");
    format!("count by (__name__) ({{__name__=~\"{}\"}})", quoted(&names))
}

/// Who says it twice, and whether cAdvisor's series name their node.
fn twice() -> String {
    union(&[
        (format!("count by (job, metrics_path) ({CPU}{{container!=\"\"}})"), "cadvisor"),
        ("count by (job) (kube_node_info)".into(), "ksm"),
        (format!("count({CPU}{{container!=\"\",node!=\"\"}})"), "node"),
    ])
}

/// The exporter's own pod and container, as those who install it call them.
const EXPORTER: &str = ".*dcgm-exporter.*";
const EXPORTERS_CONTAINER: &str = "(nvidia-)?dcgm-exporter";

/// How the GPUs' series name whose they are. `pod` may be the exporter's own, and then the
/// one that has the GPU is `exported_pod`: which it is, is seen by whose name it is.
fn gpus() -> String {
    let count = |matchers: &str| format!("count({GPU_MEMORY}{{{matchers}}})");
    let other = format!("pod!=\"\",pod!~\"{EXPORTER}\",container!~\"{EXPORTERS_CONTAINER}\"");
    let own = format!(
        "count({GPU_MEMORY}{{pod=~\"{EXPORTER}\"}} or \
         {GPU_MEMORY}{{container=~\"{EXPORTERS_CONTAINER}\"}})"
    );
    union(&[
        (count("exported_pod!=\"\""), "exported_pod"),
        (count("pod!=\"\""), "pod"),
        (own, "exporter"),
        (count(&other), "pod_other"),
        (count("Hostname!=\"\""), "Hostname"),
        (count("node!=\"\""), "node"),
        (count("GPU_I_PROFILE!=\"\""), "mig"),
    ])
}

impl Profile {
    fn learn(&mut self, asked: Question, answer: &Answer) {
        match asked {
            Question::What => {
                let count = |series: &crate::answer::Series| {
                    let name = series.label("__name__");
                    let count = series.last().filter(|_| !name.is_empty())?;
                    Some((name.to_owned(), count.round().max(0.0) as usize))
                };
                self.metrics = Some(answer.series.iter().filter_map(count).collect());
            }
            Question::Twice => self.learn_twice(answer),
            Question::Scrape => {
                // Of ten minutes' samples: the nearest that anybody sets.
                let seconds = answer.number().filter(|seconds| *seconds > 0.0);
                self.scrape = seconds.map(|seconds| match seconds {
                    ..=22.5 => 15,
                    ..=45.0 => 30,
                    _ => 60,
                });
            }
            Question::Oldest => {
                let seconds = answer.number().filter(|seconds| (1.0..1e11).contains(seconds));
                self.kept_from = seconds.map(|seconds| seconds as i64);
            }
            Question::Gpus => self.gpus = Some(GpuLabels::of(answer)),
        }
    }

    fn learn_twice(&mut self, answer: &Answer) {
        const PATH: &str = "/metrics/cadvisor";
        let cadvisor: Vec<_> = answer.part("cadvisor").collect();
        let paths: BTreeSet<_> =
            cadvisor.iter().map(|series| series.label("metrics_path")).collect();
        let is_twice = paths.iter().filter(|path| !path.is_empty()).count() > 1;
        self.cadvisor_path = (is_twice && paths.contains(PATH)).then(|| PATH.into());
        // An empty job is a job too: the series that have none.
        let jobs: BTreeSet<_> = cadvisor
            .iter()
            .filter(|series| series.labels.contains_key("job"))
            .map(|series| series.label("job"))
            .collect();
        self.is_cadvisor_twice = jobs.len() > 1;
        let by_path = cadvisor.iter().find(|series| series.label("metrics_path") == PATH);
        let by_path = by_path.map(|series| series.label("job")).filter(|_| jobs.len() > 1);
        self.cadvisor_job = by_path.or(jobs.first().copied()).map(Into::into);
        let states: BTreeSet<_> = answer.part("ksm").map(|series| series.label("job")).collect();
        self.states_job = states.first().filter(|_| states.len() > 1).map(|job| (*job).to_owned());
        let names_node = answer.part("node").any(|series| series.last() > Some(0.0));
        // Without it, the chart's own job has the node's name as its instance.
        let label = if names_node { "node" } else { "instance" };
        self.node_label = (!cadvisor.is_empty()).then_some(label);
    }
}

impl GpuLabels {
    fn of(answer: &Answer) -> Self {
        let has = |what: &str| answer.part(what).any(|series| series.last() > Some(0.0));
        let is_exported = has("exported_pod");
        let is_others = has("pod_other");
        // Nobody has a GPU now, and the exporter says only its own name. Who takes one later
        // is said as `exported_pod`.
        let is_only_its_own = !is_exported && !is_others && has("exporter");
        let node = if has("Hostname") { Some("Hostname") } else { has("node").then_some("node") };
        let (pod, namespace, container) = match is_exported || is_only_its_own {
            true => ("exported_pod", "exported_namespace", "exported_container"),
            false => ("pod", "namespace", "container"),
        };
        Self {
            pod,
            namespace,
            container,
            names_pods: is_exported || is_others || is_only_its_own,
            node,
            has_instances: has("mig"),
        }
    }
}

#[cfg(test)]
mod tests;
