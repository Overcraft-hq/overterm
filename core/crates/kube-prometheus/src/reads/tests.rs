use proptest::prelude::*;
use serde_json::{Value, json};

use super::*;

/// 2027-01-15T08:00:00Z.
const START: i64 = 1_800_000_000;

const fn seconds(count: u64) -> Duration {
    Duration::from_secs(count)
}

/// A Prometheus that isn't one, and who looks at it.
struct World {
    reads: Reads,
    at: u64,
    metrics: Vec<&'static str>,
    /// Queries that begin so are answered with this.
    says: Vec<(&'static str, u16, &'static str)>,
    open: Vec<(Request, String)>,
    /// The queries, as they were asked, and over what.
    asked: Vec<(String, Option<Span>)>,
    /// The moments that were asked for.
    moments: Vec<Option<i64>>,
}

const RAW: [&str; 3] = [
    "container_cpu_usage_seconds_total",
    "container_memory_working_set_bytes",
    "kube_pod_status_phase",
];
const STATES: [&str; 3] =
    ["kube_pod_container_resource_requests", "kube_pod_owner", "kube_replicaset_owner"];

const REFUSED: (u16, &str) = (400, r#"{"status":"error","errorType":"bad_data","error":"no"}"#);
const DOWN: (u16, &str) = (500, "down");
const FORBIDDEN: (u16, &str) = (403, r#"{"kind":"Status","message":"no services/proxy"}"#);

fn unescaped(text: &str) -> String {
    let mut out = Vec::new();
    let mut bytes = text.bytes();
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let digits = [bytes.next().unwrap(), bytes.next().unwrap()];
            out.push(u8::from_str_radix(str::from_utf8(&digits).unwrap(), 16).unwrap());
        } else {
            out.push(byte);
        }
    }
    String::from_utf8(out).unwrap()
}

impl World {
    fn new() -> Self {
        Self {
            reads: Reads::new(Service::of_setting("monitoring/prometheus:9090").unwrap()),
            at: 10_000,
            metrics: [&RAW[..], &STATES].concat(),
            says: Vec::new(),
            open: Vec::new(),
            asked: Vec::new(),
            moments: Vec::new(),
        }
    }

    fn now(&self) -> Now {
        let clock = (START + self.at as i64 - 10_000) * 1_000;
        Now { since: seconds(self.at), clock }
    }

    fn show(&mut self, who: Who, shown: Vec<Shown>) {
        let now = self.now();
        self.reads.show(who, Asker::Page, shown, now);
    }

