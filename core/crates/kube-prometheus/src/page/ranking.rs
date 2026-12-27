//! Which of many are the largest: a workload's pods, a namespace's workloads.

use std::collections::BTreeMap;

use super::owners::{of_namespace, with_owners};
use super::{IN_RULES, Page, Query, Subject, Topic, Workload};
use crate::answer::Answer;
use crate::cost::{Of, PODS, ranked_over};
use crate::profile::{CPU, MEMORY, MEMORY_RULE, Profile};
use crate::query::{all, duration, is};

/// The largest by CPU and by memory, the largest first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ranking {
    pub names: BTreeMap<Topic, Vec<String>>,
}

impl Ranking {
    pub fn names(&self, topic: Topic) -> Option<&[String]> {
        self.names.get(&topic).map(|names| &**names).filter(|names| !names.is_empty())
    }
}

/// How many pods a workload has, and how many series of cAdvisor's they have together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Counted {
    pub pods: usize,
    pub series: usize,
}

impl Counted {
    /// Reads the answer to [`Page::count`].
    pub fn read(answer: &Answer) -> Self {
        let series: f64 = answer.series.iter().filter_map(|series| series.last()).sum();
        Self { pods: answer.series.len(), series: series.max(0.0).round() as usize }
    }
}

/// How to find out which are the largest.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ranked {
    pub queries: Vec<Query>,
    /// Over what they are ranked, where it isn't the stretch that is shown, or why they
    /// aren't.
    pub notes: Vec<String>,
}

struct Whose {
    scope: String,
    /// What tells its pods from others that `scope` has too.
    joined: Option<String>,
    by: &'static str,
    has_rules: bool,
    series: usize,
    pods: Option<usize>,
    most: usize,
}

