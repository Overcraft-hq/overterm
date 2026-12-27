//! What containers should ask for, by what they used in seven days.
//!
//! It is asked once, when a person wants to know. A request is a pod's, so what counts is each
//! pod's own usage and of those the highest: that of all pods together would be as many times
//! too much as there are pods.
//!
//! - **CPU that is short makes it slower**, so for the request what it stayed under for 95 of
//!   100 samples is enough, and 15 in 100 more.
//! - **Memory that is short ends it**, so for memory it is the most there was, and 15 in 100
//!   more, for the limit too. If one did run out of it, even that is too little.
//!
//! Without recording rules a quantile takes a query inside a query, which reads a week of every
//! series it names. So then the pods are listed first, out of something that is cheap to read,
//! and only those are read, by their names, and only if they are few.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::answer::Series;
use crate::cost::{NAMESPACE, PODS, said as samples_said, samples};
use crate::overview::Source;
use crate::page::{
    By, IN_RULES, Plan, Query, Ranking, Subject, Topic, Workload, kind, of_namespace, pods_named,
    with_owners,
};
use crate::profile::{CPU, MEMORY, MEMORY_RULE, Profile, WORKLOAD_RULE};
use crate::query::{all, duration, is, is_one_of, matches};
use crate::reads::Reading;
use crate::span::Span;

const HOUR: i64 = 3_600;
const DAY: i64 = 24 * HOUR;
/// So much is looked at, or what there is of it.
const LENGTH: i64 = 7 * DAY;
/// How far apart the points of a query inside a query are.
const STEP: i64 = 300;
const HEADROOM: f64 = 1.15;
const MEGA: f64 = 1_048_576.0;

const BY: &str = "namespace,pod,container";
const RESTARTS: &str = "kube_pod_container_status_restarts_total";
const ENDED: &str = "kube_pod_container_status_last_terminated_reason";

/// By which the answer is known that says which pods there were, and whose.
pub(crate) const WHOSE: &str = "whose";

const TOO_SHORT: &str =
    "Prometheus keeps less than an hour here: there is nothing to size from yet.";
const NO_PODS: &str = "None of its pods were found in Prometheus over the window, so nothing is \
                       sized: its subqueries are sent only for the pods they read.";
const OF_AN_HOUR: &str = "Its pods are those Prometheus saw in the last hour: without \
                          kube-state-metrics, earlier ones (before a rollout) can't be told \
                          without reading their week.";
const NO_OWNERS: &str = "Telling this namespace's pods' workloads apart needs kube-state-metrics \
                         (kube_pod_owner and kube_replicaset_owner) or the mixin's workload rule: \
                         nothing is ranked.";
const NOT_SIZED: &str = "Only pods, workloads and namespaces are sized.";

/// What is read when somebody asks at `now`: seven days, or the whole hours that are kept.
/// Nothing where that is none.
pub fn span(profile: &Profile, now: i64) -> Span {
    let kept = profile.kept_from.map_or(LENGTH, |from| now.saturating_sub(from));
    let length = kept.clamp(0, LENGTH) / HOUR * HOUR;
    Span { start: now - length, end: now, step: STEP }
}

/// `7 days`, `18 hours (what Prometheus keeps)`.
pub fn said(span: &Span) -> String {
    let hours = span.length() / HOUR;
    let (count, what) = if hours % 24 == 0 { (hours / 24, "day") } else { (hours, "hour") };
    let many = if count == 1 { "" } else { "s" };
    let kept = if span.length() < LENGTH { " (what Prometheus keeps)" } else { "" };
    format!("{count} {what}{many}{kept}")
}

/// Whose usage it is, and over which time.
struct Sizing<'a> {
    profile: &'a Profile,
    span: Span,
    /// The same as it stands in a query.
    over: String,
}

/// The pods that have to be known first.
struct Listed {
    query: String,
    /// It says only which there were in the last hour.
    is_of_an_hour: bool,
}

/// Asks which pods there were, where that has to be known before anything else is asked; and
/// what is to be said of it.
pub fn whose(
    subject: &Subject,
    profile: &Profile,
    span: Span,
) -> Option<(String, Option<&'static str>)> {
    if span.length() == 0 {
        return None;
    }
    let sizing = Sizing::new(profile, span);
    match subject {
        Subject::Workload { namespace, kind, name, .. } if !profile.has_container_rules() => {
            let listed = sizing.pods_of(&Workload { namespace, kind, name });
            Some((listed.query, listed.is_of_an_hour.then_some(OF_AN_HOUR)))
        }
        Subject::Namespace(name) => {
            let owners = with_owners(name, of_namespace(profile)?, None, profile);
            let by = "namespace,pod,workload,workload_type";
            let over = duration(span.length());
            Some((format!("max by ({by})(max_over_time(({owners})[{over}:1h]))"), None))
        }
        _ => None,
    }
}