    fn says(&mut self, begins: &'static str, (code, body): (u16, &'static str)) {
        self.says.push((begins, code, body));
    }

    fn parts(path: &str) -> (String, Option<Span>, Option<i64>) {
        let (path, query) = path.split_once('?').unwrap();
        let of = |name: &str| {
            let parts = query.split('&').filter_map(|part| part.split_once('='));
            parts.into_iter().find(|(its, _)| *its == name).map(|(_, value)| unescaped(value))
        };
        // A moment, or a duration: `30s`, `5m`, `1h`.
        let number = |name| {
            let text = of(name)?;
            let (text, unit) = match text.strip_suffix(['s', 'm', 'h']) {
                Some(rest) if text.ends_with('m') => (rest, 60),
                Some(rest) if text.ends_with('h') => (rest, 3_600),
                Some(rest) => (rest, 1),
                None => (&*text, 1),
            };
            Some(text.parse::<i64>().unwrap() * unit)
        };
        let span = path.ends_with("_range").then(|| Span {
            start: number("start").unwrap(),
            end: number("end").unwrap(),
            step: number("step").unwrap(),
        });
        (of("query").unwrap(), span, number("time"))
    }

    fn answer(&self, path: &str) -> (u16, String) {
        let (query, span, _) = Self::parts(path);
        if let Some((_, code, body)) =
            self.says.iter().find(|(begins, ..)| query.starts_with(*begins))
        {
            return (*code, (*body).into());
        }
        let instant = |rows: Vec<(Value, String)>| {
            let result: Vec<_> = rows
                .into_iter()
                .map(|(metric, value)| json!({ "metric": metric, "value": [1, value] }))
                .collect();
            let data = json!({ "resultType": "vector", "result": result });
            (200, json!({ "status": "success", "data": data }).to_string())
        };
        if let Some(span) = span {
            let line: Vec<_> =
                (0..span.points()).map(|at| json!([span.start + at * span.step, "1"])).collect();
            let result = json!([{ "metric": { "pod": "a" }, "values": line }]);
            let data = json!({ "resultType": "matrix", "result": result });
            return (200, json!({ "status": "success", "data": data }).to_string());
        }
        if query.starts_with("count by (__name__)") {
            let row = |name: &&str| (json!({ "__name__": name }), "100".to_owned());
            return instant(self.metrics.iter().map(row).collect());
        }
        if query.contains("kube_node_info") {
            let labels = json!({ "overterm_s": "cadvisor", "job": "kubelet" });
            return instant(vec![(labels, "9".into())]);
        }
        if query.starts_with("600 /") {
            return instant(vec![(json!({}), "30".into())]);
        }
        if query.starts_with("topk") {
            let labels = |name| json!({ "pod": name, "workload": name, "workload_type": "deployment", "namespace": name });
            return instant(vec![(labels("a"), "2".into()), (labels("b"), "3".into())]);
        }
        instant(vec![(json!({ "pod": "a" }), "7".into())])
    }

    fn ask(&mut self) {
        while let Some(step) = self.reads.next(self.now()) {
            match step {
                Step::Ask { request, ask, streams: false } => {
                    // Through the API server, by the two ways that a proxy lets through.
                    let paths = Service::of_setting("monitoring/prometheus:9090").unwrap().paths();
                    let (path, _) = ask.path.split_once('?').unwrap();
                    assert!(paths.iter().any(|its| its == path), "{path}");
                    let (query, span, moment) = Self::parts(&ask.path);
                    self.asked.push((query, span));
                    self.moments.push(moment);
                    self.open.push((request, ask.path));
                }
                Step::Ask { .. } => panic!("a stream"),
                Step::Close(request) => self.open.retain(|(open, _)| *open != request),
            }
        }
        assert!(self.open.len() <= 4, "{} at once", self.open.len());
        let wakes = self.reads.wakes();
        assert!(wakes.is_none_or(|at| at > self.now().since), "round and round: {wakes:?}");
    }

    fn hear(&mut self, at: usize) {
        let (request, path) = self.open.remove(at);
        let (code, body) = self.answer(&path);
        let heard = Heard::Answer { code, retry_after: None, body: body.as_bytes() };
        self.reads.heard(request, heard, self.now());
    }

    /// Everything is asked for and answered. How the queries begin that were asked.
    fn settle(&mut self) -> Vec<String> {
        let before = self.asked.len();
        self.ask();
        while !self.open.is_empty() {
            self.hear(0);
            self.ask();
        }
        self.asked[before..].iter().map(|(query, _)| query.clone()).collect()
    }

    /// The same for so long. How many queries that was.
    fn go(&mut self, count: u64) -> usize {
        let (before, end) = (self.asked.len(), self.at + count);
        loop {
            self.settle();
            match self.reads.wakes().map(|at| at.as_secs()).filter(|at| *at <= end) {
                Some(at) => self.at = at,
                None => break,
            }
        }
        self.at = end;
        self.asked.len() - before
    }

    fn reading(&self, shown: &Shown) -> &Reading {
        self.reads.reading(shown).unwrap()
    }
}

fn page(subject: Subject, topics: &[Topic]) -> Shown {
    let topics = topics.iter().copied().collect();
    let what = What::Page { subject, topics, saved: Vec::new() };
    Shown { what, when: When::Last(Range::Hour) }
}

fn pod() -> Shown {
    let (namespace, name) = ("shop".into(), "api-1".into());
    let subject =
        Subject::Pod { namespace, name, has_cpu_limit: false, is_on_nodes_network: false };
    page(subject, &[Topic::Cpu, Topic::Memory])
}

fn workload(scaler: Option<&str>) -> Shown {
    let (namespace, name) = ("shop".into(), "api".into());
    let scaler = scaler.map(Into::into);
    let kind = "Deployment".into();
    page(Subject::Workload { namespace, kind, name, scaler }, &[Topic::Cpu, Topic::Memory])
}

#[test]
fn it_is_asked_first_what_it_holds() {
    let mut world = World::new();
    world.ask();
    assert_eq!((world.asked.len(), world.reads.wakes()), (0, None), "nobody shows anything");
    world.show(1, vec![pod()]);
    assert!(world.reads.is_reading(&pod()));
    let asked = world.settle();
    assert_eq!(asked.len(), 5);
    assert!(asked[0].starts_with("count by (__name__)") && asked[2].starts_with("600 / max("));
    assert!(asked[3].starts_with("sum by (container)(rate("));
    assert!(!world.reads.is_reading(&pod()));
    let reading = world.reading(&pod());
    let points = &reading.series("cpu")[0].points;
    assert_eq!((points.len(), points[120].0), (121, START * 1_000));
    assert_eq!((reading.at, &reading.problem), (Some(seconds(10_000)), &None));
    assert!(reading.series("none").is_empty());
    assert_eq!(world.reads.profile().unwrap().scrape(), 30);
}

