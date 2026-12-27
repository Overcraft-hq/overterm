use super::*;
use crate::answer::{Answer, Series};

fn profile(metrics: &[&str]) -> Profile {
    let metrics = metrics.iter().map(|name| ((*name).to_owned(), 100)).collect();
    Profile {
        metrics: Some(metrics),
        scrape: Some(30),
        node_label: Some("node"),
        ..Profile::default()
    }
}

const STATES: [&str; 3] =
    ["kube_pod_container_resource_requests", "kube_pod_owner", "kube_replicaset_owner"];
const RULES: [&str; 2] = [
    "node_namespace_pod_container:container_cpu_usage_seconds_total:sum_rate5m",
    crate::profile::MEMORY_RULE,
];

fn all_topics() -> BTreeSet<Topic> {
    use Topic::*;
    [
        Cpu,
        CpuPeaks,
        Memory,
        ResidentMemory,
        Throttling,
        Network,
        Storage,
        Restarts,
        OutOfMemory,
        Replicas,
        Revisions,
        Scaler,
        ScalerMetrics,
        Pods,
        Conditions,
        CpuOfPods,
        MemoryOfPods,
        Phases,
        Quota,
        Idle,
        Disks,
        NodeNetwork,
        Gpus,
        Saved,
    ]
    .into()
}

const HOUR: Span = Span { start: 0, end: 3_600, step: 30 };
const DAY: Span = Span { start: 0, end: 86_400, step: 300 };
const WEEK: Span = Span { start: 0, end: 7 * 86_400, step: 1_800 };

fn pod() -> Subject {
    let (namespace, name) = ("shop".into(), "api-1".into());
    Subject::Pod { namespace, name, has_cpu_limit: true, is_on_nodes_network: false }
}

fn workload(kind: &str) -> Subject {
    let (namespace, name) = ("shop".into(), "api".into());
    Subject::Workload { namespace, kind: kind.into(), name, scaler: None }
}

fn plan(subject: &Subject, span: Span, profile: &Profile) -> Plan {
    ranked(subject, span, profile, None)
}

fn ranked(subject: &Subject, span: Span, profile: &Profile, ranking: Option<&Ranking>) -> Plan {
    Page { subject, topics: &all_topics(), span, saved: &[] }.plan(profile, ranking)
}

fn text<'a>(plan: &'a Plan, id: &str) -> &'a str {
    match plan.queries.iter().find(|query| query.id == id) {
        Some(query) => &query.text,
        None => panic!("no {id} in {:?}", plan.refused),
    }
}

const CONTAINERS: &str = r#"container!="",image!="",container!="POD""#;

#[test]
fn a_pods_containers_are_read_each_by_itself() {
    let page = plan(&pod(), HOUR, &Profile::default());
    let scope = r#"namespace="shop",pod="api-1""#;
    assert_eq!(
        text(&page, "cpu"),
        format!(
            "sum by (container)(rate(container_cpu_usage_seconds_total{{{CONTAINERS},{scope}}}[4m]))"
        )
    );
    assert_eq!(
        text(&page, "memory"),
        format!("max by (container)(container_memory_working_set_bytes{{{CONTAINERS},{scope}}})")
    );
    // The sandbox has the traffic, and no container's name.
    assert!(text(&page, "network").starts_with(&format!(
        "label_replace(sum(rate(container_network_receive_bytes_total{{{scope}}}[4m])),\"overterm_s\""
    )));
    let restarts = format!("kube_pod_container_status_restarts_total{{{scope}}}");
    let by = "max by (namespace,pod,container)";
    assert_eq!(
        text(&page, "restarts"),
        format!("sum(clamp_min({by}({restarts}) - {by}({restarts} offset 30s), 0))")
    );
    let out = text(&page, "out-of-memory");
    assert!(out.starts_with("max by (container)((clamp_min("), "{out}");
    assert!(out.contains(" > 0) and on(namespace,pod,container) (kube_pod_container_status_last_"));
    assert!(out.contains(" or max by (container)(increase(container_oom_events_total{"));
    assert!(out.ends_with("}[90s]) > 0)"), "{out}");
    let throttling = text(&page, "throttling");
    assert!(throttling.contains("}[5m])) / sum by (container)(increase("), "{throttling}");
    assert!(!page.queries.iter().any(|query| query.id == "peaks" || query.id == "gpus"));
    assert_eq!((page.notes.len(), page.source), (0, Some(Source::Containers)));
}

