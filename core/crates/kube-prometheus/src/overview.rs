//! What a cluster as a whole asks: what it uses against what it has, by namespace, and node
//! by node. And what is in a volume.

use crate::cost::{Of, is_too_many, ranked_over};
use crate::page::{IN_RULES, highest};
use crate::profile::{
    CPU, MEMORY, MEMORY_RULE, NODE_CPU_RULE, NODE_CPUS_RULE, NODE_MEMORY_RULE, Profile,
};
use crate::query::{Resource, Share, all, duration, is, is_one_of, union};
use crate::span::Span;

/// Out of which series something is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// Rules of the kubernetes-mixin: means of five minutes.
    Rules,
    NodeExporter,
    /// cAdvisor's, container by container.
    Containers,
}

/// What a chart of the overview asks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Overview {
    /// One for each resource. Its parts are `usage`, and beside it `requests`, `limits`,
    /// `allocatable` and `capacity`, as far as the server has them.
    pub queries: Vec<(Resource, String)>,
    pub source: Option<Source>,
    /// Why what is used isn't asked. The rest is all the same.
    pub refused: Option<String>,
}

/// How many namespaces have a line of their own.
const NAMESPACES: usize = 8;

const BOTH: [Resource; 2] = [Resource::Cpu, Resource::Memory];

impl Profile {
    /// Why all containers of a cluster aren't read over `span`, where they aren't.
    fn is_cluster_too_much(&self, span: &Span) -> Option<String> {
        self.is_too_much(Of::Cluster, span.length())
    }

    /// What the nodes have, together or each.
    fn of_nodes(&self, what: &str, resource: Resource, is_sum: bool) -> String {
        let metric = format!("kube_node_status_{what}");
        let series = match self.states_version() {
            Some(1) => format!("{metric}_{}{{{}}}", resource.old_name(), self.states("")),
            _ => format!("{metric}{{{}}}", self.states(&is("resource", resource.name()))),
        };
        let each = format!("max by (node)({series})");
        if is_sum { format!("sum({each})") } else { each }
    }

    /// What a cluster uses, asks for and has.
    pub fn cluster(&self, span: &Span) -> Overview {
        let too_much = self.is_cluster_too_much(span);
        let source = if self.has_node_rules() {
            Some(Source::Rules)
        } else if self.has_node_exporter() {
            Some(Source::NodeExporter)
        } else {
            too_much.is_none().then_some(Source::Containers)
        };
        let step = span.step;
        let containers = self.usage("", false, step, str::to_owned);
        let window = self.window(step);
        const BUSY: &str = "mode!~\"idle|iowait|steal\"";
        const TOTAL: &str = "node_memory_MemTotal_bytes";
        let usage = |resource| {
            Some(match (source?, resource) {
                // A share of each node, times what it has.
                (Source::Rules, Resource::Cpu) => {
                    format!("sum({NODE_CPU_RULE} * on(instance) {NODE_CPUS_RULE})")
                }
                (Source::Rules, Resource::Memory) => {
                    format!("sum({NODE_MEMORY_RULE} * on(instance) {TOTAL})")
                }
                (Source::NodeExporter, Resource::Cpu) => {
                    format!("sum(rate(node_cpu_seconds_total{{{BUSY}}}[{window}]))")
                }
                (Source::NodeExporter, Resource::Memory) => {
                    format!("sum({TOTAL} - node_memory_MemAvailable_bytes)")
                }
                (Source::Containers, Resource::Cpu) => format!("sum({})", containers.cpu),
                (Source::Containers, Resource::Memory) => format!("sum({})", containers.memory),
            })
        };
        let of = |resource| {
            let mut parts: Vec<_> =
                usage(resource).into_iter().map(|usage| (usage, "usage")).collect();
            if !self.has_no_states() {
                parts.extend([
                    (self.sum_of(Share::Requests, resource, "", ""), "requests"),
                    (self.sum_of(Share::Limits, resource, "", ""), "limits"),
                    (self.of_nodes("allocatable", resource, true), "allocatable"),
                    (self.of_nodes("capacity", resource, true), "capacity"),
                ]);
            }
            (!parts.is_empty()).then(|| (resource, union(&parts)))
        };
        Overview {
            queries: BOTH.into_iter().filter_map(of).collect(),
            source,
            refused: too_much.filter(|_| source.is_none()),
        }
    }

