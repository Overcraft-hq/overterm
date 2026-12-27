//! What a cluster serves: read either way, found by any name, and kept right.

#[path = "common/api.rs"]
mod api;
mod common;
#[path = "common/server.rs"]
#[allow(dead_code, reason = "keeping.rs has use for the rest")]
mod server;

use std::collections::BTreeMap;
use std::time::Duration;

use api::{Api, Resource, acme, resource, version};
use common::Chance;
use overterm_kube_rows::ask::Ask;
use overterm_kube_rows::cluster::Cluster;
use overterm_kube_rows::discovery::{Discovery, Stands, Verb, Version};
use overterm_kube_rows::kind::Kind;
use overterm_kube_rows::status::Status;
use overterm_kube_rows::walk::{Read, Walk};
use overterm_kube_rows::wire::{Heard, Now, Occasion, Request, Step};
use serde_json::{Value, json};
use server::{Answer, Server, Watch, ms, refusal};

fn at(since: Duration) -> Now {
    Now { since, clock: 1_793_700_000_000 + since.as_millis() as i64 }
}

fn seconds(count: u64) -> Duration {
    Duration::from_secs(count)
}

fn names(discovery: &Discovery) -> Vec<String> {
    discovery
        .kinds()
        .iter()
        .map(|served| format!("{} {}", served.kind, served.kind.version))
        .collect()
}

/// Walks through what `answer` says; what was asked, how many at once, and when
/// it was over.
struct Walked {
    outcome: Result<Read, Status>,
    asked: Vec<String>,
    at_once: usize,
    took: Duration,
}

/// `None` is no answer at all.
fn walk(mut answer: impl FnMut(&Ask, Duration) -> Option<(u16, Value)>) -> Walked {
    let mut walk = Walk::new(7);
    let (mut asked, mut at_once, mut since) = (Vec::new(), 0, seconds(1));
    let mut open = BTreeMap::<Request, Ask>::new();
    loop {
        while let Some(step) = walk.next(at(since)) {
            match step {
                Step::Close(request) => assert!(open.remove(&request).is_some()),
                Step::Ask { request, ask, streams } => {
                    assert!(!streams);
                    asked.push(ask.path.clone());
                    open.insert(request, ask);
                }
            }
        }
        at_once = at_once.max(open.len());
        if let Some(outcome) = walk.outcome() {
            assert!(open.is_empty(), "nothing is left open");
            return Walked { outcome, asked, at_once, took: since - seconds(1) };
        }
        // The last one asked is answered first.
        let answers = |(request, ask): (&Request, &Ask)| Some((*request, answer(ask, since)?));
        let Some((request, (code, body))) = open.iter().rev().find_map(answers) else {
            since = walk.wakes().expect("it never ends");
            continue;
        };
        open.remove(&request);
        let body = body.to_string();
        let heard = Heard::Answer { code, retry_after: None, body: body.as_bytes() };
        walk.heard(request, heard, at(since));
    }
}

fn served(api: &Api) -> Discovery {
    walk(|ask, _| Some(api.answer(&ask.path, ask.accept))).outcome.expect("it answers").discovery
}

#[test]
fn both_ways_say_the_same() {
    let mut api = acme();
    let new = walk(|ask, _| Some(api.answer(&ask.path, ask.accept)));
    api.is_aggregated = false;
    let old = walk(|ask, _| Some(api.answer(&ask.path, ask.accept)));
    assert_eq!(new.asked, ["/version", "/api", "/apis"]);
    assert_eq!(
        old.asked,
        [
            "/version",
            "/api",
            "/apis",
            "/apis/apps/v1",
            "/apis/events.k8s.io/v1",
            "/apis/gateway.acme.example/v1",
            "/apis/gateway.acme.example/v1alpha2",
            "/apis/apiextensions.k8s.io/v1",
            "/apis/metrics.k8s.io/v1beta1",
            // `/apis` was answered first, and the core group comes first all the same.
            "/api/v1",
        ]
    );
    let (new, old) = (new.outcome.expect("it answers"), old.outcome.expect("it answers"));
    assert_eq!(new.version, Some(Version { minor: Some(34), full: "v1.34.2-acme".into() }));
    assert_eq!((&new.version, &new.discovery), (&old.version, &old.discovery));
    assert_eq!(
        names(&new.discovery),
        [
            "bindings v1",
            "events v1",
            "pods v1",
            "nodes v1",
            "deployments.apps v1",
            "events.events.k8s.io v1",
            "gateways.gateway.acme.example v1",
            // The group prefers v1, and only this version has it.
            "tcproutes.gateway.acme.example v1alpha2",
            "customresourcedefinitions.apiextensions.k8s.io v1",
            "pods.metrics.k8s.io v1beta1",
        ]
    );
    assert!(new.discovery.failed().is_empty());
}

#[test]
fn a_kind_says_what_may_be_done_with_it() {
    let discovery = served(&acme());
    let of = |name: &str| discovery.find(name).expect("it is served");
    let pods = of("pods");
    assert_eq!(pods.kind, Kind::pods());
    assert_eq!(
        (&*pods.name, &*pods.singular, &pods.short[..]),
        ("Pod", "pod", &["po".to_owned()][..])
    );
    assert!(
        pods.is_followed() && pods.verbs.has(Verb::Patch) && pods.verbs.has(Verb::DeleteCollection)
    );
    assert!(
        pods.subresource("exec").has(Verb::Create) && !pods.subresource("log").has(Verb::Create)
    );
    assert!(!pods.subresource("scale").has(Verb::Get), "it has none");
    assert!(of("deploy").subresource("scale").has(Verb::Patch));
    assert!(!of("nodes").kind.namespaced);
    let measured = of("pods.metrics.k8s.io");
    assert!(
        measured.verbs.has(Verb::List)
            && !measured.verbs.has(Verb::Watch)
            && !measured.is_followed()
    );
    assert!(of("bindings").verbs.has(Verb::Create) && !of("bindings").verbs.has(Verb::List));
    let all: Vec<_> = discovery.category("all").map(|served| served.kind.to_string()).collect();
    assert_eq!(all, ["pods", "deployments.apps"]);
}