#[test]
fn only_the_newest_is_asked_for_again() {
    let mut world = World::new();
    world.show(1, vec![pod()]);
    world.settle();
    assert_eq!(world.go(59), 0);
    assert_eq!(world.go(1), 2);
    let (_, span) = &world.asked[5];
    assert_eq!(*span, Some(Span { start: START - 60, end: START + 60, step: 30 }));
    let points = &world.reading(&pod()).series("cpu")[0].points;
    assert_eq!((points.len(), points[0].0), (121, (START - 3_540) * 1_000));
    // Two windows cost what one costs, and nobody costs nothing.
    world.show(2, vec![pod()]);
    assert_eq!(world.go(60), 2);
    world.show(1, vec![]);
    assert_eq!(world.go(60), 2);
    world.at += 60;
    world.ask();
    assert_eq!(world.open.len(), 2);
    world.show(2, vec![]);
    world.ask();
    assert_eq!(world.open, []);
    // Who comes back sees what was there, before anything is answered.
    world.at += 200;
    world.show(1, vec![pod()]);
    world.ask();
    assert_eq!(world.reading(&pod()).series("cpu")[0].points.len(), 121);
    let (_, span) = world.asked.last().unwrap();
    assert!(span.unwrap().length() < 600, "{span:?}");
    // It is somebody's again, and stays.
    world.asked.clear();
    world.go(600);
    assert!(world.asked.iter().all(|(_, span)| span.unwrap().length() < 600), "{:?}", world.asked);
    // After five minutes nothing is left.
    world.show(1, vec![]);
    assert_eq!(world.go(1_000), 0);
    world.show(1, vec![pod()]);
    world.ask();
    assert_eq!(world.reading(&pod()).series("cpu"), []);
}

#[test]
fn the_largest_are_found_and_then_asked_for() {
    let mut world = World::new();
    world.show(1, vec![workload(None)]);
    let asked = world.settle();
    let of = |begins: &str| asked.iter().filter(|query| query.starts_with(begins)).count();
    assert_eq!((of("count by (pod)"), of("topk(5, "), of("sum by (pod)(")), (1, 2, 2));
    assert!(asked.last().unwrap().contains("pod=~\"b|a\""), "{asked:?}");
    let reading = world.reading(&workload(None));
    assert_eq!(reading.ranking.names(Topic::Cpu).unwrap(), ["b", "a"]);
    let ids: Vec<_> = reading.answers.keys().map(|id| &**id).collect();
    assert_eq!(ids, ["cpu", "cpu-largest", "memory", "memory-largest"]);
    // That stands for ten rounds.
    let ranked =
        |world: &World| world.asked.iter().filter(|(it, _)| it.starts_with("topk")).count();
    world.go(600);
    assert_eq!(ranked(&world), 2);
    world.go(60);
    assert_eq!(ranked(&world), 4);
    // Its scaler was found meanwhile: until that is read what was there stands.
    world.show(1, vec![workload(Some("api"))]);
    assert_eq!(world.reading(&workload(Some("api"))).answers.len(), 4);
    world.go(60);
    assert_eq!(ranked(&world), 4);
    // What was read of another time doesn't.
    let day = Shown { when: When::Last(Range::Day), ..workload(None) };
    world.show(1, vec![day.clone()]);
    assert_eq!(world.reading(&day).answers.len(), 0);
}

#[test]
fn a_ranking_that_fails_leaves_the_one_before() {
    let mut world = World::new();
    world.show(1, vec![workload(None)]);
    world.go(601);
    world.says("topk(5, sum by (pod)((sum by", DOWN);
    world.go(60);
    let reading = world.reading(&workload(None));
    assert!(reading.problem.as_deref().unwrap().contains("500"), "{:?}", reading.problem);
    assert_eq!(reading.ranking.names(Topic::Cpu).unwrap(), ["b", "a"]);
    assert!(reading.answers.contains_key("cpu-largest"));
    world.says("topk", DOWN);
    world.go(60);
    assert_eq!(world.reading(&workload(None)).answers.len(), 4);
    // It is asked for again at once in the next round, and both are there.
    world.says.clear();
    world.asked.clear();
    world.go(60);
    assert!(world.asked.iter().any(|(query, _)| query.starts_with("topk")));
    assert_eq!(world.reading(&workload(None)).problem, None);
    // Of the first one there is nothing, and what is asked for together is all the same.
    let mut world = World::new();
    world.says("topk", DOWN);
    world.says("count by (pod)", DOWN);
    world.show(1, vec![workload(None)]);
    world.settle();
    let reading = world.reading(&workload(None));
    assert_eq!(reading.answers.len(), 2);
    assert_eq!(reading.notes, ["Memory's largest weren't ranked: the pods couldn't be counted."]);
}

