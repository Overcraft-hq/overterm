use super::*;
use crate::answer::Series;

fn series(labels: &[(&str, &str)], value: f64) -> Series {
    let labels = labels.iter().map(|(name, it)| ((*name).to_owned(), (*it).to_owned())).collect();
    Series { labels, points: vec![(0, value)] }
}

fn answer(series: Vec<Series>) -> Answer {
    Answer { series, notes: Vec::new() }
}

fn metrics(of: &[&str]) -> Answer {
    answer(of.iter().map(|name| series(&[("__name__", name)], 5.0)).collect())
}

/// Every question that is asked, and what comes of the answers.
fn probe(answer: impl Fn(&str) -> Result<Answer, Failure>) -> (Vec<String>, Outcome) {
    let mut probe = Probe::new();
    let mut asked = Vec::new();
    loop {
        let query = probe.query().unwrap();
        let answer = answer(&query);
        asked.push(query);
        if let Some(outcome) = probe.heard(answer.as_ref()) {
            assert_eq!(probe.query(), None);
            return (asked, outcome);
        }
    }
}

fn profile(answer: impl Fn(&str) -> Result<Answer, Failure>) -> Profile {
    match probe(answer).1 {
        Outcome::Profile { profile, problem: None } => *profile,
        outcome => panic!("{outcome:?}"),
    }
}

const ALL: [&str; 5] = [CPU, REQUESTS, GPU_MEMORY, OLDEST, "node_uname_info"];

fn twice_of(cadvisor: &[(&str, Option<&str>)], states: &[&str], names_node: bool) -> Answer {
    let mut all: Vec<_> = cadvisor
        .iter()
        .map(|(job, path)| {
            let mut labels = vec![("overterm_s", "cadvisor"), ("job", *job)];
            labels.extend(path.map(|path| ("metrics_path", path)));
            series(&labels, 9.0)
        })
        .collect();
    all.extend(states.iter().map(|job| series(&[("overterm_s", "ksm"), ("job", job)], 1.0)));
    if names_node {
        all.push(series(&[("overterm_s", "node")], 9.0));
    }
    answer(all)
}

const CADVISOR: &str = "/metrics/cadvisor";

fn usual(query: &str) -> Result<Answer, Failure> {
    Ok(match query {
        _ if query.starts_with("count by (__name__)") => metrics(&ALL),
        _ if query.contains("kube_node_info") => {
            twice_of(&[("kubelet", Some(CADVISOR))], &["kube-state-metrics"], true)
        }
        _ if query.starts_with("600") => answer(vec![series(&[], 30.2)]),
        _ if query.starts_with("min(") => answer(vec![series(&[], 1_790_000_000.0)]),
        _ => answer(vec![
            series(&[("overterm_s", "pod")], 8.0),
            series(&[("overterm_s", "exported_pod")], 2.0),
            series(&[("overterm_s", "Hostname")], 8.0),
        ]),
    })
}

#[test]
fn five_questions_say_what_a_server_holds() {
    let (asked, outcome) = probe(usual);
    assert_eq!(asked.len(), 5);
    assert_eq!(asked[2], "600 / max(count_over_time(up{job=\"kubelet\"}[10m]))");
    assert_eq!(asked[3], "min(prometheus_tsdb_lowest_timestamp_seconds)");
    let Outcome::Profile { profile, problem: None } = outcome else { panic!("{outcome:?}") };
    assert_eq!((profile.count(CPU), profile.states_version()), (Some(5), Some(2)));
    assert_eq!((profile.scrape(), profile.kept_from), (30, Some(1_790_000_000)));
    assert_eq!((profile.label_of_node(), profile.is_cadvisor_twice), (Some("node"), false));
    assert_eq!((profile.cadvisor_pins(), profile.states("")), (String::new(), String::new()));
    assert!(profile.knows_nodes() && !profile.has_node_exporter() && !profile.has_throttling());
    let gpus = profile.gpus.clone().unwrap();
    assert_eq!((gpus.pod, gpus.node, gpus.names_pods), ("exported_pod", Some("Hostname"), true));
    // It has no GPUs, and doesn't say how old its oldest is.
    let few = |query: &str| match query.starts_with("count by (__name__)") {
        true => Ok(metrics(&[CPU])),
        false => usual(query),
    };
    assert_eq!(probe(few).0.len(), 3);
}