    /// Out of what the CPU of each of these namespaces is read, or why it isn't.
    fn source_of_namespaces(&self, span: &Span, among: &[String]) -> Result<Source, String> {
        if let Some(why) = is_too_many(among.len()) {
            return Err(why);
        }
        match self.cpu_rule() {
            Some(_) => Ok(Source::Rules),
            None => self.is_cluster_too_much(span).map_or(Ok(Source::Containers), Err),
        }
    }

    /// Asks which namespaces use the most CPU over the whole of `span`, and what is to be
    /// said of that. An instant query for its end; `None` where it would be too much. `among`:
    /// those that were picked, or none for all.
    pub fn largest_namespaces(
        &self,
        span: &Span,
        among: &[String],
    ) -> Option<(String, Option<String>)> {
        let picked = picked(among);
        let ranked = |series: usize| ranked_over(series, span.length(), self.scrape());
        let all_series = self.count(CPU).unwrap_or(0);
        let (each, note) = match self.source_of_namespaces(span, among).ok()? {
            Source::Rules => {
                let rule = self.cpu_rule()?;
                let (over, note) = ranked(self.count(rule).unwrap_or(all_series));
                let (scope, over) = (all(&[&*picked, IN_RULES]), duration(over));
                let mean = format!("avg_over_time({rule}{{{scope}}}[{over}])");
                (format!("max by (namespace,pod,container)({mean})"), note)
            }
            _ => {
                let (over, note) = ranked(all_series);
                let scope = self.containers(&picked);
                (format!("rate({CPU}{{{scope}}}[{}])", duration(over)), note)
            }
        };
        Some((format!("topk({NAMESPACES}, sum by (namespace)({each}))"), note))
    }

    /// The CPU of the namespaces that were picked: together, and of `largest` each. The parts
    /// are `total` and `each`.
    pub fn namespaces(&self, span: &Span, among: &[String], largest: &[String]) -> Overview {
        let source = match self.source_of_namespaces(span, among) {
            Ok(source) => source,
            Err(why) => return Overview { refused: Some(why), ..Overview::default() },
        };
        let usage = |names: &[String]| {
            let scope = picked(names);
            self.usage(&scope, source == Source::Rules, span.step, str::to_owned).cpu
        };
        let mut parts = vec![(format!("sum({})", usage(among)), "total")];
        if !largest.is_empty() {
            parts.push((format!("sum by (namespace)({})", usage(largest)), "each"));
        }
        let queries = vec![(Resource::Cpu, union(&parts))];
        Overview { queries, source: Some(source), refused: None }
    }