#[test]
fn a_namespace_is_counted_before_it_is_read() {
    let shown = page(Subject::Namespace("shop".into()), &[Topic::Cpu, Topic::Phases]);
    let mut world = World::new();
    world.says("count(container_cpu", DOWN);
    world.show(1, vec![shown.clone()]);
    world.settle();
    let reading = world.reading(&shown);
    assert!(reading.plan.refused[&Topic::Cpu].contains("couldn't be counted"));
    assert!(reading.answers.contains_key("phases") && reading.problem.is_some());
    world.says.clear();
    world.go(60);
    assert_eq!(world.reads.profile().unwrap().namespaces["shop"], 7);
    let reading = world.reading(&shown);
    assert!(reading.plan.refused.is_empty() && reading.answers.contains_key("cpu-largest"));
    world.asked.clear();
    world.go(120);
    assert!(!world.asked.iter().any(|(query, _)| query.starts_with("count(container")));
}

#[test]
fn an_overview_waits_for_who_is_the_largest() {
    let of = |what| Shown { what, when: When::Last(Range::Hour) };
    let namespaces = of(What::Namespaces(Vec::new()));
    let mut world = World::new();
    world.show(1, vec![of(What::Cluster), namespaces.clone(), of(What::Nodes)]);
    let asked = world.settle();
    let lines = asked.iter().filter(|query| query.contains("\"each\"")).count();
    let asked_of = asked.iter().filter(|query| query.contains("sum by (namespace)")).count();
    assert_eq!((lines, asked_of), (1, 2), "{asked:?}");
    assert_eq!(world.reading(&namespaces).ranking.names(Topic::Cpu).unwrap(), ["a", "b"]);
    // A node's cells are asked for all anew: they stand on other points each time.
    world.asked.clear();
    world.go(60);
    let nodes: Vec<_> =
        world.asked.iter().filter(|(query, _)| query.contains("sum by (instance)")).collect();
    let step = |(_, span): &&(String, Option<Span>)| span.map(|it| (it.length(), it.step));
    assert_eq!(nodes.iter().map(step).collect::<Vec<_>>(), [Some((3_600, 60)); 2]);
    assert_eq!(world.asked.len(), 5, "the largest aren't looked for again: {:?}", world.asked);
}

#[test]
fn what_was_picked_is_read_once() {
    let when = When::Between { start: START - 7_200, end: START - 3_600 };
    let shown = Shown { when, ..pod() };
    let mut world = World::new();
    world.says("sum by", DOWN);
    world.show(1, vec![shown.clone()]);
    world.settle();
    assert!(world.reading(&shown).problem.is_some());
    world.says.clear();
    assert_eq!(world.go(60), 1, "only what failed");
    let reading = world.reading(&shown);
    assert_eq!((reading.answers.len(), reading.span.unwrap().end), (2, START - 3_600));
    assert_eq!(world.go(3_000), 0);
    assert_eq!(world.reads.wakes(), Some(seconds(13_600)), "nothing else is to be done");
    // In an hour it is asked again what it holds; that is all.
    assert_eq!(world.go(700), 3);
}