/// What is asked. `whose`: the pods that [`whose`] found, in [`Topic::Pods`].
pub fn plan(subject: &Subject, profile: &Profile, span: Span, whose: &Ranking) -> Plan {
    let sizing = Sizing::new(profile, span);
    let source = match profile.has_container_rules() {
        true => Source::Rules,
        false => Source::Containers,
    };
    let by = match subject {
        Subject::Workload { namespace, kind, name, .. } => {
            Some(Workload { namespace, kind, name }.by(profile))
        }
        Subject::Namespace(_) => of_namespace(profile),
        _ => None,
    };
    let plan = Plan { source: Some(source), by, ..Plan::default() };
    if span.length() == 0 {
        return refused(plan, TOO_SHORT);
    }
    let pods = whose.names.get(&Topic::Pods).map(|pods| &**pods);
    let queries = match subject {
        Subject::Pod { namespace, name, .. } => {
            Ok(sizing.of(&all(&[is("namespace", namespace), is("pod", name)]), None))
        }
        Subject::Workload { namespace, kind, name, .. } => {
            sizing.of_workload(&Workload { namespace, kind, name }, pods)
        }
        Subject::Namespace(name) => match by {
            Some(_) => sizing.of_namespace(name, pods),
            None => Err(NO_OWNERS.into()),
        },
        Subject::Node(_) | Subject::Scaler { .. } => Err(NOT_SIZED.into()),
    };
    match queries {
        Ok(queries) => Plan { queries, ..plan },
        Err(why) => refused(plan, &why),
    }
}

fn refused(plan: Plan, why: &str) -> Plan {
    let refused = [Topic::Cpu, Topic::Memory].map(|topic| (topic, why.to_owned()));
    Plan { refused: refused.into(), ..plan }
}

fn query(id: &'static str, topic: Topic, text: String) -> Query {
    Query { id: id.into(), topic, text, is_instant: true }
}

impl<'a> Sizing<'a> {
    fn new(profile: &'a Profile, span: Span) -> Self {
        Self { profile, span, over: duration(span.length()) }
    }

    fn of_workload(&self, of: &Workload, pods: Option<&[String]>) -> Result<Vec<Query>, String> {
        if self.profile.has_container_rules() {
            let by = of.by(self.profile);
            return Ok(self.of(&of.scope(by), self.owned(of).as_deref()));
        }
        // It wasn't found out which there are.
        let Some(pods) = pods else { return Ok(Vec::new()) };
        if pods.is_empty() {
            return Err(NO_PODS.into());
        }
        if pods.len() > PODS {
            return Err(format!(
                "Sizing reads each of its {} pods' {} in a subquery, about {} samples a measure, \
                 and this Prometheus has no recording rules: it is offered for a workload of at \
                 most {PODS} pods, or one of its pods.",
                pods.len(),
                said(&self.span),
                self.samples(pods.len()),
            ));
        }
        // What was counted is what is read. By the beginning of their names they would be
        // others too.
        Ok(self.of(&all(&[is("namespace", of.namespace), these(pods)]), None))
    }

    fn samples(&self, pods: usize) -> String {
        samples_said(samples(pods, self.span.length(), self.profile.scrape()))
    }

    /// Everything of the containers in `scope`: of each the pod that has the most. `owned`: its
    /// pods, 1 for each, where `scope` has others too.
    fn of(&self, scope: &str, owned: Option<&str>) -> Vec<Query> {
        let each = |id, topic, of_pods: String| {
            let of_pods = match owned {
                Some(owned) => format!("({of_pods}) * on(namespace,pod) group_left() {owned}"),
                None => of_pods,
            };
            query(id, topic, format!("max by (container)({of_pods})"))
        };
        let mut queries = vec![
            each("cpu-p50", Topic::Cpu, self.cpu(scope, Some("0.5"))),
            each("cpu-p95", Topic::Cpu, self.cpu(scope, Some("0.95"))),
            each("cpu-max", Topic::Cpu, self.cpu(scope, None)),
            each("memory-p95", Topic::Memory, self.memory(scope, Some("0.95"))),
            each("memory-max", Topic::Memory, self.memory(scope, None)),
        ];
        let out = self.out_of_memory(scope);
        queries.extend(out.map(|out| each("out-of-memory", Topic::OutOfMemory, out)));
        queries
    }