#[test]
fn a_kind_is_found_by_any_of_its_names() {
    let mut api = acme();
    // Names that others have too: a plural counts before a short name.
    api.groups.push(api::Group {
        name: "acme.example",
        versions: vec![version(
            "v1",
            vec![resource("po", "Depot", &["deploy", "depots"]), resource("nodes", "Node", &[])],
        )],
    });
    let discovery = served(&api);
    let find = |name: &str| discovery.find(name).map(|served| served.kind.to_string());
    for (name, kind) in [
        ("pods", "pods"),
        ("pod", "pods"),
        ("Pod", "pods"),
        (" PODS ", "pods"),
        ("po", "po.acme.example"),
        ("po.", "pods"),
        ("nodes", "nodes"),
        ("nodes.acme.example", "nodes.acme.example"),
        ("events", "events"),
        ("ev", "events"),
        ("events.events.k8s.io", "events.events.k8s.io"),
        ("deploy", "deployments.apps"),
        ("deploy.apps", "deployments.apps"),
        ("Deployment.apps", "deployments.apps"),
        ("deployments.v1.apps", "deployments.apps"),
        ("pods.v1.", "pods"),
        ("depot", "po.acme.example"),
        ("deploy.acme.example", "po.acme.example"),
        ("podmetrics", "pods.metrics.k8s.io"),
        ("TCPRoute", "tcproutes.gateway.acme.example"),
        ("crd", "customresourcedefinitions.apiextensions.k8s.io"),
    ] {
        assert_eq!(find(name).as_deref(), Some(kind), "{name}");
    }
    for name in
        ["", " ", ".", "..", "x", "pods.apps", "deployments.v2.apps", "deployments.v1", "pods.v1"]
    {
        assert_eq!(find(name), None, "{name}");
    }
}

#[test]
fn a_group_that_is_down_loses_only_itself() {
    for is_aggregated in [true, false] {
        let mut api = Api { is_aggregated, ..acme() };
        api.group("metrics.k8s.io").versions[0].is_down = true;
        // Its other version answers.
        api.group("gateway.acme.example").versions[0].is_down = true;
        let discovery = served(&api);
        let failed: Vec<_> = discovery.failed().iter().map(ToString::to_string).collect();
        assert_eq!(failed, ["gateway.acme.example/v1", "metrics.k8s.io/v1beta1"]);
        assert!(discovery.failed().iter().all(|failed| !failed.why.is_empty()));
        assert_eq!(names(&discovery).len(), 9);
        let stands =
            |name: &str, group: &str| discovery.stands(&Kind::new(group, "v1", name, true));
        assert!(
            matches!(stands("gateways", "gateway.acme.example"), Stands::Served(served) if served.kind.version == "v1alpha2")
        );
        assert_eq!(stands("pods", "metrics.k8s.io"), Stands::Unknown, "nobody can tell");
        assert_eq!(stands("widgets", "acme.example"), Stands::Gone);
        assert_eq!(stands("deployment", "apps"), Stands::Gone, "by its plural only");
    }
}

/// The older way, with one list each.
#[test]
fn one_list_that_fails_doesnt_hold_the_rest_up() {
    let api = Api { is_aggregated: false, ..acme() };
    let failing = |how: &dyn Fn(Duration) -> Option<(u16, Value)>| {
        walk(|ask, since| {
            if ask.path.contains("metrics") {
                how(since)
            } else {
                Some(api.answer(&ask.path, ask.accept))
            }
        })
    };
    let count =
        |walked: &Walked| walked.asked.iter().filter(|path| path.contains("metrics")).count();
    // Not a word: ten seconds, where the server itself is given ninety.
    let silent = failing(&|_| None);
    assert_eq!((silent.took, count(&silent)), (seconds(10), 1));
    // Down, not there, not allowed: noted at once.
    for code in [503, 404, 403] {
        let down = failing(&|_| Some((code, Value::Null)));
        assert_eq!((down.took, count(&down)), (Duration::ZERO, 1), "{code}");
        assert_eq!(down.outcome.expect("the rest").discovery.failed().len(), 1);
    }
    // Only busy, or nonsense: three times.
    let odd = [
        (429, Value::Null),
        (500, Value::Null),
        (200, json!("x")),
        (200, json!({"kind": "Status"})),
    ];
    for answer in odd {
        let busy = failing(&|_| Some(answer.clone()));
        assert!(
            busy.took > ms(300) && busy.took < seconds(1) && count(&busy) == 3,
            "{:?}",
            busy.took
        );
        assert_eq!(busy.outcome.expect("the rest").discovery.failed().len(), 1);
    }
    let busy = failing(&|since| {
        Some(if since < ms(1100) {
            (429, Value::Null)
        } else {
            api.answer("/apis/metrics.k8s.io/v1beta1", "")
        })
    });
    assert!(busy.outcome.expect("all of it").discovery.failed().is_empty());
    // Who it is, whichever part asks: nothing of it is good then.
    let refused = failing(&|_| Some((401, Value::Null)));
    assert_eq!(refused.outcome.map_err(|status| status.code).err(), Some(401));
    // Many groups, a few at a time, and all of them in the server's order.
    let mut many = api.clone();
    let plurals: Vec<&'static str> = (0..40).map(|at| &*format!("kind{at:02}").leak()).collect();
    for plural in &plurals {
        many.groups.push(api::Group {
            name: plural,
            versions: vec![version("v1", vec![resource(plural, "X", &[])])],
        });
    }
    let walked = walk(|ask, _| Some(many.answer(&ask.path, ask.accept)));
    assert_eq!((walked.asked.len(), walked.at_once), (50, 8));
    let own: Vec<_> = walked.outcome.expect("all of it").discovery.kinds()[10..]
        .iter()
        .map(|served| served.kind.resource.clone())
        .collect();
    assert_eq!(own, plurals);
}