#[test]
fn what_there_is_only_of_now_is_read_again() {
    let when = When::Last(Range::Week);
    let volumes = Shown { what: What::Volumes(vec!["shop".into()]), when };
    let shares = Shown { what: What::Shares("shop".into()), when };
    let mut world = World::new();
    world.show(1, vec![volumes.clone(), shares.clone()]);
    world.settle();
    assert_eq!(world.go(299), 4);
    assert_eq!(world.go(1), 2);
    assert_eq!(world.reading(&volumes).series("volumes").len(), 1);
    assert!(world.asked.iter().all(|(_, span)| span.is_none()));
    assert!(world.moments.iter().all(Option::is_none), "of now, and of no moment before");
    assert_eq!(world.reading(&shares).series("shares")[0].last(), Some(7.0));
    let volume = What::Volume { namespace: "shop".into(), claim: "data".into() };
    let volume = Shown { what: volume, when };
    let inodes = What::Inodes { namespace: "shop".into(), claim: "data".into() };
    let inodes = Shown { what: inodes, when };
    world.show(1, vec![volume.clone(), inodes.clone()]);
    world.settle();
    let ids: Vec<_> = world.reading(&volume).answers.keys().map(|id| &**id).collect();
    assert_eq!((ids, world.reading(&inodes).series("inodes").len()), (vec!["filled", "fills"], 1));
    // Too many names aren't asked for, and it is said.
    let names = (0..51).map(|at| format!("shop-{at}")).collect();
    let many = Shown { what: What::Volumes(names), when };
    world.show(1, vec![many.clone()]);
    assert_eq!(world.settle(), Vec::<String>::new());
    let why = &world.reading(&many).plan.refused[&Topic::Storage];
    assert!(why.starts_with("51 namespaces are too many"), "{why}");
}

#[test]
fn a_persons_query_that_is_wrong_is_asked_once() {
    let saved = vec!["odd{namespace=\"$ns\",app=\"$name\"}".to_owned(), "up".into()];
    let Shown { what: What::Page { subject, .. }, when } = workload(None) else { panic!() };
    let topics = [Topic::Saved, Topic::Restarts].into();
    let shown = Shown { what: What::Page { subject, topics, saved }, when };
    let mut world = World::new();
    world.says("odd", REFUSED);
    world.show(1, vec![shown.clone()]);
    world.settle();
    world.go(180);
    let odd = |world: &World| world.asked.iter().filter(|(it, _)| it.starts_with("odd")).count();
    assert_eq!(odd(&world), 1);
    let reading = world.reading(&shown);
    assert_eq!((&reading.problem, reading.answers.len()), (&None, 1));
    assert_eq!(reading.plan.refused_saved[&0], "Prometheus refused the query: no.");
    assert!(reading.plan.refused_saved[&1].starts_with("up has no label matchers"));
    assert_eq!(reading.refused.len(), 1);
    world.reads.retry(Occasion::Press, world.now());
    world.settle();
    assert_eq!(odd(&world), 2);
    // One of ours is said as a problem, and its text is there to be told of.
    let mut world = World::new();
    world.says("sum by (container)(rate", REFUSED);
    world.show(1, vec![pod()]);
    world.settle();
    let reading = world.reading(&pod());
    assert_eq!(reading.problem.as_deref(), Some("Prometheus refused the query: no."));
    // Nothing was read at all, then only one of two.
    world.says("max by (container)", DOWN);
    world.go(60);
    let before = world.reading(&pod()).at;
    world.go(60);
    assert_eq!(world.reading(&pod()).at, before);
    let reading = world.reading(&pod());
    assert!(reading.refused.iter().all(|query| query.starts_with("sum by (container)(rate")));
    assert_eq!((reading.refused.len(), reading.answers.len()), (1, 1));
}

#[test]
fn who_may_not_ask_is_told_and_may_try_again() {
    let mut world = World::new();
    world.says("count by (__name__)", FORBIDDEN);
    world.show(1, vec![pod()]);
    world.settle();
    assert!(world.reads.why_not().unwrap().contains("no services/proxy"));
    assert_eq!((world.go(9_000), world.reads.is_reading(&pod())), (0, false));
    world.says.clear();
    world.reads.retry(Occasion::Network, world.now());
    assert_eq!(world.go(60), 0);
    world.reads.retry(Occasion::Press, world.now());
    assert_eq!(world.settle().len(), 5);
    assert_eq!(world.reads.why_not(), None);
    // The same later on: what was read stays to be seen.
    world.says("sum by", FORBIDDEN);
    world.go(120);
    assert!(world.reads.why_not().is_some() && !world.reading(&pod()).answers.is_empty());
    assert_eq!(world.reads.wakes(), None);
    world.says.clear();
    world.reads.retry(Occasion::Press, world.now());
    world.settle();
    assert_eq!((world.reads.why_not(), &world.reading(&pod()).problem), (None, &None));
}

#[test]
fn one_that_only_passes_on_is_said_to_be_so() {
    let mut world = World::new();
    world.says("count by (__name__)", (404, "<html>"));
    world.show(1, vec![pod()]);
    assert_eq!(world.go(3_599), 1);
    assert!(world.reads.why_not().unwrap().contains("(it answers at monitoring/prometheus:9090"));
    world.says.clear();
    assert_eq!(world.go(1), 5);
    assert_eq!(world.reads.why_not(), None);
}