    /// What each container stayed under for that part of the time, or the most it used.
    fn cpu(&self, scope: &str, part: Option<&str>) -> String {
        if let Some(rule) = self.profile.cpu_rule().filter(|_| self.profile.has_container_rules()) {
            return self.of_rule(rule, scope, part);
        }
        let containers = self.profile.containers(scope);
        let rate = duration(STEP.max(4 * self.profile.scrape()));
        self.within(&format!("sum by ({BY})(rate({CPU}{{{containers}}}[{rate}]))"), part)
    }

    fn memory(&self, scope: &str, part: Option<&str>) -> String {
        if self.profile.has_container_rules() {
            return self.of_rule(MEMORY_RULE, scope, part);
        }
        let containers = self.profile.containers(scope);
        let series = format!("{MEMORY}{{{containers}}}");
        match part {
            Some(_) => self.within(&format!("max by ({BY})({series})"), part),
            // The highest of all samples needs no query inside a query.
            None => format!("max by ({BY})(max_over_time({series}[{}]))", self.over),
        }
    }

    fn of_rule(&self, rule: &str, scope: &str, part: Option<&str>) -> String {
        let series = format!("{rule}{{{}}}[{}]", all(&[scope, IN_RULES]), self.over);
        format!("max by ({BY})({})", over_time(&series, part))
    }

    fn within(&self, query: &str, part: Option<&str>) -> String {
        over_time(&format!("({query})[{}:{}]", self.over, duration(STEP)), part)
    }

    /// The containers that ran out of memory. kube-state-metrics says how one ended last, and
    /// not when: it was in this time if the container was started again in it.
    fn out_of_memory(&self, scope: &str) -> Option<String> {
        if self.profile.has_no_states() || !self.profile.may_have(ENDED) {
            return None;
        }
        let ended = self.profile.states(&all(&["reason=\"OOMKilled\"", scope]));
        let ended = format!("max by ({BY})({ENDED}{{{ended}}}) == 1");
        if !self.profile.may_have(RESTARTS) {
            return Some(ended);
        }
        let states = self.profile.states(scope);
        let again = format!("max by ({BY})(increase({RESTARTS}{{{states}}}[{}])) > 0", self.over);
        Some(format!("({ended}) and on({BY}) ({again})"))
    }

    /// The pods that were its at any time, 1 for each: those of last week's ReplicaSets too.
    /// `None` where only their names say it.
    fn owned(&self, of: &Workload) -> Option<String> {
        let over = &self.over;
        let namespace = is("namespace", of.namespace);
        let owned = |kind: &str| all(&[&*namespace, &is("owner_kind", kind)]);
        let by_it = all(&[owned(of.kind), is("owner_name", of.name)]);
        let ever = |series: String| format!("max_over_time({series}[{over}])");
        match of.by(self.profile) {
            By::Name => None,
            By::Rule => {
                let kind = is("workload_type", &of.kind.to_lowercase());
                let scope = all(&[&namespace, &is("workload", of.name), &kind]);
                let ever = ever(format!("{WORKLOAD_RULE}{{{scope}}}"));
                Some(format!("max by (namespace,pod)({ever})"))
            }
            By::Owner if of.kind == "Deployment" => {
                let pods = self.profile.states(&owned("ReplicaSet"));
                let pods = ever(format!("kube_pod_owner{{{pods}}}"));
                let sets = self.profile.states(&by_it);
                let sets = ever(format!("kube_replicaset_owner{{{sets}}}"));
                Some(format!(
                    "max by (namespace,pod)(label_replace({pods},\"replicaset\",\"$1\",\
                     \"owner_name\",\"(.*)\") * on(namespace,replicaset) group_left() \
                     max by (namespace,replicaset)({sets}))"
                ))
            }
            By::Owner => {
                let pods = self.profile.states(&by_it);
                Some(format!(
                    "max by (namespace,pod)({})",
                    ever(format!("kube_pod_owner{{{pods}}}"))
                ))
            }
        }
    }