#[test]
fn a_server_that_says_how_long_is_asked_then() {
    let mut walk = Walk::new(7);
    let Some(Step::Ask { request, .. }) = walk.next(at(seconds(1))) else { panic!("it asks") };
    let busy = Heard::Answer { code: 429, retry_after: Some("7"), body: b"" };
    walk.heard(request, busy, at(seconds(1)));
    let wakes = walk.wakes().expect("it asks again");
    assert!(wakes >= seconds(8) && wakes <= seconds(10), "{wakes:?}");
}

#[test]
fn without_the_server_there_is_nothing() {
    for failing in ["/version", "/api", "/apis", "/api/v1"] {
        let api = Api { is_aggregated: failing != "/api/v1", ..acme() };
        let with = |answer: Option<(u16, Value)>| {
            walk(|ask, _| {
                if ask.path == failing {
                    answer.clone()
                } else {
                    Some(api.answer(&ask.path, ask.accept))
                }
            })
        };
        let count = |walked: &Walked| walked.asked.iter().filter(|path| *path == failing).count();
        let busy = with(Some((503, Value::Null)));
        assert_eq!(
            (count(&busy), busy.outcome.map_err(|status| status.code).err()),
            (3, Some(503)),
            "{failing}"
        );
        let silent = with(None);
        assert!(silent.outcome.is_err(), "{failing}");
        assert!(
            (seconds(270)..seconds(272)).contains(&silent.took),
            "{failing}: {:?}",
            silent.took
        );
        let refused = with(Some((401, Value::Null)));
        assert_eq!(
            (count(&refused), refused.outcome.map_err(|status| status.code).err()),
            (1, Some(401)),
            "{failing}"
        );
        let forbidden = with(Some((403, Value::Null)));
        let odd = with(Some((200, json!({"kind": "Pod"}))));
        if failing == "/version" {
            // Nobody has to say it.
            for read in [forbidden, odd] {
                let read = read.outcome.expect("the rest");
                assert_eq!((read.version, read.discovery), (None, served(&api)));
            }
        } else {
            assert_eq!((count(&forbidden), forbidden.outcome.is_err()), (1, true));
            assert_eq!((count(&odd), odd.outcome.is_err()), (3, true));
        }
    }
}

#[test]
fn a_version_is_read_as_clouds_write_it() {
    let read = |minor: &str, full: &str| {
        Version::read(
            json!({"major": "1", "minor": minor, "gitVersion": full}).to_string().as_bytes(),
        )
    };
    let minor = |text: &str| read(text, "v1.30.4-eks-a737599").expect("a version").minor;
    assert_eq!(
        [minor("30"), minor("30+"), minor(""), minor("x"), minor("99999999999")],
        [Some(30), Some(30), None, None, None]
    );
    assert_eq!(read("30+", "v1.30.4-eks-a737599").expect("a version").full, "v1.30.4-eks-a737599");
    for odd in ["", "x", "[]", "{}", r#"{"minor":30}"#, r#"{"gitVersion":""}"#] {
        assert!(Version::read(odd.as_bytes()).is_err(), "{odd}");
    }
}