    /// What each node uses, by [`label_of_node`](Self::label_of_node) or `node`, and what it
    /// has, by `node`. A point for each cell of its row ([`Span::in_cells`]).
    pub fn nodes(&self, span: &Span) -> Overview {
        let step = span.step;
        let refused = |why: String| Overview { refused: Some(why), ..Overview::default() };
        let (source, cpu, memory) = if let Some(rule) =
            self.cpu_rule().filter(|_| self.has_container_rules())
        {
            let of = |rule: &str| {
                let series = highest(&format!("{rule}{{{IN_RULES}}}"), step);
                format!("sum by (node)(max by (node,namespace,pod,container)({series}))")
            };
            (Source::Rules, of(rule), of(MEMORY_RULE))
        } else {
            if let Some(why) = self.is_cluster_too_much(span) {
                return refused(why);
            }
            let Some(label) = self.label_of_node() else {
                let why = "cAdvisor's series here name no node (neither node nor instance): the \
                           nodes' usage can't be told apart.";
                return refused(why.into());
            };
            let scope = self.containers("");
            let (by, window) = (format!("{label},namespace,pod,container"), self.window(step));
            let memory = highest(&format!("{MEMORY}{{{scope}}}"), step);
            let cpu = format!("sum by ({by})(rate({CPU}{{{scope}}}[{window}]))");
            let cpu = format!("sum by ({label})({cpu})");
            let memory = format!("sum by ({label})(max by ({by})({memory}))");
            (Source::Containers, cpu, memory)
        };
        let of = |(resource, usage)| {
            let mut parts = vec![(usage, "usage")];
            if !self.has_no_states() {
                parts.push((self.of_nodes("allocatable", resource, false), "allocatable"));
            }
            (resource, union(&parts))
        };
        let queries = [(Resource::Cpu, cpu), (Resource::Memory, memory)].map(of).into();
        Overview { queries, source: Some(source), refused: None }
    }
}

fn picked(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [name] => is("namespace", name),
        names => is_one_of("namespace", names),
    }
}

const USED: &str = "kubelet_volume_stats_used_bytes";
const CAPACITY: &str = "kubelet_volume_stats_capacity_bytes";
const FREE: &str = "kubelet_volume_stats_available_bytes";

/// What the kubelet says of the volume of a claim.
#[derive(Clone, Copy, Debug)]
pub struct Volume<'a> {
    pub namespace: &'a str,
    pub claim: &'a str,
}

impl Volume<'_> {
    fn scope(&self) -> String {
        all(&[is("namespace", self.namespace), is("persistentvolumeclaim", self.claim)])
    }

    /// What is in it and what there is room for. The parts are `used` and `capacity`.
    pub fn filled(&self) -> String {
        let of = |metric| format!("sum({metric}{{{}}})", self.scope());
        union(&[(of(USED), "used"), (of(CAPACITY), "capacity")])
    }

    /// How much is free, and by how many bytes a second it gets less, over the last six hours.
    /// An instant query, of the parts `free` and `fills`.
    pub fn fills(&self) -> String {
        let scope = self.scope();
        let free = format!("sum({FREE}{{{scope}}})");
        union(&[(free, "free"), (format!("-sum(deriv({FREE}{{{scope}}}[6h]))"), "fills")])
    }

    /// Which part of its files' places is taken.
    pub fn inodes(&self) -> String {
        let of = |what| format!("sum(kubelet_volume_stats_{what}{{{}}})", self.scope());
        format!("{} / {}", of("inodes_used"), of("inodes"))
    }
}