    fn pods_of(&self, of: &Workload) -> Listed {
        if let Some(query) = self.owned(of) {
            return Listed { query, is_of_an_hour: false };
        }
        let pods = matches("pod", &pods_named(of.kind, of.name));
        let named = all(&[is("namespace", of.namespace), pods]);
        if !self.profile.has_no_states() && self.profile.may_have("kube_pod_info") {
            let states = self.profile.states(&named);
            let series = format!("kube_pod_info{{{states}}}[{}]", self.over);
            let query = format!("max by (namespace,pod)(max_over_time({series}))");
            return Listed { query, is_of_an_hour: false };
        }
        // A week of cAdvisor's samples would cost as much as all that is asked later.
        let hour = duration(self.span.length().min(HOUR));
        let series = format!("{CPU}{{{}}}[{hour}]", self.profile.containers(&named));
        let query = format!("max by (namespace,pod)(last_over_time({series}))");
        Listed { query, is_of_an_hour: true }
    }

    /// What a suggestion is made of and what was asked for, of each container of a namespace.
    fn of_namespace(&self, name: &str, pods: Option<&[String]>) -> Result<Vec<Query>, String> {
        let Some(pods) = pods else { return Ok(Vec::new()) };
        let has_rules = self.profile.has_container_rules();
        let (many, over) = (pods.len(), said(&self.span));
        if has_rules && many > NAMESPACE {
            return Err(format!(
                "{name} had {many} pods over {over}: the table reads at most {NAMESPACE}. Size its \
                 workloads one at a time."
            ));
        }
        if !has_rules && many > PODS {
            return Err(format!(
                "The table reads each of {name}'s {many} pods' {over} in a subquery, about {} \
                 samples a measure, and this Prometheus has no recording rules: it is offered for \
                 a namespace of at most {PODS} pods. Size its workloads one at a time.",
                self.samples(many)
            ));
        }
        if many == 0 {
            return Ok(Vec::new());
        }
        let namespace = is("namespace", name);
        let scope = match has_rules {
            true => namespace.clone(),
            false => all(&[&*namespace, &these(pods)]),
        };
        // By a rule it is the highest of each container already.
        let highest = |query: String| match has_rules {
            true => query,
            false => format!("max by ({BY})({query})"),
        };
        let mut queries = vec![
            query("cpu-p95", Topic::Cpu, highest(self.cpu(&scope, Some("0.95")))),
            query("memory-max", Topic::Memory, self.memory(&scope, None)),
        ];
        const REQUESTS: &str = "kube_pod_container_resource_requests";
        if !self.profile.has_no_states() && self.profile.may_have(REQUESTS) {
            for (id, resource) in [("cpu-asked", "cpu"), ("memory-asked", "memory")] {
                let states = self.profile.states(&all(&[&*namespace, &is("resource", resource)]));
                let series = format!("{REQUESTS}{{{states}}}[{}]", self.over);
                let text = format!("max by ({BY})(max_over_time({series}))");
                queries.push(query(id, Topic::Quota, text));
            }
        }
        Ok(queries)
    }
}

fn over_time(series: &str, part: Option<&str>) -> String {
    match part {
        Some(part) => format!("quantile_over_time({part}, {series})"),
        None => format!("max_over_time({series})"),
    }
}

fn these(pods: &[String]) -> String {
    let mut pods: Vec<_> = pods.iter().collect();
    pods.sort_unstable();
    is_one_of("pod", &pods)
}

/// The names of the pods in an answer to [`whose`].
pub(crate) fn pods(series: &[Series]) -> Vec<String> {
    let names = series.iter().map(|series| series.label("pod")).filter(|name| !name.is_empty());
    names.collect::<BTreeSet<_>>().into_iter().map(str::to_owned).collect()
}

/// What one container used, at the pod that used the most: CPU in cores, memory in bytes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Figures {
    pub container: String,
    pub cpu_p50: Option<f64>,
    pub cpu_p95: Option<f64>,
    pub cpu_max: Option<f64>,
    pub memory_p95: Option<f64>,
    pub memory_max: Option<f64>,
    /// It ran out of memory in this time.
    pub ran_out: bool,
}

fn highest(so_far: &mut Option<f64>, value: f64) {
    *so_far = Some(so_far.map_or(value, |so_far| so_far.max(value)));
}