impl Page<'_> {
    fn wants_usage(&self) -> bool {
        self.topics.contains(&Topic::Cpu) || self.topics.contains(&Topic::Memory)
    }

    /// Counts a workload's pods and their series, where it depends on how many there are what
    /// can be asked. An instant query.
    pub fn count(&self, profile: &Profile) -> Option<String> {
        let Subject::Workload { namespace, kind, name, .. } = self.subject else { return None };
        if !self.wants_usage() || profile.is_read_by_rules(&self.span) {
            return None;
        }
        let of = Workload { namespace, kind, name };
        let scope = profile.containers(&of.scope(of.by(profile)));
        Some(format!("count by (pod)({CPU}{{{scope}}})"))
    }

    /// Counts a namespace's series, once for each: whether they can be read at all depends on
    /// it. An instant query.
    pub fn count_namespace(&self, profile: &Profile) -> Option<(&str, String)> {
        let Subject::Namespace(name) = self.subject else { return None };
        let is_needed = profile.is_known()
            && !profile.has_container_rules()
            && !profile.namespaces.contains_key(name)
            && self.wants_usage();
        let scope = all(&[&*is("namespace", name), "container!=\"\""]);
        is_needed.then(|| (&**name, format!("count({CPU}{{{scope}}})")))
    }

    /// Asks which are the largest over the whole stretch; `None` where there is nothing to
    /// rank. `counted`: what [`count`](Self::count) said, `None` if it failed.
    pub fn ranking(&self, profile: &Profile, counted: Option<Counted>) -> Option<Ranked> {
        let whose = self.whose(profile, counted)?;
        let length = self.span.length();
        let mut ranked = Ranked::default();
        let most = whose.most;
        let mut add = |topic, id: &'static str, each: String| {
            if !self.topics.contains(&topic) {
                return;
            }
            let each = match &whose.joined {
                Some(joined) => format!("({each}) {joined}"),
                None => each,
            };
            let text = format!("topk({most}, sum by ({})({each}))", whose.by);
            ranked.queries.push(Query { id: id.into(), topic, text, is_instant: true });
        };
        const BY: &str = "namespace,pod,container";
        if let Some(rule) = profile.cpu_rule().filter(|_| whose.has_rules) {
            let scope = all(&[&*whose.scope, IN_RULES]);
            let over = duration(length);
            let mean = |rule| format!("max by ({BY})(avg_over_time({rule}{{{scope}}}[{over}]))");
            add(Topic::Cpu, "cpu", mean(rule));
            add(Topic::Memory, "memory", mean(MEMORY_RULE));
            return Some(ranked);
        }
        let scope = profile.containers(&whose.scope);
        let (over, note) = ranked_over(whose.series, length, profile.scrape());
        // In a shorter stretch than four scrapes there is no rate.
        let window = duration(over.max(4 * profile.scrape()));
        add(Topic::Cpu, "cpu", format!("sum by ({BY})(rate({CPU}{{{scope}}}[{window}]))"));
        let is_too_much = |pods| profile.is_too_much_within(Of::Workload { pods }).is_some();
        // Memory has to be added up before its mean is taken: a query inside a query.
        let why = match (self.subject, whose.pods) {
            (Subject::Workload { .. }, None) => {
                Some("Memory's largest weren't ranked: the pods couldn't be counted.".into())
            }
            (_, Some(pods)) if is_too_much(pods) => Some(format!(
                "Memory's largest need recording rules past {PODS} pods: the total alone."
            )),
            _ => None,
        };
        let over = length.min(24 * 3_600);
        if why.is_none() {
            let series = format!("max by ({BY})({MEMORY}{{{scope}}})");
            let (within, step) = (duration(over), duration(self.span.step));
            add(Topic::Memory, "memory", format!("avg_over_time({series}[{within}:{step}])"));
        }
        let is_shorter = over < length;
        let shorter = || format!("Memory ranked by the last {}.", duration(over));
        let memory = why.or_else(|| is_shorter.then(shorter));
        let cpu = note.map(|note| format!("CPU {note}."));
        let wanted = |topic| move |_: &String| self.topics.contains(&topic);
        ranked.notes.extend(cpu.filter(wanted(Topic::Cpu)));
        ranked.notes.extend(memory.filter(wanted(Topic::Memory)));
        Some(ranked)
    }

    fn whose(&self, profile: &Profile, counted: Option<Counted>) -> Option<Whose> {
        if !self.wants_usage() {
            return None;
        }
        let all_series = profile.count(CPU).unwrap_or(0);
        match self.subject {
            Subject::Workload { namespace, kind, name, .. } => {
                let of = Workload { namespace, kind, name };
                let by = of.by(profile);
                let series = counted.map(|counted| counted.series);
                let joined = of.pods(by, profile);
                Some(Whose {
                    scope: of.scope(by),
                    joined: joined.map(|pods| format!("* on(namespace,pod) group_left() {pods}")),
                    by: "pod",
                    has_rules: profile.is_read_by_rules(&self.span),
                    series: series.unwrap_or(all_series),
                    pods: counted.map(|counted| counted.pods),
                    most: 5,
                })
            }
            Subject::Namespace(name) => {
                let by = of_namespace(profile)?;
                let has_rules = profile.has_container_rules();
                let length = self.span.length();
                if !has_rules && profile.is_namespace_too_much(name, length).is_some() {
                    return None;
                }
                let owners = with_owners(name, by, None, profile);
                let joined =
                    format!("* on(namespace,pod) group_left(workload,workload_type) {owners}");
                Some(Whose {
                    scope: is("namespace", name),
                    joined: Some(joined),
                    by: "workload_type,workload",
                    has_rules,
                    series: profile.namespaces.get(name).copied().unwrap_or(all_series),
                    pods: None,
                    most: 8,
                })
            }
            _ => None,
        }
    }
}

/// Reads who is the largest: a pod's name, or `Deployment/api` in a namespace.
pub fn read_ranking(answer: &Answer, of: &Subject) -> Vec<String> {
    let mut all: Vec<(f64, String)> = answer
        .series
        .iter()
        .filter_map(|series| {
            let name = match of {
                Subject::Namespace(_) => {
                    let name = series.label("workload");
                    let kind = kind(series.label("workload_type"));
                    (!name.is_empty()).then(|| format!("{kind}/{name}"))
                }
                _ => Some(series.label("pod").to_owned()).filter(|name| !name.is_empty()),
            };
            Some((series.last()?, name?))
        })
        .collect();
    all.sort_by(|(a, first), (b, second)| b.total_cmp(a).then_with(|| first.cmp(second)));
    all.dedup_by(|(_, a), (_, b)| a == b);
    // The names go into a query, however many a server sends.
    all.into_iter().map(|(_, name)| name).take(8).collect()
}

/// A workload's kind: the rule writes it small.
pub fn kind(name: &str) -> &str {
    match name {
        "deployment" => "Deployment",
        "statefulset" => "StatefulSet",
        "daemonset" => "DaemonSet",
        "replicaset" => "ReplicaSet",
        "job" => "Job",
        "cronjob" => "CronJob",
        name => name,
    }
}