/// Whatever is sent is read, or refused, and none of it is kept without an end.
#[test]
fn hostile_answers_are_read_or_refused() {
    let one = |of: Value| {
        let answer = json!({"kind": "APIGroupDiscoveryList", "items": [{"metadata": {"name": "a"}, "versions": [
            {"version": "v1", "resources": of}]}]});
        walk(|ask, _| {
            Some(if ask.path == "/apis" {
                (200, answer.clone())
            } else {
                acme().answer(&ask.path, ask.accept)
            })
        })
        .outcome
        .expect("it is read")
        .discovery
    };
    // An odd part is left out, and the rest stays.
    let odd = one(
        json!([5, null, {}, {"resource": 7}, {"resource": ""}, {"resource": "x".repeat(300)}, {"resource": "bare"},
        {"resource": "good", "responseKind": 1, "scope": [], "verbs": null, "shortNames": ["g", 5, ""], "categories": {}, "subresources": [1, {}, {"subresource": "s", "verbs": 1}]}]),
    );
    assert_eq!(names(&odd)[4..], ["bare.a v1", "good.a v1"]);
    let good = odd.find("good").expect("it is there");
    assert_eq!(
        (&good.short[..], good.categories.len(), good.subresources.len()),
        (&["g".to_owned()][..], 0, 1)
    );
    // Too many, and too many of each.
    let many = one((0..30_000).map(|at| json!({"resource": format!("r{at}")})).collect());
    assert_eq!(many.kinds().len(), 20_000);
    let many = one(
        json!([{"resource": "r", "shortNames": vec!["s"; 9000], "subresources": vec![json!({"subresource": "s"}); 9000]}]),
    );
    let r = many.find("r").expect("it is there");
    assert_eq!((r.short.len(), r.subresources.len()), (50, 50));
    // The same twice is one.
    assert_eq!(one(json!([{"resource": "r"}, {"resource": "r"}])).kinds().len(), 5);
    // Very deep.
    let deep = |of: usize| {
        let (opens, closes) = ("[".repeat(of), "]".repeat(of));
        format!(r#"{{"kind":"APIGroupDiscoveryList","items":{opens}{closes}}}"#)
    };
    assert!(Version::read(deep(200_000).as_bytes()).is_err());
    // Any byte of any answer another one, or none after it.
    let mut chance = Chance(7);
    for is_aggregated in [true, false] {
        let api = Api { is_aggregated, ..acme() };
        for _ in 0..400 {
            let mut walk = Walk::new(chance.next());
            let mut since = seconds(1);
            while walk.outcome().is_none() {
                let Some(step) = walk.next(at(since)) else {
                    since = walk.wakes().unwrap_or(since).max(since);
                    continue;
                };
                let Step::Ask { request, ask, .. } = step else { continue };
                let mut body = api.answer(&ask.path, ask.accept).1.to_string().into_bytes();
                match chance.below(8) {
                    0 => body.truncate(chance.below(body.len())),
                    1 => {
                        for _ in 0..1 + chance.below(8) {
                            let at = chance.below(body.len());
                            body[at] = chance.next() as u8;
                        }
                    }
                    2 => body = deep(1000).into_bytes(),
                    _ => {}
                }
                walk.heard(
                    request,
                    Heard::Answer { code: 200, retry_after: None, body: &body },
                    at(since),
                );
            }
        }
    }
}

// MARK: kept

/// A cluster, what it is asked, and what it serves.
struct World {
    api: Api,
    /// The definitions of its own kinds, each the name of one of [`OWN`].
    definitions: Server,
    /// Those the server serves by now: it takes its time.
    is_served: Vec<(Duration, Vec<&'static str>)>,
    lag: Duration,
    cluster: Cluster,
    since: Duration,
    open: BTreeMap<Request, Open>,
    asked: Vec<(Duration, String)>,
    /// Whether the definitions were told of yet, and whether one was gone by
    /// then: nobody says so.
    is_told: bool,
    is_untold: bool,
}

enum Open {
    Waits(Ask),
    Watch(Watch),
}

const OWN: [&str; 3] = ["widgets.acme.example", "gadgets.acme.example", "gizmos.acme.example"];

impl World {
    fn new(api: Api) -> Self {
        let mut definitions = Server::new();
        definitions.streams = server::Streams::Serves;
        Self {
            api,
            definitions,
            is_served: vec![(Duration::ZERO, Vec::new())],
            lag: Duration::ZERO,
            cluster: Cluster::new(7),
            since: seconds(1),
            open: BTreeMap::new(),
            asked: Vec::new(),
            is_told: false,
            is_untold: false,
        }
    }

    fn define(&mut self, name: &'static str, is_there: bool) {
        let mut now = self.is_served.last().expect("the first").1.clone();
        now.retain(|has| *has != name);
        if is_there {
            now.push(name);
            now.sort();
            self.definitions.put("", name, "x");
        } else {
            self.definitions.delete("", name);
            self.is_untold |= !self.is_told;
        }
        self.is_served.push((self.since + self.lag, now));
    }

    /// What it serves now.
    fn serves(&self) -> Api {
        let served = self.is_served.iter().rev().find(|(since, _)| *since <= self.since);
        let resources = served.expect("the first").1.iter();
        let resources =
            resources.map(|name| resource(name.split('.').next().expect("its plural"), "Own", &[]));
        let mut api = self.api.clone();
        api.groups.push(api::Group {
            name: "acme.example",
            versions: vec![version("v1", resources.collect::<Vec<Resource>>())],
        });
        api
    }

    fn drive(&mut self) {
        while let Some(step) = self.cluster.next(at(self.since)) {
            match step {
                Step::Close(request) => assert!(self.open.remove(&request).is_some()),
                Step::Ask { request, ask, .. } => {
                    let is_same =
                        |open: &Open| matches!(open, Open::Waits(has) if has.path == ask.path);
                    assert!(!self.open.values().any(is_same), "{} is asked twice", ask.path);
                    self.asked.push((self.since, ask.path.clone()));
                    self.open.insert(request, Open::Waits(ask));
                }
            }
        }
    }

    fn heard(&mut self, request: Request, heard: Heard) {
        self.cluster.heard(request, heard, at(self.since));
    }

    fn answer(&mut self, request: Request) {
        let Some(Open::Waits(ask)) = self.open.remove(&request) else { panic!("nothing waits") };
        let (code, body) = if ask.path.contains("customresourcedefinitions") {
            match self.definitions.answer(&ask) {
                Answer::Whole(code, body) => {
                    self.is_told |= code == 200;
                    (code, body)
                }
                Answer::Watch(watch) => {
                    self.open.insert(request, Open::Watch(watch));
                    return self.heard(request, Heard::Began);
                }
            }
        } else {
            let (code, body) = self.serves().answer(&ask.path, ask.accept);
            (code, body.to_string().into())
        };
        self.heard(request, Heard::Answer { code, retry_after: None, body: &body });
    }

    fn waiting(&self) -> Vec<Request> {
        self.open
            .iter()
            .filter(|(_, open)| matches!(open, Open::Waits(_)))
            .map(|(request, _)| *request)
            .collect()
    }

    fn tell(&mut self) {
        let mut said = Vec::new();
        for (request, open) in &mut self.open {
            if let Open::Watch(watch) = open {
                said.push((*request, self.definitions.tell(watch)));
            }
        }
        for (request, said) in said.into_iter().filter(|(_, said)| !said.is_empty()) {
            self.is_told = true;
            self.heard(request, Heard::Bytes(&said));
        }
    }

    fn settle(&mut self) {
        loop {
            self.drive();
            let waiting = self.waiting();
            waiting.iter().for_each(|request| self.answer(*request));
            self.tell();
            if waiting.is_empty() && self.cluster.wakes().is_none_or(|at| at > self.since) {
                return;
            }
        }
    }

    fn pass(&mut self, time: Duration) {
        let until = self.since + time;
        loop {
            self.settle();
            let Some(next) = self.cluster.wakes().filter(|next| *next <= until) else { break };
            self.since = next;
        }
        self.since = until;
    }

    /// When a reading began since the last time this was asked.
    fn readings(&mut self) -> Vec<f64> {
        let readings = self.asked.drain(..).filter(|(_, path)| path == "/version");
        readings.map(|(at, _)| at.as_secs_f64()).collect()
    }

    fn own(&self) -> Vec<&str> {
        let kinds = self.cluster.discovery().into_iter().flat_map(Discovery::kinds);
        kinds
            .filter(|served| served.kind.group == "acme.example")
            .map(|served| &*served.kind.resource)
            .collect()
    }

    fn look(&mut self, looks: bool) {
        self.cluster.look(looks, at(self.since));
        self.drive();
    }
}

#[test]
fn what_is_served_is_read_once() {
    let mut world = World::new(acme());
    world.settle();
    assert!(world.cluster.news() && !world.cluster.news());
    assert_eq!(world.cluster.version().and_then(|version| version.minor), Some(34));
    assert!(world.cluster.streams().are_served());
    let paths: Vec<_> =
        world.asked.iter().map(|(_, path)| path.split('?').next().expect("a path")).collect();
    let definitions = "/apis/apiextensions.k8s.io/v1/customresourcedefinitions";
    assert_eq!(
        paths,
        ["/version", "/api", "/apis", definitions],
        "and then what may be new is watched"
    );
    // Nothing is new, so nothing is read.
    world.pass(seconds(3600));
    assert_eq!(world.readings(), [1.0]);
    // For five minutes it is as good when somebody comes back.
    world.look(false);
    assert!(world.open.is_empty() && world.cluster.wakes().is_none());
    world.pass(seconds(100));
    world.look(true);
    world.pass(seconds(10));
    assert_eq!(world.readings().len(), 1, "it was an hour old");
    world.look(false);
    world.pass(seconds(100));
    world.look(true);
    world.pass(seconds(10));
    assert_eq!((world.readings().len(), world.cluster.news()), (0, false));
}

#[test]
fn a_new_kind_shows_by_itself() {
    let mut world = World::new(acme());
    world.pass(seconds(60));
    world.readings();
    // Fifty changes in a moment, and the server serves the kinds a second later.
    world.lag = seconds(1);
    let since = world.since.as_secs_f64();
    for at in 0..50 {
        world.define(OWN[at % 3], true);
        world.pass(ms(5));
    }
    world.pass(seconds(60));
    let readings = world.readings();
    assert_eq!(readings.len(), 2, "a moment later, and once more: {readings:?}");
    assert!(
        (readings[0] - since - 0.3).abs() < 0.01 && (readings[1] - readings[0] - 5.0).abs() < 0.01,
        "{readings:?}"
    );
    assert_eq!(world.own(), ["gadgets", "gizmos", "widgets"]);
    assert!(world.cluster.news());
    world.define(OWN[0], false);
    world.pass(seconds(60));
    assert_eq!((world.readings().len(), world.own()), (2, vec!["gadgets", "gizmos"]));
    assert!(world.cluster.news());
    world.define(OWN[1], true);
    world.pass(seconds(60));
    assert!(world.readings().len() == 2 && !world.cluster.news(), "it is served as before");
    // One that is written all the time.
    for _ in 0..600 {
        world.define(OWN[1], true);
        world.pass(ms(100));
    }
    let readings = world.readings().len();
    assert!((12..=14).contains(&readings), "every five seconds: {readings}");
    // One that was there at first is no news; one that came between is.
    let mut world = World::new(acme());
    world.define(OWN[0], true);
    world.pass(seconds(60));
    assert_eq!((world.readings().len(), world.own()), (1, vec!["widgets"]));
    let mut world = World::new(acme());
    world.lag = seconds(1);
    world.define(OWN[0], true);
    world.pass(seconds(60));
    assert_eq!((world.readings(), world.own()), (vec![1.0, 6.0], vec!["widgets"]));
}

/// The first list of the definitions takes long, and one is gone by then.
#[test]
fn what_is_told_late_may_be_late() {
    let mut world = World::new(acme());
    world.define(OWN[0], true);
    while world.asked.iter().all(|(_, path)| !path.contains("definitions")) {
        world.drive();
        let waiting = world.waiting();
        let is_walk = |request: &&Request| matches!(&world.open[*request], Open::Waits(ask) if !ask.path.contains("definitions"));
        let walk: Vec<_> = waiting.iter().filter(is_walk).copied().collect();
        walk.into_iter().for_each(|request| world.answer(request));
    }
    assert_eq!(world.own(), ["widgets"]);
    world.define(OWN[0], false);
    world.since += seconds(20);
    world.pass(seconds(10));
    assert_eq!((world.readings().len(), world.own()), (3, vec![]));
}

/// While nobody looked something was defined: the watch goes on from where it
/// was, and says so.
#[test]
fn what_changed_meanwhile_is_not_missed() {
    let mut world = World::new(acme());
    world.pass(seconds(60));
    world.look(false);
    world.define(OWN[0], true);
    world.pass(seconds(60));
    assert_eq!(world.readings().len(), 1);
    world.look(true);
    world.pass(seconds(10));
    assert_eq!((world.readings().len(), world.own()), (2, vec!["widgets"]));
}

#[test]
fn where_definitions_may_not_be_read_all_is_read_again() {
    for (watches, lists) in [(true, false), (true, true)] {
        let mut world = World::new(acme());
        world.definitions.refuses_watches = watches;
        world.definitions.refuses = if lists { vec![None] } else { Vec::new() };
        world.pass(seconds(100));
        world.define(OWN[0], true);
        world.pass(seconds(3500));
        let asked = world.asked.iter().filter(|(_, path)| path.contains("definitions")).count();
        assert_eq!(asked, 2, "asked once for each way");
        let readings = world.readings();
        assert_eq!(readings.len(), 13, "every five minutes: {readings:?}");
        assert_eq!(world.own(), ["widgets"]);
        assert!(world.cluster.problem().is_none() && !world.cluster.is_stopped());
        world.definitions.refuses_watches = false;
        world.definitions.refuses.clear();
        world.cluster.retry(Occasion::Press, at(world.since));
        world.pass(seconds(10));
        world.readings();
        world.pass(seconds(3600));
        assert_eq!(world.readings().len(), 0, "a person tried again, and now they may");
    }
}

/// It is taken away in the middle of the watch.
#[test]
fn a_watch_that_is_refused_later_is_closed() {
    let mut world = World::new(acme());
    world.pass(seconds(60));
    let watch = *world.open.keys().next().expect("a watch");
    world.heard(watch, Heard::Bytes(&server::failure(403, "Forbidden")));
    world.drive();
    assert!(world.open.is_empty() && !world.cluster.is_stopped());
    world.readings();
    world.pass(seconds(600));
    assert_eq!((world.readings().len(), world.open.len()), (2, 0));
}

/// What the definitions' own list found out holds for every other one.
#[test]
fn a_server_that_refuses_to_stream_is_known_to() {
    let mut world = World::new(acme());
    world.definitions.streams = server::Streams::Refuses;
    world.settle();
    assert!(world.cluster.version().is_some() && !world.cluster.streams().are_served());
}

/// It may be another one the next time, and one that doesn't say so any more is
/// taken for the same.
#[test]
fn the_version_is_read_with_the_rest() {
    let mut world = World::new(acme());
    world.pass(seconds(60));
    assert!(world.cluster.news());
    world.api.minor = "30+";
    let read = |world: &mut World| {
        world.cluster.read_again(at(world.since));
        world.pass(seconds(60));
        world.cluster.version().and_then(|version| version.minor)
    };
    assert_eq!((read(&mut world), world.cluster.news()), (Some(30), true));
    assert!(!world.cluster.streams().are_served(), "that is newer");
    world.cluster.read_again(at(world.since));
    world.drive();
    let request = world.waiting()[0];
    world.open.remove(&request);
    world.heard(request, Heard::Answer { code: 403, retry_after: None, body: b"" });
    world.pass(seconds(60));
    assert_eq!(world.cluster.version().and_then(|version| version.minor), Some(30));
    assert!(!world.cluster.news());
}

/// Nobody can tell at first whether there are definitions.
#[test]
fn definitions_whose_group_was_down_are_followed_after() {
    let mut world = World::new(acme());
    world.api.group("apiextensions.k8s.io").versions[0].is_down = true;
    world.pass(seconds(60));
    assert_eq!(world.open.len(), 0);
    world.api.group("apiextensions.k8s.io").versions[0].is_down = false;
    world.pass(seconds(300));
    assert_eq!((world.readings().len(), world.open.len()), (2, 1));
}

/// A group that was down may be there again.
#[test]
fn what_did_not_answer_is_asked_again() {
    let mut world = World::new(acme());
    world.api.group("metrics.k8s.io").versions[0].is_down = true;
    world.pass(seconds(600));
    assert!((2..=3).contains(&world.readings().len()));
    world.api.group("metrics.k8s.io").versions[0].is_down = false;
    world.pass(seconds(301));
    let discovery = world.cluster.discovery().expect("it was read");
    assert!(discovery.failed().is_empty() && discovery.find("pods.metrics.k8s.io").is_some());
    world.readings();
    world.pass(seconds(3600));
    assert_eq!(world.readings().len(), 0);
}

#[test]
fn a_reading_that_fails_is_said_and_tried_again() {
    let mut world = World::new(acme());
    let refuse = |world: &mut World, code: u16| {
        while world.since < seconds(4000) {
            world.drive();
            while let Some(request) = world.waiting().first() {
                world.open.remove(request);
                world.heard(
                    *request,
                    Heard::Answer { code, retry_after: None, body: &refusal(code, "Refused") },
                );
                world.drive();
            }
            let Some(next) = world.cluster.wakes() else { return };
            world.since = next;
        }
    };
    // How often it was read, and how long it waited at last.
    let waits = |world: &mut World| {
        let asked: Vec<_> = world.asked.drain(..).map(|(at, _)| at.as_secs_f64()).collect();
        let last = asked.windows(2).map(|two| two[1] - two[0]).fold(0.0, f64::max);
        (asked.len() / 3, last)
    };
    refuse(&mut world, 503);
    assert_eq!(world.cluster.problem().map(|status| status.code), Some(503));
    assert!(world.cluster.discovery().is_none() && world.cluster.news());
    let (count, last) = waits(&mut world);
    assert!((130..=270).contains(&count) && (15.0..=30.0).contains(&last), "{count} {last}");
    world.pass(seconds(31));
    assert!(
        world.cluster.problem().is_none()
            && world.cluster.discovery().is_some()
            && world.cluster.news()
    );
    // What was read stands, and there is less haste.
    let mut world = World::new(acme());
    world.pass(seconds(60));
    world.asked.clear();
    world.cluster.read_again(at(world.since));
    refuse(&mut world, 503);
    let asked: Vec<_> =
        world.asked.iter().filter(|(_, path)| path == "/version").cloned().collect();
    world.asked = asked;
    let (count, last) = waits(&mut world);
    assert!((14..=40).contains(&count) && (150.0..=300.0).contains(&last), "{count} {last}");
    assert!(world.cluster.problem().is_some() && world.cluster.discovery().is_some());
    // Who it is: nothing more before a person says so.
    let mut world = World::new(acme());
    refuse(&mut world, 401);
    assert_eq!(
        (world.asked.len(), world.cluster.is_stopped(), world.cluster.wakes()),
        (1, true, None)
    );
    world.look(false);
    world.look(true);
    world.pass(seconds(3600));
    assert_eq!(world.asked.len(), 1);
    world.cluster.retry(Occasion::Press, at(world.since));
    world.settle();
    assert!(world.cluster.discovery().is_some() && !world.cluster.is_stopped());
    // It is said while the definitions are watched: that ends too.
    world.pass(seconds(60));
    world.cluster.read_again(at(world.since));
    world.drive();
    assert_eq!((world.open.len(), world.waiting().len()), (2, 1));
    let request = world.waiting()[0];
    world.open.remove(&request);
    world.heard(request, Heard::Answer { code: 401, retry_after: None, body: b"" });
    world.drive();
    assert!(world.open.is_empty() && world.cluster.is_stopped(), "at once");
    world.cluster.retry(Occasion::Press, at(world.since));
    world.settle();
    assert_eq!((world.open.len(), world.cluster.is_stopped()), (1, false));
    // One that may not be asked at all is asked seldom.
    let mut other = World::new(acme());
    refuse(&mut other, 403);
    assert!((13 * 3..=14 * 3).contains(&other.asked.len()), "{}", other.asked.len());
    // So is a sign-in that is needed.
    let mut other = World::new(acme());
    other.drive();
    let first = other.waiting()[0];
    other.open.remove(&first);
    other.heard(first, Heard::Stopped("Sign in first."));
    other.pass(seconds(3600));
    assert_eq!((other.asked.len(), other.cluster.is_stopped()), (1, true));
    assert_eq!(other.cluster.problem().map(ToString::to_string), Some("Sign in first.".into()));
    // The same said of the definitions, minutes later: what was read stands.
    world.pass(seconds(60));
    let watch = *world.open.keys().next().expect("a watch");
    world.open.remove(&watch);
    world.heard(watch, Heard::Stopped("Sign in first."));
    world.asked.clear();
    world.pass(seconds(3600));
    assert_eq!((world.asked.len(), world.open.len()), (0, 0));
    assert_eq!(world.cluster.problem().map(ToString::to_string), Some("Sign in first.".into()));
    assert!(world.cluster.discovery().is_some());
    world.cluster.retry(Occasion::Press, at(world.since));
    world.pass(seconds(10));
    assert_eq!((world.cluster.problem(), world.open.len()), (None, 1));
}

#[test]
fn a_window_or_a_network_brings_back_only_what_was_cut_off() {
    for occasion in [Occasion::Front, Occasion::Network] {
        // Of everything that is asked `heard` is heard, for so many seconds more.
        let hear = |world: &mut World, heard: Heard, more: u64| {
            let until = world.since + seconds(more);
            while world.since < until {
                world.drive();
                while let Some(request) = world.waiting().first() {
                    world.open.remove(request);
                    world.heard(*request, heard);
                    world.drive();
                }
                let Some(next) = world.cluster.wakes() else { break };
                world.since = next;
            }
        };
        let hears = |heard: Heard| {
            let mut world = World::new(acme());
            hear(&mut world, heard, 400);
            // Between two readings.
            world.since -= seconds(1).min(world.since);
            world.asked.clear();
            world
        };
        let cut_off = Heard::Broke("connection refused");
        let mut world = hears(cut_off);
        world.drive();
        assert_eq!(world.asked.len(), 0, "it waits");
        // A tunnel takes a moment, so the next wait is a short one again.
        let since = world.since;
        world.cluster.retry(occasion, at(since));
        hear(&mut world, cut_off, 1);
        assert!(world.since <= since + seconds(8), "{:?}", world.since - since);
        world.since -= seconds(1);
        world.asked.clear();
        world.cluster.retry(occasion, at(world.since));
        world.drive();
        assert_eq!(world.asked.len(), 1, "at once");
        // Once more while it is read, which is no reason to read it twice.
        world.cluster.retry(occasion, at(world.since));
        world.settle();
        assert_eq!(world.readings().len(), 1);
        assert!(world.cluster.discovery().is_some() && world.cluster.problem().is_none());
        // Nothing is wrong, and nothing is read for a look at the window.
        world.asked.clear();
        world.cluster.retry(occasion, at(world.since));
        world.settle();
        assert_eq!(world.asked.len(), 0);

        for heard in [
            Heard::Stopped("Sign in first."),
            Heard::Answer { code: 401, retry_after: None, body: b"" },
            Heard::Answer { code: 503, retry_after: None, body: b"" },
            Heard::Answer { code: 403, retry_after: None, body: b"" },
        ] {
            let mut world = hears(heard);
            let wakes = world.cluster.wakes();
            world.cluster.retry(occasion, at(world.since));
            world.drive();
            assert_eq!((world.asked.len(), world.cluster.wakes()), (0, wakes), "{heard:?}");
            assert!(world.cluster.problem().is_some());
            world.cluster.retry(Occasion::Press, at(world.since));
            world.settle();
            assert!(world.cluster.discovery().is_some() && world.cluster.problem().is_none());
        }

        // The watch of the definitions alone was cut off.
        let mut world = World::new(acme());
        world.pass(seconds(60));
        for _ in 0..12 {
            let open = *world.open.keys().next().expect("a watch, or one that is asked for");
            world.open.remove(&open);
            world.heard(open, Heard::Broke("connection reset"));
            world.since = world.cluster.wakes().expect("it waits");
            world.drive();
        }
        let open = *world.open.keys().next().expect("one that is asked for");
        world.open.remove(&open);
        world.heard(open, Heard::Broke("connection reset"));
        world.drive();
        assert_eq!(world.open.len(), 0);
        world.cluster.retry(occasion, at(world.since));
        world.drive();
        assert_eq!(world.open.len(), 1, "at once");
    }
}

/// The kind of a list that got a 404.
#[test]
fn a_kind_that_was_not_found_is_looked_up() {
    let mut world = World::new(acme());
    world.pass(seconds(60));
    world.readings();
    world.cluster.read_again(at(world.since));
    world.settle();
    assert_eq!(world.readings().len(), 1, "at once");
    world.cluster.read_again(at(world.since));
    world.settle();
    assert_eq!(world.readings().len(), 0);
    world.pass(seconds(6));
    assert_eq!(world.readings().len(), 1, "but not again and again");
}

#[test]
fn whatever_goes_wrong_what_is_served_is_known_in_the_end() {
    for seed in 0..500 {
        let mut chance = Chance(seed);
        let mut world = World::new(Api { is_aggregated: chance.below(3) > 0, ..acme() });
        world.cluster = Cluster::new(seed);
        world.lag = *chance.one(&[Duration::ZERO, ms(500), seconds(4)]);
        world.definitions.streams =
            *chance.one(&[server::Streams::Serves, server::Streams::Refuses]);
        let mut looked = true;
        for _ in 0..150 {
            match chance.below(16) {
                0..3 => world.define(chance.one(&OWN), chance.below(3) > 0),
                3 => world.definitions.forget(),
                4 => {
                    let version = &mut world.api.group("metrics.k8s.io").versions[0];
                    version.is_down = !version.is_down;
                }
                5..10 => {
                    let waiting = world.waiting();
                    let Some(request) = waiting.get(chance.below(waiting.len())) else { continue };
                    match chance.below(12) {
                        0 => {
                            world.open.remove(request);
                            let code = *chance.one(&[429, 500, 503]);
                            world.heard(
                                *request,
                                Heard::Answer { code, retry_after: None, body: b"" },
                            );
                        }
                        1 => {
                            world.open.remove(request);
                            world
                                .heard(*request, *chance.one(&[Heard::Broke("cut"), Heard::Ended]));
                        }
                        _ => world.answer(*request),
                    }
                }
                10 | 11 => world.tell(),
                12 => {
                    let is_watch = |open: &(&Request, &Open)| matches!(open.1, Open::Watch(_));
                    let watch = world.open.iter().find(is_watch).map(|(request, _)| *request);
                    if let Some(watch) = watch {
                        world.open.remove(&watch);
                        world.heard(watch, *chance.one(&[Heard::Ended, Heard::Broke("cut")]));
                    }
                }
                13 => {
                    looked = !looked;
                    world.cluster.look(looked, at(world.since));
                }
                14 => {
                    let occasion = [Occasion::Press, Occasion::Front, Occasion::Network];
                    world.cluster.retry(*chance.one(&occasion), at(world.since));
                }
                _ => {
                    let to =
                        world.since + *chance.one(&[ms(50), seconds(1), seconds(20), seconds(200)]);
                    world.since =
                        world.cluster.wakes().map_or(to, |wakes| wakes.clamp(world.since, to));
                }
            }
            world.drive();
            assert!(looked || world.open.is_empty(), "seed {seed}");
            assert!(!looked || world.cluster.wakes().is_some(), "seed {seed}: none for ever");
        }
        // One that goes down after it was read is not told either.
        world.api.group("metrics.k8s.io").versions[0].is_down = false;
        world.look(true);
        world.pass(seconds(700));
        if world.is_untold {
            // Its list was asked for, and there was a 404.
            world.cluster.read_again(at(world.since));
            world.settle();
        }
        assert_eq!(world.cluster.discovery(), Some(&served(&world.serves())), "seed {seed}");
        assert!(world.cluster.problem().is_none(), "seed {seed}");
    }
}