#[test]
fn a_long_stretch_keeps_its_peaks_and_reads_rules() {
    let page = plan(&pod(), DAY, &Profile::default());
    assert!(text(&page, "memory").starts_with("max by (container)(max_over_time(container_mem"));
    assert!(text(&page, "memory").ends_with("}[5m]))"));
    let peaks = text(&page, "peaks");
    assert!(peaks.starts_with("max_over_time(sum by (container)(rate("), "{peaks}");
    assert!(peaks.ends_with("}[4m]))[5m:1m])"), "{peaks}");
    let ruled = profile(&[&STATES[..], &RULES].concat());
    let page = plan(&pod(), DAY, &ruled);
    assert_eq!(
        text(&page, "cpu"),
        format!(
            "max by (container)({}{{namespace=\"shop\",pod=\"api-1\",container!=\"\",\
             container!=\"POD\"}})",
            RULES[0]
        )
    );
    assert_eq!(page.source, Some(Source::Rules));
    // An hour of one pod is little, and shows more.
    assert_eq!(plan(&pod(), HOUR, &ruled).source, Some(Source::Containers));
}

#[test]
fn what_isnt_there_is_refused_with_a_reason() {
    let mut on_node = pod();
    if let Subject::Pod { is_on_nodes_network, has_cpu_limit, .. } = &mut on_node {
        (*is_on_nodes_network, *has_cpu_limit) = (true, false);
    }
    let few = profile(&["container_cpu_usage_seconds_total"]);
    let page = plan(&on_node, HOUR, &few);
    let refused: Vec<_> = page.refused.keys().copied().collect();
    use Topic::*;
    for topic in [Throttling, Network, Storage, Restarts, OutOfMemory, Gpus] {
        assert!(refused.contains(&topic), "{topic:?}");
    }
    assert_eq!(page.notes, [NO_STATES]);
    let ids: Vec<_> = page.queries.iter().map(|query| &*query.id).collect();
    assert_eq!(ids, ["cpu", "memory"]);
    // Only what is wanted is asked, or refused.
    let subject = pod();
    let page = Page { subject: &subject, topics: &[Cpu].into(), span: HOUR, saved: &[] };
    let plan = page.plan(&few, None);
    assert_eq!((plan.queries.len(), plan.refused.len()), (1, 0));
}