/// What is in every volume of these namespaces, or of all with none named, by namespace and
/// claim. An instant query, of the parts `used` and `capacity`; or why there is none.
pub fn volumes(namespaces: &[String]) -> Result<String, String> {
    if let Some(why) = is_too_many(namespaces.len()) {
        return Err(why);
    }
    let of = |metric| {
        let scope = match namespaces {
            [] => String::new(),
            names => format!("{{{}}}", picked(names)),
        };
        format!("sum by (namespace, persistentvolumeclaim) ({metric}{scope})")
    };
    Ok(union(&[(of(USED), "used"), (of(CAPACITY), "capacity")]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::span::Range;

    fn cells(range: Range) -> Span {
        over(range).in_cells()
    }

    fn over(range: Range) -> Span {
        range.span(30, 1_800_000_000)
    }

    fn profile(metrics: &[(&str, usize)]) -> Profile {
        let metrics = metrics.iter().map(|(name, count)| ((*name).to_owned(), *count)).collect();
        Profile {
            metrics: Some(metrics),
            scrape: Some(30),
            node_label: Some("instance"),
            ..Profile::default()
        }
    }

    const REQUESTS: (&str, usize) = ("kube_pod_container_resource_requests", 9);
    const RULE: &str = "node_namespace_pod_container:container_cpu_usage_seconds_total:sum_rate5m";

    fn parts(query: &str) -> Vec<&str> {
        query.split("\"overterm_s\",\"").skip(1).map(|it| it.split('"').next().unwrap()).collect()
    }

    #[test]
    fn a_cluster_is_read_from_what_is_cheapest() {
        let raw = profile(&[(CPU, 10_000), REQUESTS]);
        let hour = raw.cluster(&over(Range::Hour));
        let (resource, cpu) = &hour.queries[0];
        assert_eq!((hour.source, *resource), (Some(Source::Containers), Resource::Cpu));
        assert_eq!(parts(cpu), ["usage", "requests", "limits", "allocatable", "capacity"]);
        assert!(cpu.starts_with(
            "label_replace(sum(sum by (namespace,pod,container)(rate(container_cpu_usage_"
        ));
        assert!(cpu.contains(r#"sum(max by (node)(kube_node_status_capacity{resource="cpu"}))"#));
        // A day of it is too much; what is asked for and what there is isn't.
        let day = raw.cluster(&over(Range::Day));
        assert_eq!((day.source, parts(&day.queries[1].1).len()), (None, 4));
        assert!(day.refused.unwrap().contains("over 24h would read about 29M samples"));

        let exporter = profile(&[
            (CPU, 10_000),
            ("node_cpu_seconds_total", 9),
            ("node_memory_MemAvailable_bytes", 9),
            ("node_memory_MemTotal_bytes", 9),
        ]);
        let week = exporter.cluster(&over(Range::Week));
        assert_eq!((week.source, week.refused), (Some(Source::NodeExporter), None));
        assert_eq!(parts(&week.queries[0].1), ["usage"]);
        assert!(
            week.queries[0].1.contains("node_cpu_seconds_total{mode!~\"idle|iowait|steal\"}[31m]")
        );

        let rules = profile(&[
            (NODE_CPU_RULE, 9),
            (NODE_CPUS_RULE, 9),
            (NODE_MEMORY_RULE, 9),
            ("node_memory_MemTotal_bytes", 9),
        ]);
        assert_eq!(rules.cluster(&over(Range::Week)).source, Some(Source::Rules));
        assert_eq!(profile(&[(CPU, 9)]).cluster(&over(Range::Week)).queries, []);
    }

    #[test]
    fn old_states_have_old_names() {
        let old = profile(&[("kube_pod_container_resource_requests_cpu_cores", 9)]);
        let cpu = &old.cluster(&over(Range::Hour)).queries[0].1;
        assert!(cpu.contains("max by (node)(kube_node_status_allocatable_cpu_cores{})"), "{cpu}");
        assert!(cpu.contains("(kube_pod_container_resource_limits_cpu_cores{}) * on"), "{cpu}");
        let active = "cluster:namespace:pod_cpu:active:kube_pod_container_resource_requests";
        let cpu = &profile(&[REQUESTS, (active, 9)]).cluster(&over(Range::Hour)).queries[0].1;
        let by = "sum(max by (namespace,pod,container,node)";
        assert!(cpu.contains(&format!("{by}({active}))")), "{cpu}");
    }

    #[test]
    fn the_largest_namespaces_have_their_own_lines() {
        let raw = profile(&[(CPU, 10_000)]);
        let (ask, note) = raw.largest_namespaces(&over(Range::SixHours), &[]).unwrap();
        assert!(ask.starts_with("topk(8, sum by (namespace)(rate(container_cpu_usage_seconds"));
        assert!(ask.ends_with("}[6h])))") && note.is_none(), "{ask}");
        assert_eq!(raw.largest_namespaces(&over(Range::Day), &[]), None);
        assert!(raw.namespaces(&over(Range::Day), &[], &[]).refused.is_some());
        let [shop, web, a] = ["shop", "web", "a"].map(str::to_owned);
        let lines = raw.namespaces(&over(Range::Hour), &[shop.clone(), web], &[shop]);
        let query = &lines.queries[0].1;
        assert_eq!(parts(query), ["total", "each"]);
        assert!(query.contains(r#"namespace=~"shop|web"}[2m])"#), "{query}");
        assert!(query.contains(r#"sum by (namespace)(sum by (namespace,pod,container)("#));
        assert!(query.contains(r#",namespace="shop"}[2m])"#), "{query}");
        let one = raw.namespaces(&over(Range::Hour), &[a], &[]);
        assert_eq!(parts(&one.queries[0].1), ["total"]);

        let rules = profile(&[(RULE, 10_000)]);
        let (ask, note) = rules.largest_namespaces(&over(Range::Week), &[]).unwrap();
        assert!(ask.contains(r#"{container!="",container!="POD"}[24h])"#), "{ask}");
        assert_eq!(note.as_deref(), Some("ranked by the last 24h"));
        assert_eq!(rules.namespaces(&over(Range::Week), &[], &[]).source, Some(Source::Rules));
    }

    #[test]
    fn a_nodes_row_has_sixty_cells() {
        assert_eq!(Range::ALL.map(|range| cells(range).step), [15, 60, 360, 1_440, 10_080]);
        let raw = profile(&[(CPU, 9), REQUESTS]);
        let hour = raw.nodes(&cells(Range::Hour));
        let (cpu, memory) = (&hour.queries[0].1, &hour.queries[1].1);
        assert!(
            cpu.starts_with("label_replace(sum by (instance)(sum by (instance,namespace,pod,"),
            "{cpu}"
        );
        assert!(cpu.contains(r#"max by (node)(kube_node_status_allocatable{resource="cpu"})"#));
        assert!(!memory.contains("max_over_time"));
        assert!(raw.nodes(&cells(Range::SixHours)).queries[1].1.contains("}[6m])"));
        assert!(raw.nodes(&cells(Range::Day)).refused.is_some());
        let mut nameless = raw.clone();
        nameless.node_label = None;
        assert!(nameless.nodes(&cells(Range::Hour)).refused.unwrap().contains("name no node"));
        let rules = profile(&[(RULE, 9), (MEMORY_RULE, 9)]);
        let week = rules.nodes(&cells(Range::Week));
        assert_eq!((week.source, parts(&week.queries[0].1).len()), (Some(Source::Rules), 1));
        assert!(
            week.queries[0].1.contains("(max by (node,namespace,pod,container)(max_over_time(")
        );
    }

    #[test]
    fn a_volume_is_a_claims() {
        let volume = Volume { namespace: "shop", claim: "data" };
        let scope = r#"{namespace="shop",persistentvolumeclaim="data"}"#;
        assert_eq!(parts(&volume.filled()), ["used", "capacity"]);
        assert!(volume.fills().contains(&format!("-sum(deriv({FREE}{scope}[6h]))")));
        assert!(
            volume
                .inodes()
                .contains(&format!("used{scope}) / sum(kubelet_volume_stats_inodes{scope})"))
        );
        let shop = volumes(&["shop".into()]).unwrap();
        assert!(shop.contains("used_bytes{namespace=\"shop\"}"));
        assert!(volumes(&[]).unwrap().contains("used_bytes)"));
    }

    #[test]
    fn a_long_list_of_names_is_no_query() {
        let names: Vec<String> = (0..51).map(|at| format!("shop-{at}")).collect();
        let why = is_too_many(51);
        for profile in [profile(&[(CPU, 9)]), profile(&[(RULE, 9), (MEMORY_RULE, 9)])] {
            let hour = over(Range::Hour);
            let refused = profile.namespaces(&hour, &names, &[]);
            assert_eq!((refused.queries.len(), refused.refused), (0, why.clone()));
            assert_eq!(profile.largest_namespaces(&hour, &names), None);
            assert_eq!(profile.namespaces(&hour, &names[1..], &[]).queries.len(), 1);
        }
        assert_eq!(volumes(&names).err(), why);
    }
}