/// What was read of a pod or a workload, by the container's name.
pub fn figures(reading: &Reading) -> Vec<Figures> {
    let mut all: BTreeMap<&str, Figures> = BTreeMap::new();
    for id in ["cpu-p50", "cpu-p95", "cpu-max", "memory-p95", "memory-max", "out-of-memory"] {
        for series in reading.series(id) {
            let container = series.label("container");
            let Some(value) = series.last().filter(|it| it.is_finite() && !container.is_empty())
            else {
                continue;
            };
            let one = all.entry(container).or_default();
            match id {
                "cpu-p50" => highest(&mut one.cpu_p50, value),
                "cpu-p95" => highest(&mut one.cpu_p95, value),
                "cpu-max" => highest(&mut one.cpu_max, value),
                "memory-p95" => highest(&mut one.memory_p95, value),
                "memory-max" => highest(&mut one.memory_max, value),
                _ => one.ran_out |= value > 0.0,
            }
        }
    }
    let was_read = |one: &Figures| {
        let all = [one.cpu_p50, one.cpu_p95, one.cpu_max, one.memory_p95, one.memory_max];
        all.iter().any(Option::is_some)
    };
    let named = |(name, one): (&str, Figures)| Figures { container: name.into(), ..one };
    all.into_iter().filter(|(_, one)| was_read(one)).map(named).collect()
}

/// How much CPU to ask for where it stayed under `p95`, in cores: 5m at least, and in steps
/// of that.
pub fn cpu_request(p95: f64) -> f64 {
    (((p95 * HEADROOM * 1_000.0) / 5.0).ceil() * 5.0).max(5.0) / 1_000.0
}

/// How much memory to ask for and to allow where the most was `max`, in bytes: whole Mi.
pub fn memory_request(max: f64) -> f64 {
    (max * HEADROOM / MEGA).ceil().max(1.0) * MEGA
}

/// One container of a namespace's workload, at the pod that used the most.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    /// `Deployment`; empty for a pod that is nobody's, whose own name is `workload`.
    pub kind: String,
    pub workload: String,
    pub container: String,
    /// How many pods it had in this time.
    pub pods: usize,
    pub cpu_asked: Option<f64>,
    pub cpu_p95: Option<f64>,
    pub memory_asked: Option<f64>,
    pub memory_max: Option<f64>,
}

impl Row {
    /// How much more CPU it asks for than it needs, in cores; less than nothing if it is too
    /// little.
    pub fn cpu_spare(&self) -> Option<f64> {
        Some(self.cpu_asked? - cpu_request(self.cpu_p95?))
    }

    pub fn memory_spare(&self) -> Option<f64> {
        Some(self.memory_asked? - memory_request(self.memory_max?))
    }

    fn id(&self) -> (&str, &str, &str) {
        (&self.kind, &self.workload, &self.container)
    }
}

/// What was read of a namespace, by the container's name within its workload's.
pub fn rows(reading: &Reading) -> Vec<Row> {
    let owners: HashMap<&str, (&str, &str)> = reading
        .series(WHOSE)
        .iter()
        .filter(|series| !series.label("pod").is_empty() && !series.label("workload").is_empty())
        .map(|series| {
            let of = (kind(series.label("workload_type")), series.label("workload"));
            (series.label("pod"), of)
        })
        .collect();
    let mut all: BTreeMap<_, (Row, BTreeSet<&str>)> = BTreeMap::new();
    // What is asked for comes last: beside one that used nothing it says nothing.
    for id in ["cpu-p95", "memory-max", "cpu-asked", "memory-asked"] {
        for series in reading.series(id) {
            let (pod, container) = (series.label("pod"), series.label("container"));
            if pod.is_empty() || ["", "POD"].contains(&container) {
                continue;
            }
            let Some(value) = series.last().filter(|value| value.is_finite()) else { continue };
            let (kind, workload) = owners.get(pod).copied().unwrap_or(("", pod));
            let key = (kind, workload, container);
            if id.ends_with("asked") && !all.contains_key(&key) {
                continue;
            }
            let (row, pods) = all.entry(key).or_default();
            pods.insert(pod);
            highest(
                match id {
                    "cpu-p95" => &mut row.cpu_p95,
                    "memory-max" => &mut row.memory_max,
                    "cpu-asked" => &mut row.cpu_asked,
                    _ => &mut row.memory_asked,
                },
                value,
            );
        }
    }
    let row = |((kind, workload, container), (row, pods)): ((&str, &str, &str), (Row, _))| {
        let pods: BTreeSet<&str> = pods;
        Row {
            kind: kind.into(),
            workload: workload.into(),
            container: container.into(),
            pods: pods.len(),
            ..row
        }
    };
    all.into_iter().map(row).collect()
}

/// `rows` by how much more they ask for than they need, the most first; those of which that
/// isn't known last, by name.
pub fn sort(rows: &mut [Row], spare: fn(&Row) -> Option<f64>) {
    rows.sort_by(|a, b| {
        let most = |row| spare(row).unwrap_or(f64::NEG_INFINITY);
        most(b).total_cmp(&most(a)).then_with(|| a.id().cmp(&b.id()))
    });
}