#[test]
fn whose_a_pod_is_is_known_in_three_ways() {
    let named =
        plan(&workload("Deployment"), HOUR, &profile(&["container_cpu_usage_seconds_total"]));
    assert_eq!(named.by, Some(By::Name));
    let letters = "[bcdfghjklmnpqrstvwxz2456789]";
    assert_eq!(
        text(&named, "cpu"),
        format!(
            "sum(sum by (namespace,pod,container)(rate(container_cpu_usage_seconds_total\
             {{{CONTAINERS},namespace=\"shop\",pod=~\"api-{letters}{{1,10}}-{letters}{{5}}\"}}[2m])))"
        )
    );
    assert!(text(&named, "revisions").contains(&format!("\"pod\",\"(.+)-{letters}{{5}}\"")));

    let owned = plan(&workload("Deployment"), HOUR, &profile(&STATES));
    assert_eq!(owned.by, Some(By::Owner));
    let cpu = text(&owned, "cpu");
    assert!(cpu.contains(r#"namespace="shop",pod=~"api-.+"}[2m]))"#), "{cpu}");
    assert!(cpu.contains(") * on(namespace,pod) group_left() max by (namespace,pod,replicaset)("));
    assert!(cpu.contains(
        r#"kube_replicaset_owner{namespace="shop",owner_kind="Deployment",owner_name="api"}"#
    ));
    assert!(text(&owned, "revisions").starts_with("sum by (replicaset)((sum by (namespace,pod,"));
    assert!(text(&owned, "revisions").contains(" group_left(replicaset) max by "));
    let set = plan(&workload("StatefulSet"), HOUR, &profile(&STATES));
    assert!(text(&set, "cpu").ends_with(
        r#"max by (namespace,pod)(kube_pod_owner{namespace="shop",owner_kind="StatefulSet",owner_name="api"}))"#
    ));
    assert!(!set.queries.iter().any(|query| query.id == "revisions"));

    let mut metrics = STATES.to_vec();
    metrics.push(crate::profile::WORKLOAD_RULE);
    let ruled = plan(&workload("DaemonSet"), HOUR, &profile(&metrics));
    assert_eq!(ruled.by, Some(By::Rule));
    assert!(
        text(&ruled, "cpu")
            .ends_with(r#"relabel{namespace="shop",workload="api",workload_type="daemonset"}))"#)
    );
    assert_eq!(plan(&workload("Job"), HOUR, &profile(&metrics)).by, Some(By::Owner));
    assert_eq!(pods_named("StatefulSet", "db.a"), "db\\.a-[0-9]+");
}

#[test]
fn a_long_name_is_cut_where_kubernetes_cuts_it() {
    let name = "a".repeat(70);
    let of = Workload { namespace: "shop", kind: "Job", name: &name };
    let begins = format!("pod=~\"{}.+\"", "a".repeat(58));
    assert!(of.scope(By::Owner).ends_with(&begins), "{}", of.scope(By::Owner));
}

#[test]
fn a_workload_says_how_many_it_has() {
    let page = plan(&workload("Deployment"), HOUR, &profile(&STATES));
    let of = |metric: &str| format!("max({metric}{{namespace=\"shop\",deployment=\"api\"}})");
    assert_eq!(
        text(&page, "replicas"),
        union(&[
            (of("kube_deployment_spec_replicas"), "desired"),
            (of("kube_deployment_status_replicas_available"), "available"),
            (of("kube_deployment_status_replicas_unavailable"), "unavailable"),
        ])
    );
    let other = plan(&workload("Rollout"), HOUR, &profile(&STATES));
    assert!(!other.queries.iter().any(|query| query.id == "replicas"));
}

#[test]
fn an_autoscaler_has_old_names_and_new_ones() {
    let subject = Subject::Scaler { namespace: "shop".into(), name: "api".into() };
    let page = plan(&subject, HOUR, &Profile::default());
    assert!(text(&page, "scaler").contains(
        r#"max(kube_horizontalpodautoscaler_spec_max_replicas{namespace="shop",horizontalpodautoscaler="api"})"#
    ));
    assert!(text(&page, "scaler-metrics").contains("by (metric_name,metric_target_type)"));
    let old = profile(&["kube_pod_container_resource_requests_cpu_cores"]);
    let page = plan(&subject, HOUR, &old);
    assert!(
        text(&page, "scaler")
            .contains(r#"max(kube_hpa_status_current_replicas{namespace="shop",hpa="api"})"#)
    );
    assert_eq!((page.refused.len(), &*page.notes), (1, &[OLD_STATES.to_owned()][..]));
    // The same from its workload's page.
    let mut of = workload("Deployment");
    if let Subject::Workload { scaler, .. } = &mut of {
        *scaler = Some("api".into());
    }
    assert!(text(&plan(&of, HOUR, &old), "scaler").contains("hpa=\"api\""));
}

fn node_plan(metrics: &[&str]) -> Plan {
    plan(&Subject::Node("node-1".into()), HOUR, &profile(metrics))
}

#[test]
fn a_nodes_use_stands_beside_what_is_asked_for() {
    let exporter =
        ["node_uname_info", "node_filesystem_avail_bytes", "node_network_receive_bytes_total"];
    let page = node_plan(&[&STATES[..], &exporter].concat());
    let cpu = text(&page, "cpu");
    assert!(cpu.contains(r#",node="node-1"}[2m]))),"overterm_s","usage""#), "{cpu}");
    let requests = "(kube_pod_container_resource_requests{node=\"node-1\",resource=\"cpu\"}) \
                    * on(namespace,pod) group_left() max by (namespace,pod)\
                    (kube_pod_status_phase{phase=~\"Pending|Running\"} == 1))";
    assert!(cpu.contains(requests), "{cpu}");
    let on = "on(instance) group_left(nodename) max by (instance,nodename)\
              (node_uname_info{nodename=\"node-1\"})";
    assert!(text(&page, "memory").contains(on) && text(&page, "memory").contains("\"total\""));
    assert!(text(&page, "disks").contains("max by (mountpoint)((max by (instance,mountpoint)"));
    assert!(text(&page, "node-network").contains(on));
    assert!(text(&page, "pods").starts_with("count(max by (namespace,pod)(kube_pod_info{node="));
    let conditions = text(&page, "conditions");
    assert!(conditions.contains("status=\"true\"}) == 1 or label_replace(max(kube_node_spec_"));
}

#[test]
fn a_node_that_nothing_names_has_no_use() {
    let mut profile = profile(&STATES);
    profile.node_label = None;
    let page = plan(&Subject::Node("node-1".into()), HOUR, &profile);
    use Topic::*;
    let refused: Vec<_> = page.refused.keys().copied().collect();
    assert_eq!(refused, [Cpu, Memory, CpuOfPods, MemoryOfPods, Disks, NodeNetwork, Gpus]);
    assert_eq!(page.notes, [NO_NODES]);
    let page = node_plan(&["node_uname_info", STATES[0]]);
    assert_eq!(page.refused[&Disks], "node-exporter reports no filesystems here.");
    assert_eq!(page.refused[&NodeNetwork], "node-exporter reports no network here.");
}

#[test]
fn a_gpu_is_whose_dcgm_says_it_is() {
    let labels = crate::profile::GpuLabels {
        pod: "exported_pod",
        namespace: "exported_namespace",
        container: "exported_container",
        names_pods: true,
        node: Some("Hostname"),
        has_instances: false,
    };
    let mut known =
        profile(&["DCGM_FI_DEV_FB_USED", "DCGM_FI_DEV_FB_FREE", "DCGM_FI_DEV_GPU_UTIL"]);
    known.gpus = Some(labels.clone());
    let by = "gpu,GPU_I_PROFILE,GPU_I_ID,modelName,exported_container";
    let scope = r#"{exported_namespace="shop",exported_pod="api-1"}"#;
    let page = plan(&pod(), HOUR, &known);
    assert_eq!(
        text(&page, "gpus"),
        union(&[
            (format!("max by ({by})(DCGM_FI_DEV_GPU_UTIL{scope}) / 100"), "busy"),
            (format!("max by ({by})(DCGM_FI_DEV_FB_USED{scope}) * 1048576"), "used"),
            (
                format!(
                    "max by ({by})(DCGM_FI_DEV_FB_USED{scope} + DCGM_FI_DEV_FB_FREE{scope}) * 1048576"
                ),
                "total"
            ),
        ])
    );
    let of = plan(&workload("StatefulSet"), HOUR, &known);
    assert!(
        text(&of, "gpus").contains(r#"{exported_namespace="shop",exported_pod=~"api-[0-9]+"}"#)
    );
    let node = plan(&Subject::Node("node-1".into()), HOUR, &known);
    assert!(text(&node, "gpus").contains(r#"modelName,exported_namespace,exported_pod)"#));
    assert!(text(&node, "gpus").contains(r#"{Hostname="node-1"}"#));

    known.gpus = Some(crate::profile::GpuLabels { names_pods: false, node: None, ..labels });
    let why = |subject: &Subject| plan(subject, HOUR, &known).refused[&Topic::Gpus].clone();
    assert!(why(&pod()).starts_with("This DCGM exporter doesn't say which pod uses a GPU"));
    assert!(why(&Subject::Node("node-1".into())).contains("name no node"));
    known.gpus = None;
    let why = plan(&pod(), HOUR, &known).refused[&Topic::Gpus].clone();
    assert!(why.starts_with("DCGM exporter's labels couldn't be read"));
}

#[test]
fn a_namespace_is_read_by_its_size() {
    let subject = Subject::Namespace("shop".into());
    let mut raw = profile(&STATES);
    raw.namespaces = [("shop".into(), 5_000)].into();
    let page = plan(&subject, HOUR, &raw);
    for topic in [Topic::Cpu, Topic::Memory, Topic::Idle] {
        assert!(page.refused[&topic].contains("(5000 series)"), "{topic:?}");
    }
    assert!(text(&page, "phases").starts_with("sum by (phase)(max by (namespace,pod,phase)("));
    raw.namespaces = [("shop".into(), 50)].into();
    let page = plan(&subject, WEEK, &raw);
    assert!(text(&page, "cpu").starts_with("sum(sum by (namespace,pod,container)(rate("));
    assert!(page.refused[&Topic::Idle].contains("past 24h"));
    let page = plan(&subject, DAY, &raw);
    let idle = page.queries.iter().find(|query| query.topic == Topic::Idle).unwrap();
    assert!(idle.is_instant && idle.text.contains("[24h:5m])"), "{}", idle.text);
    assert!(!idle.text.contains("max_over_time"), "a mean of peaks is no mean: {}", idle.text);
    let ruled = profile(&[&STATES[..], &RULES].concat());
    let page = plan(&subject, WEEK, &ruled);
    assert!(text(&page, "idle").contains("[168h:30m])") && page.source == Some(Source::Rules));
}

fn answer(rows: &[(&[(&str, &str)], f64)]) -> Answer {
    let series = |(labels, value): &(&[(&str, &str)], f64)| Series {
        labels: labels.iter().map(|(name, it)| ((*name).into(), (*it).into())).collect(),
        points: vec![(0, *value)],
    };
    Answer { series: rows.iter().map(series).collect(), notes: Vec::new() }
}

#[test]
fn the_largest_are_asked_for_by_name() {
    let of_pods = answer(&[
        (&[("pod", "b")], 1.0),
        (&[("pod", "c")], 3.0),
        (&[("pod", "a")], 1.0),
        (&[], 9.0),
    ]);
    let names = read_ranking(&of_pods, &workload("Deployment"));
    assert_eq!(names, ["c", "a", "b"]);
    let ranking = Ranking { names: [(Topic::Cpu, names)].into() };
    let page = ranked(&workload("Deployment"), HOUR, &profile(&STATES), Some(&ranking));
    let largest = text(&page, "cpu-largest");
    assert!(largest.starts_with("sum by (pod)(sum by (namespace,pod,container)(rate("));
    assert!(
        largest.contains(
            r#"{container!="",image!="",container!="POD",namespace="shop",pod=~"c|a|b"}"#
        )
    );
    assert!(!page.queries.iter().any(|query| query.id == "memory-largest"));

    let subject = Subject::Namespace("shop".into());
    let row = [("workload_type", "deployment"), ("workload", "api")];
    let other = [("workload_type", "statefulset"), ("workload", "api")];
    let names = read_ranking(&answer(&[(&row, 1.0), (&other, 2.0)]), &subject);
    assert_eq!(names, ["StatefulSet/api", "Deployment/api"]);
    let ranking = Ranking { names: [(Topic::Memory, names)].into() };
    let page = ranked(&subject, HOUR, &profile(&STATES), Some(&ranking));
    let largest = text(&page, "memory-largest");
    assert!(
        largest.starts_with("sum by (workload_type,workload)((max by (namespace,pod,container)(")
    );
    assert!(largest.contains(r#"owner_kind=~"StatefulSet|DaemonSet|Job",owner_name=~"api"}"#));
    let many: Vec<_> = (0..20).map(|at| (at.to_string(), at as f64)).collect();
    let labels: Vec<_> = many.iter().map(|(name, _)| [("pod", &**name)]).collect();
    let rows: Vec<_> = labels.iter().zip(&many).map(|(label, (_, it))| (&label[..], *it)).collect();
    assert_eq!(read_ranking(&answer(&rows), &pod()).len(), 8);
}

fn page_of<'a>(subject: &'a Subject, topics: &'a BTreeSet<Topic>, span: Span) -> Page<'a> {
    Page { subject, topics, span, saved: &[] }
}

#[test]
fn finding_the_largest_costs_no_more_than_it_may() {
    let topics = all_topics();
    let subject = workload("Deployment");
    let profile = profile(&STATES);
    let page = page_of(&subject, &topics, WEEK);
    let count = page.count(&profile).unwrap();
    assert!(count.starts_with("count by (pod)(container_cpu_usage_seconds_total{"), "{count}");
    let few = answer(&[(&[("pod", "a")], 3.0), (&[("pod", "b")], 4.0)]);
    let few = Counted::read(&few);
    assert_eq!(few, Counted { pods: 2, series: 7 });
    let ranked = page.ranking(&profile, Some(few)).unwrap();
    let [cpu, memory] = &ranked.queries[..] else { panic!("{ranked:?}") };
    assert!(cpu.is_instant && cpu.text.starts_with("topk(5, sum by (pod)((sum by (namespace,"));
    assert!(cpu.text.contains("}[168h]))) * on(namespace,pod) group_left() "), "{}", cpu.text);
    assert!(memory.text.contains("})[24h:30m]"), "{}", memory.text);
    assert_eq!(ranked.notes, ["Memory ranked by the last 24h."]);

    let many = Counted { pods: 51, series: 100_000 };
    let ranked = page.ranking(&profile, Some(many)).unwrap();
    assert!(ranked.queries.len() == 1 && ranked.queries[0].text.contains("}[24h])))"));
    assert_eq!(
        ranked.notes,
        [
            "CPU ranked by the last 24h.",
            "Memory's largest need recording rules past 50 pods: the total alone.",
        ]
    );
    let ranked = page.ranking(&profile, None).unwrap();
    assert_eq!(ranked.notes, ["Memory's largest weren't ranked: the pods couldn't be counted."]);
    // In a minute there is no rate, so it is ranked by two.
    let minute = Span { start: 0, end: 60, step: 15 };
    let ranked = page_of(&subject, &topics, minute).ranking(&profile, Some(few)).unwrap();
    assert!(ranked.queries[0].text.contains("}[2m])))"), "{}", ranked.queries[0].text);
}

#[test]
fn rules_make_the_ranking_cheap() {
    let topics = all_topics();
    let ruled = profile(&[&STATES[..], &RULES].concat());
    let subject = workload("Deployment");
    let page = page_of(&subject, &topics, WEEK);
    assert_eq!(page.count(&ruled), None);
    let ranked = page.ranking(&ruled, None).unwrap();
    assert!(ranked.queries[1].text.contains("(avg_over_time(node_namespace_pod_container:"));
    assert!(ranked.queries.len() == 2 && ranked.notes.is_empty());

    let subject = Subject::Namespace("shop".into());
    let page = page_of(&subject, &topics, WEEK);
    assert_eq!(page.count_namespace(&ruled), None);
    let ranked = page.ranking(&ruled, None).unwrap();
    assert!(ranked.queries[0].text.starts_with("topk(8, sum by (workload_type,workload)(("));
    let mut raw = profile(&STATES);
    let (name, count) = page.count_namespace(&raw).unwrap();
    assert_eq!(
        (name, &*count),
        ("shop", "count(container_cpu_usage_seconds_total{namespace=\"shop\",container!=\"\"})")
    );
    // Until it is counted a week of it is too much.
    assert_eq!(page.ranking(&raw, None), None);
    raw.namespaces.insert("shop".into(), 50);
    assert!(page.ranking(&raw, None).is_some() && page.count_namespace(&raw).is_none());
    // Nobody is ranked where nothing is known of owners, or nothing was asked for.
    assert_eq!(page.ranking(&profile(&RULES), None), None);
    let topics = [Topic::Phases].into();
    assert_eq!(page_of(&subject, &topics, WEEK).ranking(&ruled, None), None);
    assert_eq!(page_of(&subject, &topics, WEEK).count_namespace(&profile(&STATES)), None);
}

#[test]
fn a_persons_own_queries_are_asked_beside() {
    let subject = workload("Deployment");
    let mine = "sum(queue{namespace=\"$ns\",app=\"$name\"})".to_owned();
    let mut saved = vec![mine.clone(), "sum(up)".into()];
    saved.extend(std::iter::repeat_n(mine, 8));
    let topics = [Topic::Saved].into();
    let page = Page { subject: &subject, topics: &topics, span: HOUR, saved: &saved };
    let plan = page.plan(&Profile::default(), None);
    assert_eq!((plan.queries.len(), plan.refused_saved.len()), (5, 1));
    assert_eq!(text(&plan, "saved-0"), "sum(queue{namespace=\"shop\",app=\"api\"})");
    assert!(plan.refused_saved[&1].starts_with("up has no label matchers"));
}

#[test]
fn an_object_has_one_name() {
    assert_eq!(pod().to_string(), "Pod/shop/api-1");
    assert_eq!(workload("Deployment").to_string(), "Deployment/shop/api");
    assert_eq!([By::Rule, By::Owner, By::Name].map(|by| by.to_string())[2], "pods matched by name");
    assert_eq!((kind("cronjob"), kind("Odd")), ("CronJob", "Odd"));
}

/// Whatever a server holds and whoever's page it is: every query is one, with each bracket
/// closed and nothing empty between two commas.
#[test]
fn every_query_can_be_read() {
    let gpus = crate::profile::GpuLabels {
        pod: "pod",
        namespace: "namespace",
        container: "container",
        names_pods: true,
        node: Some("node"),
        has_instances: true,
    };
    let everything = [
        &STATES[..],
        &RULES,
        &["node_uname_info", "node_filesystem_avail_bytes", "node_network_receive_bytes_total"],
        &["DCGM_FI_DEV_FB_USED", "kube_resourcequota", "container_fs_usage_bytes"],
        &["cluster:namespace:pod_cpu:active:kube_pod_container_resource_requests"],
    ]
    .concat();
    let mut pinned = Profile { gpus: Some(gpus), ..profile(&everything) };
    pinned.cadvisor_path = Some("/metrics/cadvisor".into());
    pinned.cadvisor_job = Some("a".into());
    pinned.is_cadvisor_twice = true;
    pinned.states_job = Some("b".into());
    let old = profile(&["kube_pod_container_resource_requests_cpu_cores"]);
    let profiles = [Profile::default(), profile(&[]), profile(&STATES), pinned, old];
    let subjects = [
        pod(),
        workload("Deployment"),
        workload("StatefulSet"),
        workload("Job"),
        Subject::Scaler { namespace: "shop".into(), name: "api".into() },
        Subject::Node("node-1".into()),
        Subject::Namespace("shop".into()),
    ];
    let largest = [Topic::Cpu, Topic::Memory].map(|topic| (topic, vec!["Deployment/a".into()]));
    let ranking = Ranking { names: largest.into() };
    let topics = all_topics();
    let mut count = 0;
    let mut read = |query: &str| {
        count += 1;
        let mut open = Vec::new();
        for token in crate::saved::marks(query) {
            match &*token {
                "(" | "[" | "{" => open.push(token),
                ")" => assert_eq!(open.pop().as_deref(), Some("("), "{query}"),
                "]" => assert_eq!(open.pop().as_deref(), Some("["), "{query}"),
                "}" => assert_eq!(open.pop().as_deref(), Some("{"), "{query}"),
                _ => {}
            }
        }
        assert!(open.is_empty(), "{query}");
        for odd in ["{,", ",}", ",,", "  "] {
            assert!(!query.contains(odd), "{odd} in {query}");
        }
    };
    for profile in &profiles {
        for (subject, span) in
            subjects.iter().flat_map(|it| [HOUR, DAY, WEEK].map(|span| (it, span)))
        {
            let page = page_of(subject, &topics, span);
            page.plan(profile, Some(&ranking)).queries.iter().for_each(|query| read(&query.text));
            page.count(profile).iter().for_each(|query| read(query));
            let counted = Counted { pods: 2, series: 10 };
            let ranked = page.ranking(profile, Some(counted)).unwrap_or_default();
            ranked.queries.iter().for_each(|query| read(&query.text));
        }
        for span in [HOUR, DAY, WEEK] {
            let names = ["shop".to_owned(), "web".to_owned()];
            let all = [profile.cluster(&span), profile.nodes(&span)];
            let of_names =
                [profile.namespaces(&span, &[], &names), profile.namespaces(&span, &names, &[])];
            let queries = all.iter().chain(&of_names).flat_map(|it| &it.queries);
            queries.for_each(|(_, query)| read(query));
            profile.largest_namespaces(&span, &names).iter().for_each(|(query, _)| read(query));
        }
    }
    assert!(count > 500, "{count}");
}