#[test]
fn what_is_said_twice_is_read_once() {
    let of = |twice: Answer| {
        profile(move |query| match query.contains("kube_node_info") {
            true => Ok(twice.clone()),
            false => usual(query),
        })
    };
    let resource = Some("/metrics/resource");
    let two = [("kubelet", Some(CADVISOR)), ("kubelet", resource)];
    let paths = of(twice_of(&two, &["a"], false));
    assert_eq!(paths.cadvisor_pins(), "metrics_path=\"/metrics/cadvisor\"");
    assert_eq!((paths.label_of_node(), paths.states("")), (Some("instance"), String::new()));
    let jobs = of(twice_of(&[("a", None), ("b", None)], &["y", "x"], false));
    assert_eq!((jobs.cadvisor_pins(), jobs.states("")), ("job=\"a\"".into(), "job=\"x\"".into()));
    let both = of(twice_of(&[("a", resource), ("z", Some(CADVISOR))], &[], false));
    assert_eq!(both.cadvisor_pins(), "metrics_path=\"/metrics/cadvisor\",job=\"z\"");
    let none = of(answer(vec![]));
    assert_eq!((none.cadvisor_pins(), none.label_of_node()), (String::new(), None));
}

#[test]
fn whose_gpu_it_is_is_said_in_two_ways() {
    let of = |has: &[&str]| {
        let parts = has.iter().map(|part| series(&[("overterm_s", part)], 1.0)).collect();
        GpuLabels::of(&answer(parts))
    };
    assert_eq!(
        (of(&["pod", "pod_other"]).pod, of(&["pod", "pod_other"]).names_pods),
        ("pod", true)
    );
    let nobody = of(&["pod", "exporter", "node", "mig"]);
    assert_eq!((nobody.pod, nobody.names_pods), ("exported_pod", true), "it is the exporter's own");
    assert_eq!((nobody.node, nobody.has_instances), (Some("node"), true));
    assert_eq!((of(&[]).names_pods, of(&[]).node), (false, None));
}

fn failure(kind: Failed) -> Failure {
    Failure::new(kind, "why")
}

#[test]
fn a_server_that_answers_nothing_is_said_to_be_so() {
    for kind in [Failed::Agent, Failed::NotThere] {
        assert_eq!(probe(|_| Err(failure(kind))).1, Outcome::Agent);
    }
    for kind in [Failed::Forbidden, Failed::Busy(None)] {
        let (asked, outcome) = probe(|_| Err(failure(kind)));
        assert_eq!((asked.len(), outcome), (1, Outcome::Not(failure(kind))));
        let later = |query: &str| match query.contains("kube_node_info") {
            true => Err(failure(kind)),
            false => usual(query),
        };
        assert_eq!(probe(later).1, Outcome::Not(failure(kind)));
    }
    let Outcome::Profile { profile, problem } = probe(|_| Err(failure(Failed::Slow))).1 else {
        panic!()
    };
    assert_eq!((*profile, problem.as_deref()), (Profile::default(), Some("why")));
    // The usual is taken for granted, and no rule.
    let unknown = Profile::default();
    assert!(unknown.may_have(CPU) && !unknown.has(CPU) && !unknown.has_no_states());
    assert_eq!((unknown.scrape(), unknown.label_of_node()), (60, Some("node")));
    // One question that fails leaves the others.
    let part = |query: &str| match query.contains("kube_node_info") {
        true => Err(failure(Failed::Slow)),
        false => usual(query),
    };
    let Outcome::Profile { profile, problem: None } = probe(part).1 else { panic!() };
    assert_eq!((profile.scrape, profile.kept_from), (None, Some(1_790_000_000)));
}

#[test]
fn how_often_it_scrapes_is_rounded_to_what_people_set() {
    let of = |seconds: f64| {
        let mut profile = Profile::default();
        profile.learn(Question::Scrape, &answer(vec![series(&[], seconds)]));
        profile.scrape
    };
    assert_eq!([14.6, 22.5, 30.0, 46.0, 600.0].map(of), [15, 15, 30, 60, 60].map(Some));
    assert_eq!([0.0, -1.0].map(of), [None; 2]);
}