#[test]
fn one_that_doesnt_say_what_it_holds_is_asked_as_usual() {
    let mut world = World::new();
    world.says("count by (__name__)", DOWN);
    world.show(1, vec![pod()]);
    assert_eq!(world.settle().len(), 3);
    assert!(!world.reads.profile().unwrap().is_known());
    assert_eq!(world.reading(&pod()).answers.len(), 2);
    world.says.clear();
    world.go(60);
    assert!(world.reads.profile().unwrap().is_known());
    // It is another one now, and that is found out within a minute.
    world.asked.clear();
    world.says("sum by", (404, "<html>"));
    world.go(200);
    let probes = world.asked.iter().filter(|(query, _)| query.starts_with("count by (__")).count();
    assert!((1..=3).contains(&probes), "{probes}");
}

#[test]
fn a_busy_server_is_asked_later() {
    let mut world = World::new();
    world.show(1, vec![pod()]);
    world.ask();
    let (request, _) = world.open.remove(0);
    let heard = Heard::Answer { code: 429, retry_after: Some("90"), body: b"" };
    world.reads.heard(request, heard, world.now());
    assert!(world.reads.why_not().unwrap().contains("busy"));
    assert_eq!(world.go(89), 0);
    assert_eq!(world.go(1), 5);
    assert_eq!(world.reads.why_not(), None);
    // One that says for how long only a little: another network is a reason to try.
    let mut world = World::new();
    world.show(1, vec![pod()]);
    world.ask();
    let (request, _) = world.open.remove(0);
    let heard = Heard::Answer { code: 429, retry_after: Some("5"), body: b"" };
    world.reads.heard(request, heard, world.now());
    assert_eq!(world.go(10), 0);
    world.reads.retry(Occasion::Network, world.now());
    assert_eq!(world.settle().len(), 5);
    world.says("sum by", DOWN);
    world.go(60);
    assert!(world.reading(&pod()).problem.is_some());
    world.says.clear();
    world.reads.retry(Occasion::Front, world.now());
    assert_eq!(world.settle().len(), 1, "only what failed");
}

#[test]
fn what_nobody_waits_for_is_given_up_even_the_first_question() {
    let mut world = World::new();
    world.show(1, vec![pod()]);
    world.ask();
    assert_eq!(world.open.len(), 1);
    world.show(1, vec![]);
    world.ask();
    assert_eq!(world.open, []);
    world.show(1, vec![pod()]);
    assert_eq!(world.settle().len(), 5);
    // Nor is anything asked in the hours in which nobody looks.
    world.show(1, vec![]);
    assert_eq!((world.go(7_200), world.reads.wakes()), (0, None));
}

#[test]
fn a_persons_page_is_no_agents_because_one_looks_too() {
    let mut world = World::new();
    world.show(1, vec![workload(None)]);
    let now = world.now();
    world.reads.show(2, Asker::Agent, vec![workload(None)], now);
    while world.open.iter().all(|(_, path)| !path.contains("_range")) {
        world.ask();
        if world.open.iter().any(|(_, path)| path.contains("_range")) {
            break;
        }
        world.hear(0);
    }
    assert_eq!(world.open.len(), 3, "an agent alone has two at once");
}

#[test]
fn what_it_holds_may_be_other_after_an_hour() {
    let namespace = page(Subject::Namespace("shop".into()), &[Topic::Cpu]);
    let mut world = World::new();
    world.show(1, vec![namespace.clone()]);
    world.go(3_500);
    let ranked = |world: &World| {
        world.asked.iter().filter(|(query, _)| query.contains("(avg_over_time(node_name")).count()
    };
    let rules = [
        "node_namespace_pod_container:container_cpu_usage_seconds_total:sum_rate5m",
        crate::profile::MEMORY_RULE,
    ];
    world.metrics.extend(rules);
    world.go(200);
    assert_eq!(ranked(&world), 1, "the largest are looked for in another way");
    // It doesn't say it now, and is the same still.
    world.says("count by (__name__)", DOWN);
    world.go(3_600);
    assert!(world.reads.profile().unwrap().has_container_rules());
    assert_eq!(world.reading(&namespace).problem, None);
}

#[test]
fn points_of_two_steps_are_never_together() {
    let mut world = World::new();
    world.says("count by (__name__)", DOWN);
    world.show(1, vec![pod()]);
    world.settle();
    let of = |world: &World, id: &str| world.reading(&pod()).series(id).to_vec();
    let points = &of(&world, "memory")[0].points;
    assert_eq!(points[1].0 - points[0].0, 60_000);
    // Now it is known that there is a sample every thirty seconds.
    world.says.clear();
    world.says("max by (container)", DOWN);
    world.go(120);
    let points = &of(&world, "cpu")[0].points;
    assert_eq!((points[1].0 - points[0].0, of(&world, "memory").len()), (30_000, 0));
}

#[test]
fn what_is_gone_meanwhile_is_asked_for_as_a_whole() {
    let mut world = World::new();
    world.show(1, vec![pod()]);
    world.settle();
    world.at += 60;
    world.ask();
    world.reads.kept.clear();
    world.settle();
    let reading = world.reading(&pod());
    assert_eq!(reading.series("cpu")[0].points.len(), 121);
    assert_eq!(world.asked.last().unwrap().1.unwrap().length(), 3_600);
}

#[test]
fn what_isnt_asked_any_more_isnt_shown() {
    let of = |scaler| {
        let Shown { what: What::Page { subject, .. }, when } = workload(scaler) else { panic!() };
        let topics = [Topic::Restarts, Topic::Scaler].into();
        Shown { what: What::Page { subject, topics, saved: Vec::new() }, when }
    };
    const PARTIAL: (u16, &str) = (
        200,
        r#"{"status":"success","warnings":["a store is away"],
        "data":{"resultType":"matrix","result":[]}}"#,
    );
    let mut world = World::new();
    world.show(1, vec![of(Some("api"))]);
    world.settle();
    assert_eq!(world.reading(&of(Some("api"))).answers.len(), 2);
    world.says("sum", PARTIAL);
    world.says("label_replace", PARTIAL);
    world.at += 60;
    world.settle();
    let notes = &world.reading(&of(Some("api"))).notes;
    assert_eq!(notes[..], ["Partial answer: a store is away"], "it is said once");
    world.show(1, vec![of(None)]);
    world.at += 60;
    world.settle();
    let ids: Vec<_> = world.reading(&of(None)).answers.keys().cloned().collect();
    assert_eq!(ids, ["restarts"]);
}

#[derive(Clone, Debug)]
enum Happens {
    Shows(u64, Vec<u8>),
    Hears(usize, u8),
    Waits(u16),
    Retry(bool),
}

fn happens() -> impl Strategy<Value = Happens> {
    prop_oneof![
        2 => (0..3_u64, prop::collection::vec(0..9_u8, 0..4)).prop_map(|(who, what)| Happens::Shows(who, what)),
        8 => (0..4_usize, 0..14_u8).prop_map(|(at, how)| Happens::Hears(at, how)),
        3 => (0..200_u16).prop_map(Happens::Waits),
        1 => any::<bool>().prop_map(Happens::Retry),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// Whatever happens: no more than four at once, the same never twice at once, it never
    /// goes round with nothing to do, and in the end everything that is shown is read.
    #[test]
    fn whatever_happens_what_is_shown_is_read_in_the_end(
        what in prop::collection::vec(happens(), 0..120),
    ) {
        let last = |what| Shown { what, when: When::Last(Range::Hour) };
        let shown = |which: u8| match which {
            0 => pod(),
            1 => workload(None),
            2 => workload(Some("api")),
            3 => page(Subject::Namespace("shop".into()), &[Topic::Cpu, Topic::Memory, Topic::Idle]),
            4 => last(What::Cluster),
            5 => last(What::Namespaces(Vec::new())),
            6 => last(What::Nodes),
            7 => last(What::Volumes(Vec::new())),
            _ => Shown { when: When::Between { start: START - 900, end: START }, ..pod() },
        };
        let mut world = World::new();
        for what in what {
            match what {
                Happens::Shows(who, what) => {
                    let asker = if who == 2 { Asker::Agent } else { Asker::Page };
                    let shown = what.into_iter().map(shown).collect();
                    let now = world.now();
                    world.reads.show(who, asker, shown, now);
                }
                Happens::Hears(at, how) if at < world.open.len() => {
                    if how > 5 {
                        world.hear(at);
                    } else {
                        let (request, _) = world.open.remove(at);
                        let body = |(code, body): (u16, &'static str), retry_after| {
                            Heard::Answer { code, retry_after, body: body.as_bytes() }
                        };
                        let heard = match how {
                            0 => body(DOWN, None),
                            1 => body(REFUSED, None),
                            2 => body((429, ""), Some("20")),
                            3 => body(FORBIDDEN, None),
                            4 => Heard::Broke("gone"),
                            _ => body((404, "<html>"), None),
                        };
                        world.reads.heard(request, heard, world.now());
                    }
                }
                Happens::Hears(..) => {}
                Happens::Waits(count) => world.at += u64::from(count),
                Happens::Retry(is_press) => {
                    let on = if is_press { Occasion::Press } else { Occasion::Front };
                    world.reads.retry(on, world.now());
                }
            }
            world.ask();
            let open: BTreeSet<_> = world.open.iter().map(|(_, path)| path).collect();
            prop_assert!(open.len() == world.open.len() && open.len() <= 4);
        }
        world.show(9, (0..9).map(shown).collect());
        world.reads.retry(Occasion::Press, world.now());
        world.go(1_300);
        prop_assert_eq!(world.reads.why_not(), None);
        for which in 0..9 {
            let shown = shown(which);
            let reading = world.reading(&shown);
            prop_assert!(reading.problem.is_none(), "{:?}: {:?}", shown, reading);
            for query in &reading.plan.queries {
                prop_assert!(!reading.series(&query.id).is_empty(), "{}", query.text);
            }
        }
    }
}

fn sizing(subject: Subject, at: i64) -> Shown {
    Shown { what: What::Sizing(subject), when: When::Between { start: at, end: at } }
}

fn api() -> Subject {
    let (namespace, kind, name) = ("shop".into(), "Deployment".into(), "api".into());
    Subject::Workload { namespace, kind, name, scaler: None }
}

#[test]
fn seven_days_are_read_once_and_only_of_the_pods_that_were_found() {
    let mut world = World::new();
    let shown = sizing(api(), START);
    world.show(1, vec![shown.clone()]);
    let asked = world.settle();
    let of_it: Vec<_> =
        asked.iter().filter(|query| query.contains("[7d") || query.contains("[168h")).collect();
    // Which pods there were, and then what they used; memory's highest is of all samples.
    assert!(of_it[0].starts_with("max by (namespace,pod)("), "{}", of_it[0]);
    assert!(of_it[1..].iter().all(|query| query.contains("pod=~\"a\"")), "{of_it:#?}");
    assert_eq!(of_it.len(), 6, "{of_it:#?}");
    assert!(world.moments.iter().rev().take(6).all(|at| *at == Some(START)));
    let reading = world.reading(&shown);
    assert_eq!(reading.series(sizing::WHOSE).len(), 1);
    assert_eq!(reading.span, Some(Span { start: START - 7 * 86_400, end: START, step: 300 }));
    assert_eq!((&reading.problem, reading.at), (&None, Some(seconds(10_000))));
    // However long it is looked at, and whatever comes of the network. A press asks again.
    let sent = |world: &World| {
        world.asked.iter().filter(|(query, _)| query.contains("quantile_over_time")).count()
    };
    assert_eq!(sent(&world), 3);
    world.go(3_000);
    world.reads.retry(Occasion::Network, world.now());
    world.settle();
    assert_eq!(sent(&world), 3);
    world.reads.retry(Occasion::Press, world.now());
    world.settle();
    assert_eq!(sent(&world), 6);
}

#[test]
fn what_couldnt_be_sized_isnt_tried_again_by_itself() {
    let mut world = World::new();
    world.says("max by (namespace,pod)(", DOWN);
    let shown = sizing(api(), START);
    world.show(1, vec![shown.clone()]);
    world.settle();
    let reading = world.reading(&shown);
    assert!(reading.problem.is_some() && reading.plan.queries.is_empty());
    let sent = world.asked.len();
    world.reads.retry(Occasion::Network, world.now());
    assert_eq!(world.go(3_000), 0, "{:?}", &world.asked[sent..]);
    world.says.clear();
    world.reads.retry(Occasion::Press, world.now());
    world.settle();
    assert_eq!(world.reading(&shown).problem, None);
    assert!(!world.reading(&shown).series("cpu-p95").is_empty());
}

#[test]
fn a_cluster_goes_in_wider_steps_than_a_page() {
    let mut world = World::new();
    let shown = |what| Shown { what, when: When::Last(Range::SixHours) };
    let (cluster, nodes) = (shown(What::Cluster), shown(What::Nodes));
    world.show(1, vec![cluster.clone(), nodes.clone()]);
    world.settle();
    let step = |of| world.reading(of).span.unwrap().step;
    assert_eq!((step(&cluster), step(&nodes)), (180, 360));
    assert_eq!(world.go(179), 0);
    assert!(world.go(1) > 0);
}
