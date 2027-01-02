//! Which marked objects are asked for one by one, when, and what becomes of the
//! answers. The names are made up.

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use common::NOW;
use overterm_kube_gitops::app::{AppKey, Member, MemberKey};
use overterm_kube_gitops::apps::Apps;
use overterm_kube_gitops::health::{Health, Kind, Told};
use overterm_kube_gitops::marked::Marked;
use overterm_kube_gitops::minute::{Minute, PER_MINUTE};
use overterm_kube_gitops::reads::{News, Reads};
use overterm_kube_gitops::tracking::Instance;
use overterm_kube_gitops::workload::Workload;
use overterm_kube_rows::kind::Kind as Listed;
use overterm_kube_rows::rows::Rows;
use overterm_kube_rows::table::Reader;
use overterm_kube_rows::wire::{Heard, Now, Occasion, Request, Step};
use proptest::prelude::*;
use serde_json::{Value, json};

/// A kind's list: what it is asked for by, and its columns.
fn list(kind: &Kind) -> (Listed, &'static [&'static str]) {
    let (resource, columns): (_, &[&str]) = match kind {
        Kind::Deployment => ("deployments", &["Name", "Ready", "Up-to-date", "Available", "Age"]),
        Kind::StatefulSet => ("statefulsets", &["Name", "Ready"]),
        Kind::Rollout => ("rollouts", &["Name", "Desired", "Available"]),
        Kind::CronJob => ("cronjobs", &["Name", "Active", "Last Schedule", "Age"]),
        Kind::Autoscaler => ("horizontalpodautoscalers", &["Name", "Targets"]),
        _ => ("services", &["Name", "Type"]),
    };
    (Listed::new(kind.group(), "v1", resource, true), columns)
}

/// One object's row.
#[derive(Clone, Debug)]
struct Row {
    name: String,
    cells: Vec<&'static str>,
    generation: i64,
    /// So many seconds ago.
    changed: i64,
    created: i64,
    /// Its tracking id; `None`: its own, of an app of its name.
    mark: Option<String>,
}

const DAY: i64 = 86_400;

fn row(name: &str, cells: &[&'static str]) -> Row {
    let (name, cells) = (name.into(), cells.to_vec());
    Row { name, cells, generation: 4, changed: DAY, created: 9 * DAY, mark: None }
}

/// A Deployment that is well by its cells and wasn't changed lately.
fn ready(name: &str) -> Row {
    row(name, &["2/2", "2", "2"])
}

fn rows(kind: &Kind, of: &[Row]) -> Rows {
    laid_out(kind, list(kind).1, of)
}

fn laid_out(kind: &Kind, columns: &[&str], of: &[Row]) -> Rows {
    let (listed, _) = list(kind);
    let row = |row: &Row| {
        let name = &row.name;
        let own = || format!("{name}:{}/{}:shop/{name}", kind.group(), kind.name());
        let mark = row.mark.clone().unwrap_or_else(own);
        let mut cells = vec![json!(name)];
        cells.extend(row.cells.iter().map(|cell| json!(cell)));
        json!({ "cells": cells, "object": { "metadata": {
            "name": name, "namespace": "shop", "generation": row.generation,
            "creationTimestamp": common::ago(row.created),
            "annotations": { "argocd.argoproj.io/tracking-id": mark },
            "managedFields": [
                { "manager": "argocd-controller", "time": common::ago(row.changed) },
            ],
        } } })
    };
    let answer = json!({
        "kind": "Table", "apiVersion": "meta.k8s.io/v1",
        "columnDefinitions": columns.iter().map(|name| json!({ "name": name, "type": "string" }))
            .collect::<Vec<_>>(),
        "rows": of.iter().map(row).collect::<Vec<_>>(),
    });
    let reader = Reader::new(&listed, None).keeping(Some(Marked::keep));
    let mut rows = Rows::new(listed.clone());
    rows.list(None, reader.read(answer.to_string().as_bytes(), None).unwrap(), NOW);
    rows
}

fn object(kind: &Kind, name: &str, generation: i64, spec: Value, status: Value) -> Value {
    let group = if kind.group().is_empty() { "v1".into() } else { format!("{}/v1", kind.group()) };
    json!({
        "apiVersion": group, "kind": kind.name(),
        "metadata": { "name": name, "namespace": "shop", "generation": generation },
        "spec": spec, "status": status,
    })
}

/// A Deployment of two of which so many are there.
fn deployment(name: &str, generation: i64, available: i64) -> Value {
    let status = json!({
        "observedGeneration": generation, "replicas": 2, "updatedReplicas": 2,
        "availableReplicas": available,
    });
    object(&Kind::Deployment, name, generation, json!({ "replicas": 2 }), status)
}

/// The Deployment `acme-api`, given up.
fn stalled() -> Value {
    let status = json!({ "observedGeneration": 4, "conditions": [
        { "type": "Progressing", "status": "False", "reason": "ProgressDeadlineExceeded" },
    ] });
    object(&Kind::Deployment, "acme-api", 4, json!({}), status)
}

fn rollout(name: &str, phase: &str) -> Value {
    object(&Kind::Rollout, name, 4, json!({}), json!({ "phase": phase }))
}

/// One window that shows a cluster, and what it has asked for.
struct World {
    reads: Reads,
    minute: Minute,
    at: Duration,
    open: BTreeMap<String, Request>,
    closed: usize,
}

const fn seconds(count: u64) -> Duration {
    Duration::from_secs(count)
}

impl World {
    fn new(awaited: impl IntoIterator<Item = Kind>) -> Self {
        let reads = Reads::new(awaited);
        Self {
            reads,
            minute: Minute::default(),
            at: seconds(1_000),
            open: BTreeMap::new(),
            closed: 0,
        }
    }

    /// One that has these Deployments, and has asked for nothing.
    fn of(deployments: &[Row]) -> Self {
        let mut world = Self::new([Kind::Deployment]);
        world.list(&Kind::Deployment, deployments);
        world
    }

    fn now(&self) -> Now {
        Now { since: self.at, clock: NOW + (self.at - seconds(1_000)).as_millis() as i64 }
    }

    fn list(&mut self, kind: &Kind, of: &[Row]) {
        self.reads.rows(kind, &rows(kind, of), self.now());
    }

    /// What is asked for now, in its order.
    fn asks(&mut self) -> Vec<String> {
        let mut asked = Vec::new();
        let now = self.now();
        while let Some(step) = self.reads.next(&mut self.minute, now) {
            match step {
                Step::Ask { request, ask, streams } => {
                    assert!(!streams && ask.accept == "application/json");
                    let name = ask.path.rsplit('/').next().unwrap().to_owned();
                    self.open.insert(name.clone(), request);
                    asked.push(name);
                }
                Step::Close(request) => {
                    self.open.retain(|_, open| *open != request);
                    self.closed += 1;
                }
            }
        }
        let wakes = self.reads.wakes(&self.minute, self.now());
        assert!(wakes.is_none_or(|at| at > self.at), "it would go round and round: {wakes:?}");
        asked
    }

    /// The same after so many seconds.
    fn asks_after(&mut self, count: u64) -> Vec<String> {
        self.at += seconds(count);
        self.asks()
    }

    fn hear(&mut self, name: &str, heard: Heard) {
        let request = self.open.remove(name).unwrap_or_else(|| panic!("nobody asked for {name}"));
        let now = self.now();
        self.reads.heard(request, heard, &mut self.minute, now);
    }

    fn answer(&mut self, name: &str, with: &Value) {
        self.hear(name, answer(200, with.to_string().as_bytes()));
    }

    /// All that is open comes back as a Deployment that is well, until nothing
    /// more is asked now. What was asked for, in its order.
    fn well(&mut self) -> Vec<String> {
        let mut asked: Vec<String> = self.open.keys().cloned().collect();
        loop {
            for name in self.open.keys().cloned().collect::<Vec<_>>() {
                self.answer(&name, &deployment(&name, 4, 2));
            }
            let more = self.asks();
            if more.is_empty() {
                return asked;
            }
            asked.extend(more);
        }
    }

    /// How one is, as it is told now.
    fn news(&mut self) -> BTreeMap<String, String> {
        let News { changed, gone } = self.reads.news();
        let said = |member: Member| {
            let finding = member.finding.unwrap_or_default();
            let health = finding.health.map_or("Unread".into(), |health| health.to_string());
            let by = if finding.is_from_row { " (row)" } else { "" };
            (member.key.name, format!("{health}: {}{by}", finding.why))
        };
        let gone = gone.into_iter().map(|key| (key.name, "gone".into()));
        changed.into_iter().map(said).chain(gone).collect()
    }
}

fn answer(code: u16, body: &[u8]) -> Heard<'_> {
    Heard::Answer { code, retry_after: None, body }
}

fn numbered(count: usize, of: impl Fn(&str) -> Row) -> Vec<Row> {
    (0..count).map(|at| of(&format!("acme-svc-{at:03}"))).collect()
}

#[test]
fn a_change_is_read_and_readiness_alone_is_not() {
    let mut world = World::of(&[ready("acme-api")]);
    assert_eq!(world.asks(), ["acme-api"], "it was never read");
    world.answer("acme-api", &deployment("acme-api", 4, 2));
    assert_eq!(world.asks_after(3_600), [""; 0]);

    // Two thousand rows that become ready and not, their generation the same.
    let not_ready = || row("acme-api", &["1/2", "2", "1"]);
    for _ in 0..1_000 {
        world.list(&Kind::Deployment, &[not_ready()]);
        assert_eq!(world.asks_after(20), [""; 0]);
        world.list(&Kind::Deployment, &[ready("acme-api")]);
        assert_eq!(world.asks_after(20), [""; 0]);
    }
    world.list(&Kind::Deployment, &[Row { generation: 5, ..ready("acme-api") }]);
    assert_eq!(world.asks(), ["acme-api"]);
    // It moves again while it is read, and is asked for once more after that.
    world.list(&Kind::Deployment, &[Row { generation: 6, ..ready("acme-api") }]);
    world.answer("acme-api", &deployment("acme-api", 5, 2));
    assert_eq!(world.asks_after(14), [""; 0]);
    assert_eq!(world.asks_after(1), ["acme-api"]);
    // A row may be behind what was read.
    world.answer("acme-api", &deployment("acme-api", 7, 2));
    assert_eq!(world.asks_after(3_600), [""; 0]);
}

/// What no cell says is read once, and again when its row moves.
#[test]
fn a_cron_job_and_an_autoscaler_whose_metrics_are_unknown_are_read() {
    let mut world = World::new([Kind::CronJob, Kind::Autoscaler, Kind::Service]);
    world.list(&Kind::CronJob, &[row("acme-nightly", &["0", "60s"])]);
    let targets = |of| [row("acme-web", &[of]), row("acme-idle", &["cpu: 40%/70%"])];
    world.list(&Kind::Autoscaler, &targets("cpu: <unknown>/70%"));
    world.list(&Kind::Service, &[row("acme-front", &["ClusterIP"])]);
    assert_eq!(world.asks(), ["acme-nightly", "acme-web"], "a Service's cells say it all");
    assert_eq!(world.reads.progress(), (0, 2));
    let run = json!({ "lastScheduleTime": common::ago(60) });
    world.answer("acme-nightly", &object(&Kind::CronJob, "acme-nightly", 4, json!({}), run));
    let failing = json!({ "conditions": [
        { "type": "AbleToScale", "status": "False", "reason": "FailedGetScale", "message": "no" },
    ] });
    world.answer("acme-web", &object(&Kind::Autoscaler, "acme-web", 4, json!({}), failing));
    assert_eq!(world.reads.progress(), (2, 2));
    let news = world.news();
    assert_eq!(news["acme-nightly"], "Healthy: never succeeded yet");
    assert!(news["acme-web"].starts_with("Degraded"), "{news:?}");
    assert_eq!(world.asks_after(3_600), [""; 0]);

    world.list(&Kind::CronJob, &[row("acme-nightly", &["1", "61m"])]);
    // Its metrics are there again: nothing it said before counts any more.
    world.list(&Kind::Autoscaler, &targets("cpu: 40%/70%"));
    assert_eq!(world.asks(), ["acme-nightly"]);
    assert_eq!(world.news()["acme-web"], "Healthy: every target read (row)");
}

/// A list says how old everything is, so each is another one.
#[test]
fn time_that_goes_by_is_no_change() {
    let mut world = World::new([Kind::Deployment, Kind::CronJob]);
    let stalled = |age| row("acme-api", &["1/2", "2", "1", age]);
    let nightly = |active, run, age| row("acme-nightly", &[active, run, age]);
    world.list(&Kind::Deployment, &[stalled("9d")]);
    world.list(&Kind::CronJob, &[nightly("0", "3h", "9d")]);
    world.asks();
    world.answer("acme-api", &deployment("acme-api", 4, 1));
    let run = object(&Kind::CronJob, "acme-nightly", 4, json!({}), json!({}));
    world.answer("acme-nightly", &run);
    assert_eq!(world.news().len(), 2);
    let lists = |world: &mut World, after, cron| {
        world.at += seconds(after);
        world.list(&Kind::Deployment, &[stalled("10d")]);
        world.list(&Kind::CronJob, &[cron]);
        let is_new = world.news().contains_key("acme-nightly");
        let asked = world.asks();
        if asked.contains(&"acme-api".into()) {
            world.answer("acme-api", &deployment("acme-api", 4, 1));
        }
        (is_new, asked.contains(&"acme-nightly".into()))
    };
    // What the Deployment said itself stands, for its row says nothing newer.
    assert_eq!(lists(&mut world, 30, nightly("0", "3h", "10d")), (false, false));
    assert_eq!(lists(&mut world, 3_600, nightly("0", "4h", "10d")), (false, false));
    // It ran since then, and is over already.
    assert_eq!(lists(&mut world, 300, nightly("0", "30s", "10d")), (true, true));
    world.answer("acme-nightly", &run);
    world.news();
    assert_eq!(lists(&mut world, 300, nightly("0", "5m30s", "10d")), (false, false));
    // No time at all, and one that is no number.
    assert_eq!(lists(&mut world, 300, nightly("0", "<none>", "10d")), (false, false));
    assert_eq!(lists(&mut world, 300, nightly("0", "9999999999y", "10d")), (false, false));
    // The one it runs now.
    assert_eq!(lists(&mut world, 300, nightly("1", "10m", "10d")), (true, true));
}

/// The server's own columns became others, and the same cells say something else.
#[test]
fn a_list_that_is_laid_out_anew_is_read_anew() {
    let mut world = World::of(&[ready("acme-api")]);
    assert_eq!(world.news()["acme-api"], "Healthy: 2/2 ready (row)");
    let columns = &["Name", "Wanted", "Up-to-date", "Available", "Age"];
    let rows = laid_out(&Kind::Deployment, columns, &[ready("acme-api")]);
    world.reads.rows(&Kind::Deployment, &rows, world.now());
    assert_eq!(world.news()["acme-api"], "Unread: ");
    world.reads.rows(&Kind::Deployment, &rows, world.now());
    assert_eq!(world.reads.news(), News::default());
}

/// A row that isn't well says less than the object did.
#[test]
fn one_that_failed_or_is_paused_stays_so_whatever_its_cells_say() {
    let paused = object(&Kind::Deployment, "acme-api", 4, json!({ "paused": true }), json!({}));
    for (whole, said, again) in [(paused, "Suspended", None), (stalled(), "Degraded", Some(60))] {
        let mut world = World::of(&[row("acme-api", &["1/2", "2", "1"])]);
        world.asks();
        world.answer("acme-api", &whole);
        assert!(world.news()["acme-api"].starts_with(said));
        world.at += seconds(10);
        world.list(&Kind::Deployment, &[row("acme-api", &["0/2", "2", "0"])]);
        assert!(world.news()["acme-api"].starts_with(said));
        // But something moved: it is asked for sooner.
        world.asks();
        let wakes = world.reads.wakes(&world.minute, world.now());
        assert_eq!(wakes, again.map(|again| seconds(1_000 + again)));
    }
}

/// Where much goes on the rest is still read, one for one.
#[test]
fn what_is_not_over_and_the_rest_take_turns() {
    let mut world = World::new([]);
    world.list(&Kind::Deployment, &numbered(120, |name| row(name, &["1/2", "2", "1"])));
    let mut asked = Vec::new();
    let mut stores = Vec::new();
    for second in 0..600 {
        if second == 200 {
            stores = numbered(40, |name| row(&name.replace("svc", "store"), &["3/3"]));
            world.list(&Kind::StatefulSet, &stores);
        }
        for name in world.asks_after(1) {
            asked.push((second, name));
        }
        for name in world.open.keys().cloned().collect::<Vec<_>>() {
            let kind = if name.contains("store") { 403 } else { 200 };
            let whole = deployment(&name, 4, 1).to_string();
            world.hear(&name, answer(kind, whole.as_bytes()));
        }
    }
    let mut rest = asked.iter().filter(|(_, name)| name.contains("store"));
    assert_eq!(rest.clone().count(), stores.len());
    let (first, last) = (rest.clone().next().unwrap().0, rest.next_back().unwrap().0);
    let between = asked.iter().filter(|(at, _)| (first..=last).contains(at)).count();
    assert!((70..=90).contains(&between), "{between} from {first} to {last}");
}

#[test]
fn a_cluster_is_asked_for_sixty_a_minute_and_four_at_once() {
    let mut world = World::of(&numbered(100, ready));
    let first = world.asks();
    assert_eq!(first, ["acme-svc-000", "acme-svc-001", "acme-svc-002", "acme-svc-003"]);
    assert_eq!(world.well().len(), PER_MINUTE);
    assert_eq!(world.reads.wakes(&world.minute, world.now()), Some(world.at + seconds(60)));
    assert_eq!(world.asks_after(59), [""; 0]);
    assert_eq!(world.asks_after(1).len(), 4);
    assert_eq!(world.well().len(), 40);
    assert_eq!(world.reads.progress(), (100, 100));
    assert_eq!(world.reads.wakes(&world.minute, world.now()), None, "there is nothing to wait for");
}

/// Its places aren't free before it answered, so it never gets the next sixty on
/// top of these.
#[test]
fn a_server_that_is_slow_is_asked_for_less() {
    let mut world = World::of(&numbered(200, ready));
    let mut sent = Vec::new();
    for _ in 0..60 {
        sent.extend(world.asks().into_iter().map(|_| world.at));
        world.at += seconds(5);
        for name in world.open.keys().cloned().collect::<Vec<_>>() {
            world.answer(&name, &deployment(&name, 4, 2));
        }
    }
    let within =
        |at: Duration| sent.iter().filter(move |&&sent| sent >= at && sent < at + seconds(60));
    assert!(sent.iter().all(|&at| within(at).count() <= PER_MINUTE));
    assert!(sent.len() > 150, "{}", sent.len());
}

#[test]
fn the_minute_is_the_clusters_whoever_asks() {
    let mut world = World::of(&numbered(100, ready));
    world.asks();
    assert_eq!(world.well().len(), PER_MINUTE);
    // Hidden and shown again, and opened anew by somebody else.
    let now = world.now();
    world.reads.look(false, &mut world.minute, now);
    world.reads.look(true, &mut world.minute, now);
    assert_eq!(world.asks_after(10), [""; 0]);
    let minute = std::mem::take(&mut world.minute);
    let mut other = World::of(&numbered(100, ready));
    (other.minute, other.at) = (minute, world.at);
    assert_eq!(other.asks(), [""; 0]);
    assert_eq!(other.asks_after(50).len(), 4);
}

#[test]
fn nobody_looks_and_nothing_is_asked() {
    let mut world = World::of(&numbered(10, ready));
    assert_eq!(world.asks().len(), 4);
    let request = world.open["acme-svc-000"];
    let now = world.now();
    world.reads.look(false, &mut world.minute, now);
    assert_eq!((world.asks(), world.closed), (vec![], 4), "what was open is closed");
    assert_eq!(world.asks_after(600), [""; 0]);
    assert_eq!(world.reads.wakes(&world.minute, world.now()), None);
    // What it still says is passed over.
    let late = deployment("acme-svc-000", 4, 2).to_string();
    world.reads.heard(request, answer(200, late.as_bytes()), &mut world.minute, now);
    assert_eq!(world.reads.progress(), (0, 10));
    let now = world.now();
    world.reads.look(true, &mut world.minute, now);
    assert_eq!(world.asks().len(), 4);
}

/// The first of all kinds, not of the kind that was listed first.
#[test]
fn what_may_hide_a_problem_is_read_first() {
    let mut world = World::new([Kind::Deployment, Kind::StatefulSet, Kind::Rollout, Kind::CronJob]);
    let mut deployments = numbered(50, ready);
    // Its old pod serves: by its cells all is well.
    deployments.push(Row { changed: 1_200, ..ready("acme-stuck") });
    deployments.push(Row { changed: 2 * DAY, ..row("acme-stalled", &["1/2", "1", "1"]) });
    deployments.push(row("acme-nothing", &["0/0", "0", "0"]));
    world.list(&Kind::Deployment, &deployments);
    assert_eq!(world.asks(), [""; 0], "the other kinds may have what comes first");
    world.list(&Kind::StatefulSet, &[Row { changed: 60, ..row("acme-store", &["0/3"]) }]);
    world.list(&Kind::Rollout, &[Row { changed: 7_200, ..row("acme-canary", &["2", "2"]) }]);
    assert_eq!(world.asks_after(1), [""; 0]);
    world.list(&Kind::CronJob, &[Row { changed: 3 * DAY, ..row("acme-nightly", &["0"]) }]);
    let mut first = world.asks();
    world.hear("acme-store", answer(403, b""));
    first.extend(world.asks());
    let order = ["acme-store", "acme-stuck", "acme-canary", "acme-stalled", "acme-nightly"];
    assert_eq!(first, order, "the last changed first");
    world.hear("acme-stuck", answer(403, b""));
    assert_eq!(world.asks(), ["acme-nothing"], "then the rest, by their names where all is alike");
}

#[test]
fn a_list_that_never_comes_holds_nothing_up() {
    let mut world = World::new([Kind::Deployment, Kind::StatefulSet]);
    world.list(&Kind::Deployment, &[ready("acme-api")]);
    assert_eq!(world.asks(), [""; 0]);
    assert_eq!(world.reads.wakes(&world.minute, world.now()), Some(world.at + seconds(10)));
    assert_eq!(world.asks_after(10), ["acme-api"]);

    // That begins with the first list, and no later one makes it longer.
    let mut world = World::new([Kind::Deployment, Kind::StatefulSet, Kind::Rollout]);
    world.list(&Kind::Deployment, &[ready("acme-api")]);
    assert_eq!(world.asks_after(8), [""; 0]);
    world.list(&Kind::StatefulSet, &[]);
    assert_eq!(world.asks_after(2), ["acme-api"]);

    // No Service is ever asked for, so its list has nothing that would come first.
    let mut world = World::new([Kind::Deployment, Kind::Service]);
    world.list(&Kind::Deployment, &[ready("acme-api")]);
    assert_eq!(world.asks(), ["acme-api"]);

    // One that was refused isn't waited for at all.
    let mut world = World::new([Kind::Deployment, Kind::StatefulSet]);
    world.list(&Kind::Deployment, &[ready("acme-api")]);
    let now = world.now();
    world.reads.listed(&Kind::StatefulSet, now);
    assert_eq!(world.asks(), ["acme-api"]);
    // A change isn't kept waiting either.
    let mut world = World::new([Kind::Deployment, Kind::StatefulSet]);
    world.list(&Kind::Deployment, &[ready("acme-api")]);
    world.list(&Kind::Deployment, &[Row { generation: 5, ..ready("acme-api") }]);
    assert_eq!(world.asks(), ["acme-api"]);
}

#[test]
fn a_change_comes_before_all_then_what_is_not_well() {
    let mut before = numbered(4, |name| row(name, &["1/2", "2", "1"]));
    let mut world = World::of(&before);
    for name in world.asks() {
        world.answer(&name, &deployment(&name, 4, 1));
    }
    world.at += seconds(60);
    before.push(ready("acme-new"));
    before[2].generation = 5;
    world.list(&Kind::Deployment, &before);
    // One that was never read and isn't well comes from another kind's first list.
    let stores = [ready("acme-rest"), row("acme-store", &["0/3"])].map(|row| {
        let cell = if row.name == "acme-store" { "0/3" } else { "3/3" };
        Row { cells: vec![cell], ..row }
    });
    world.list(&Kind::StatefulSet, &stores);
    let mut order = world.asks();
    for name in order.clone() {
        world.hear(&name, answer(403, b""));
        order.extend(world.asks());
    }
    let expected = [
        "acme-new",
        "acme-svc-002",
        "acme-store",
        "acme-svc-000",
        "acme-rest",
        "acme-svc-001",
        "acme-svc-003",
    ];
    assert_eq!(order, expected);
}

#[test]
fn what_goes_on_and_was_not_asked_for_the_longest_is_the_first() {
    let of = |name| row(name, &["1/2", "2", "1"]);
    let mut world = World::of(&[of("acme-web")]);
    world.asks();
    world.answer("acme-web", &deployment("acme-web", 4, 1));
    world.at += seconds(5);
    world.list(&Kind::Deployment, &[of("acme-api"), of("acme-web")]);
    assert_eq!(world.asks(), ["acme-api"]);
    world.answer("acme-api", &deployment("acme-api", 4, 1));
    assert_eq!(world.asks_after(80), ["acme-web", "acme-api"]);
}

/// How long it goes on is counted from when it began, and that is anew once it is
/// changed or was otherwise in between.
#[test]
fn what_goes_on_anew_is_read_often_again() {
    let goes_on = |generation| deployment("acme-api", generation, 1);
    let mut world = World::of(&[ready("acme-api")]);
    world.asks();
    world.answer("acme-api", &goes_on(4));
    let again = |world: &mut World, with: &Value| {
        let now = world.now();
        let at = world.reads.wakes(&world.minute, now).unwrap();
        let after = (at - world.at).as_secs();
        world.at = at;
        assert_eq!(world.asks(), ["acme-api"]);
        world.answer("acme-api", with);
        after
    };
    let waits = [(); 5].map(|()| again(&mut world, &goes_on(4)));
    assert_eq!(waits, [60, 60, 120, 240, 300]);

    world.at += seconds(20);
    world.list(&Kind::Deployment, &[Row { generation: 5, ..ready("acme-api") }]);
    assert_eq!(world.asks(), ["acme-api"]);
    world.answer("acme-api", &goes_on(5));
    let waits = [(); 5].map(|()| again(&mut world, &goes_on(5)));
    assert_eq!(waits, [60, 60, 120, 240, 300]);

    let mut failed = stalled();
    failed["metadata"]["generation"] = json!(5);
    failed["status"]["observedGeneration"] = json!(5);
    assert_eq!(again(&mut world, &failed), 300);
    assert_eq!((again(&mut world, &goes_on(5)), again(&mut world, &goes_on(5))), (300, 60));
}

/// Neither moves its generation when it ends.
#[test]
fn what_is_not_over_is_read_again_and_more_seldom() {
    let mut world = World::of(&[ready("acme-api")]);
    let mut asked = Vec::new();
    for _ in 0..1_800 {
        if !world.asks_after(1).is_empty() {
            asked.push((world.at - seconds(1_000)).as_secs());
            world.answer("acme-api", &deployment("acme-api", 4, 1));
        }
    }
    assert_eq!(asked, [1, 61, 121, 241, 481, 781, 1_081, 1_381, 1_681]);

    let paused = object(&Kind::Deployment, "acme-api", 4, json!({ "paused": true }), json!({}));
    for (whole, again) in [(stalled(), Some(300)), (paused, None)] {
        let mut world = World::of(&[ready("acme-api")]);
        world.asks();
        world.answer("acme-api", &whole);
        world.asks();
        let wakes = world.reads.wakes(&world.minute, world.now()).map(|at| at - world.at);
        assert_eq!(wakes, again.map(seconds));
    }
}

/// Its row says that something moved and never what, and no generation moves when
/// a person lets it go on, or when its pods begin to fail.
#[test]
fn a_rollout_is_read_again_after_its_row_moved() {
    let of = |available| [row("acme-canary", &["4", available])];
    let mut world = World::new([Kind::Rollout]);
    world.list(&Kind::Rollout, &of("4"));
    world.asks();
    world.answer("acme-canary", &rollout("acme-canary", "Healthy"));
    assert_eq!(world.asks_after(3_600), [""; 0]);
    world.list(&Kind::Rollout, &of("1"));
    assert_eq!(world.asks(), ["acme-canary"]);
    world.answer("acme-canary", &rollout("acme-canary", "Degraded"));
    // Once a minute at most, however often it moves.
    for (after, asked) in [(20, 0), (20, 0), (20, 1)] {
        world.list(
            &Kind::Rollout,
            &of(if after == 20 && world.at.as_secs() % 40 == 0 { "2" } else { "3" }),
        );
        assert_eq!(world.asks_after(after).len(), asked, "{:?}", world.at);
    }
    world.answer("acme-canary", &rollout("acme-canary", "Paused"));
    assert_eq!(world.news()["acme-canary"], "Suspended: rollout paused");
    assert_eq!(world.asks_after(299), [""; 0]);
    assert_eq!(world.asks_after(1), ["acme-canary"]);
}

#[test]
fn what_it_said_itself_stands_for_as_long_as_it_holds() {
    let mut world = World::of(&[row("acme-api", &["1/1", "1", "1"])]);
    assert_eq!(world.news()["acme-api"], "Healthy: 1/1 ready (row)");
    world.asks();
    // The new pod never started, and the old one serves.
    let stuck = json!({
        "observedGeneration": 4, "replicas": 2, "updatedReplicas": 1, "availableReplicas": 1,
    });
    world.answer("acme-api", &object(&Kind::Deployment, "acme-api", 4, json!({}), stuck));
    assert_eq!(world.news()["acme-api"], "Progressing: 1 old replica pending termination");
    assert_eq!(world.reads.news(), News::default(), "it is said once");

    // Its pod isn't ready any more: the row says how far, and since when.
    world.at += seconds(30);
    world.list(&Kind::Deployment, &[row("acme-api", &["0/1", "1", "0"])]);
    let changed = world.reads.news().changed.remove(0);
    let finding = changed.finding.unwrap();
    assert_eq!((finding.health, &*finding.why), (Some(Health::Progressing), "0/1 available"));
    let since = finding.since.unwrap();
    assert_eq!((since.at, since.by), (NOW + 30_000, Told::FirstRead));
    // It stays that moment while it isn't ready, whatever else its row says.
    world.at += seconds(30);
    world.list(&Kind::Deployment, &[row("acme-api", &["0/2", "1", "0"])]);
    let finding = world.reads.news().changed.remove(0).finding.unwrap();
    assert_eq!((&*finding.why, finding.since), ("1/2 updated", Some(since)));

    // All is ready again by its cells, which is no more than they said before.
    world.list(&Kind::Deployment, &[row("acme-api", &["1/1", "1", "1"])]);
    assert_eq!(world.news()["acme-api"], "Progressing: 1 old replica pending termination");
    let now = world.now();
    let well = json!({
        "observedGeneration": 4, "replicas": 1, "updatedReplicas": 1, "availableReplicas": 1,
    });
    let well = object(&Kind::Deployment, "acme-api", 4, json!({}), well).to_string();
    // Its own page asked for it.
    world.reads.read(Workload::read(well.as_bytes()).unwrap().unwrap(), now);
    assert_eq!(world.news()["acme-api"], "Healthy: 1/1 available");
    world.list(&Kind::Deployment, &[Row { generation: 5, ..row("acme-api", &["1/1", "1", "1"]) }]);
    assert_eq!(world.news()["acme-api"], "Healthy: 1/1 ready (row)", "that was another one");
    world.list(&Kind::Deployment, &[]);
    assert_eq!(world.news()["acme-api"], "gone");
}

/// Of the two the newer one says how it is, and its row was there before.
#[test]
fn an_object_that_was_read_after_its_row_says_more() {
    let mut world = World::of(&[row("acme-api", &["1/2", "2", "1"])]);
    assert_eq!(world.asks_after(5), ["acme-api"]);
    world.answer("acme-api", &deployment("acme-api", 4, 2));
    assert_eq!(world.news()["acme-api"], "Healthy: 2/2 available");
}

/// What it said is of the moment it was asked for, not of the answer's.
#[test]
fn a_row_that_moves_while_its_object_is_read_is_newer() {
    let mut world = World::of(&[ready("acme-api")]);
    world.asks();
    world.at += seconds(5);
    world.list(&Kind::Deployment, &[row("acme-api", &["0/2", "2", "0"])]);
    world.at += seconds(5);
    world.answer("acme-api", &deployment("acme-api", 4, 2));
    assert_eq!(world.news()["acme-api"], "Progressing: 0/2 available (row)");
}

#[test]
fn an_object_made_anew_has_only_its_name_from_the_one_before() {
    let mut world = World::of(&[row("acme-api", &["1/2", "2", "1"])]);
    world.asks();
    world.answer("acme-api", &deployment("acme-api", 4, 2));
    world.asks_after(60);
    let anew = Row { generation: 1, created: 0, ..row("acme-api", &["0/2", "2", "0"]) };
    world.list(&Kind::Deployment, &[anew]);
    let finding = world.reads.news().changed.remove(0).finding.unwrap();
    assert_eq!((&*finding.why, finding.is_from_row), ("0/2 available", true));
    assert_eq!(finding.since.unwrap().at, NOW + 60_000);
    assert_eq!(world.asks(), ["acme-api"]);

    // It came while somebody looks, so it is before all that was there.
    let mut world = World::of(&[ready("acme-api")]);
    world.asks();
    world.answer("acme-api", &deployment("acme-api", 4, 2));
    world.at += seconds(60);
    let anew = Row { generation: 1, created: 0, ..ready("acme-api") };
    world.list(&Kind::Deployment, &[anew]);
    world.list(&Kind::StatefulSet, &[row("acme-store", &["0/3"])]);
    assert_eq!(world.asks(), ["acme-api", "acme-store"]);
}

#[test]
fn what_may_not_be_read_is_not_asked_for_again_and_again() {
    let whole = |name| deployment(name, 4, 2).to_string().into_bytes();
    let mut long = whole("acme-api");
    long.resize(4 * 1024 * 1024 + 1, b' ');
    let answers: [(u16, Vec<u8>); 6] = [
        (403, b"{}".to_vec()),
        (404, b"{}".to_vec()),
        (200, b"{".to_vec()),
        (200, b"{}".to_vec()),
        (200, whole("acme-other")),
        (200, long),
    ];
    for (code, body) in answers {
        let mut world = World::of(&[ready("acme-api")]);
        world.asks();
        world.news();
        world.hear("acme-api", answer(code, &body));
        assert_eq!(world.news(), BTreeMap::new(), "its row is what there is");
        assert_eq!(world.reads.progress(), (1, 1), "nobody waits for it");
        world.list(&Kind::Deployment, &[row("acme-api", &["1/2", "2", "1"])]);
        world.reads.retry(Occasion::Front);
        assert_eq!(world.asks_after(3_600), [""; 0], "{code}");
        world.list(&Kind::Deployment, &[Row { generation: 5, ..ready("acme-api") }]);
        assert_eq!(world.asks(), ["acme-api"]);
        world.hear("acme-api", answer(code, &body));
        world.reads.retry(Occasion::Press);
        assert_eq!(world.asks_after(15), ["acme-api"]);
    }

    // There is a way to the server again, which doesn't make it allowed.
    let mut world = World::of(&numbered(2, ready));
    world.asks();
    world.hear("acme-svc-000", answer(403, b"{}"));
    world.hear("acme-svc-001", Heard::Broke("connection refused"));
    world.reads.retry(Occasion::Network);
    assert_eq!(world.asks_after(20), ["acme-svc-001"]);

    // Its own page was let read it, so it may be read.
    let whole = deployment("acme-svc-000", 4, 1).to_string();
    let object = Workload::read(whole.as_bytes()).unwrap().unwrap();
    world.reads.read(object, world.now());
    world.answer("acme-svc-001", &deployment("acme-svc-001", 4, 2));
    assert_eq!(world.asks_after(60), ["acme-svc-000"]);
}

/// The app's own page asks beside this, and takes what was read just now.
#[test]
fn a_page_and_the_list_of_apps_read_for_each_other() {
    let mut world = World::of(&[ready("acme-api")]);
    let key = |world: &mut World| world.reads.news().changed.remove(0).key;
    let api = key(&mut world);
    assert!(world.reads.fresh(&api, world.now()).is_none(), "nobody read it");
    world.asks();
    let page_asked = world.now();
    world.at += seconds(5);
    world.answer("acme-api", &deployment("acme-api", 4, 2));
    let generation = |world: &World| world.reads.fresh(&api, world.now())?.generation;
    assert_eq!(generation(&world), Some(4));
    world.at += seconds(9);
    assert_eq!(generation(&world), Some(4), "it goes by when it was asked for");
    world.at += seconds(1);
    assert_eq!(generation(&world), None);

    // What the page asked for at that moment too comes only now, and says no more.
    let read = |object: Value| Workload::read(object.to_string().as_bytes()).unwrap().unwrap();
    let now = world.now();
    world.reads.read(read(deployment("acme-api", 4, 2)), now);
    assert_eq!(generation(&world), Some(4));
    world.reads.read(read(deployment("acme-api", 4, 1)), page_asked);
    assert_eq!(world.news()["acme-api"], "Healthy: 2/2 available");
    // It is another one since then, or another state of it.
    world.list(&Kind::Deployment, &[Row { generation: 5, ..ready("acme-api") }]);
    assert_eq!(generation(&world), None);
    let other = MemberKey { name: "acme-web".into(), ..api };
    assert!(world.reads.fresh(&other, now).is_none());
}

#[test]
fn one_that_was_asked_for_in_vain_waits_whatever_its_row_does() {
    let mut world = World::of(&[ready("acme-api")]);
    world.asks();
    world.hear("acme-api", answer(503, b""));
    world.at += seconds(20);
    world.list(&Kind::Deployment, &[row("acme-api", &["1/2", "2", "1"])]);
    assert_eq!(world.asks_after(39), [""; 0]);
    assert_eq!(world.asks_after(1), ["acme-api"]);
}

#[test]
fn a_server_that_is_busy_is_left_alone() {
    let mut world = World::of(&numbered(10, ready));
    let first = world.asks();
    let busy = Heard::Answer { code: 429, retry_after: Some("30"), body: b"" };
    world.hear(&first[0], busy);
    assert_eq!(world.asks_after(29), [""; 0]);
    // It said how long, and looking at the window tells it nothing new.
    world.reads.retry(Occasion::Front);
    assert_eq!(world.asks(), [""; 0]);
    assert_eq!(world.asks_after(1), ["acme-svc-004"], "another one: that one waits longer");
    world.reads.retry(Occasion::Press);
    world.hear("acme-svc-004", busy);
    world.reads.retry(Occasion::Press);
    assert_eq!(world.asks(), ["acme-svc-000"]);

    // Each time longer, up to a minute; an answer ends that.
    let mut world = World::of(&numbered(30, ready));
    let mut waits = Vec::new();
    for _ in 0..7 {
        let asked = world.asks();
        for name in &asked[1..] {
            world.answer(name, &deployment(name, 4, 2));
        }
        world.hear(&asked[0], Heard::Broke("connection refused"));
        waits.push((world.reads.wakes(&world.minute, world.now()).unwrap() - world.at).as_secs());
        world.at += seconds(60);
        if waits.len() < 6 {
            // Nothing but failures from here on.
            for name in world.asks() {
                world.hear(&name, Heard::Broke("connection refused"));
            }
            world.at += seconds(60);
        }
    }
    assert_eq!(waits[0], 5);
    assert!(waits.iter().all(|wait| (5..=60).contains(wait)), "{waits:?}");

    // The others are still open.
    let mut world = World::of(&numbered(30, ready));
    let mut asked = world.asks();
    let mut waits = Vec::new();
    while waits.len() < 4 {
        world.hear(&asked[0], Heard::Broke("connection refused"));
        let at = world.reads.wakes(&world.minute, world.now()).unwrap();
        waits.push((at - world.at).as_secs());
        world.at = at;
        asked = world.asks();
        assert_eq!(asked.len(), 1);
    }
    assert_eq!(waits, [5, 10, 20, 40]);
}

#[test]
fn a_way_that_is_there_again_is_used_at_once() {
    let mut world = World::of(&[ready("acme-api")]);
    world.asks();
    world.hear("acme-api", Heard::Broke("connection refused"));
    assert_eq!(world.asks_after(16), [""; 0], "it was asked for in vain a moment ago");
    world.reads.retry(Occasion::Network);
    assert_eq!(world.asks(), ["acme-api"]);
}

#[test]
fn a_sign_in_that_is_needed_stops_all_until_a_press() {
    let mut world = World::of(&numbered(10, ready));
    world.asks();
    world.hear("acme-svc-000", Heard::Stopped("sign in"));
    assert!(world.reads.is_stopped());
    assert_eq!(world.asks_after(80), [""; 0]);
    world.reads.retry(Occasion::Front);
    assert_eq!(world.asks(), [""; 0]);
    world.reads.retry(Occasion::Press);
    assert_eq!(world.asks().len(), 1, "three are still open");
    // The server doesn't know who asks: the same.
    world.hear("acme-svc-001", answer(401, b""));
    assert!(world.reads.is_stopped());
    // Nor does a way that is there again sign anybody in.
    world.hear("acme-svc-002", Heard::Broke("connection refused"));
    world.reads.retry(Occasion::Network);
    assert!(world.reads.is_stopped());
}

#[test]
fn a_request_nothing_is_heard_of_is_given_up() {
    let mut world = World::of(&[ready("acme-api")]);
    world.asks();
    assert_eq!(world.reads.wakes(&world.minute, world.now()), Some(world.at + seconds(90)));
    assert_eq!(world.asks_after(89), [""; 0]);
    assert_eq!((world.asks_after(1), world.closed), (vec![], 1));
    assert_eq!(world.asks_after(60), ["acme-api"]);
    // Its place was free a minute after it was given up, no sooner.
    world.answer("acme-api", &deployment("acme-api", 4, 2));
}

/// Only an object's own mark says that it is Argo CD's.
#[test]
fn only_what_an_app_has_is_asked_for() {
    let foreign = format!("acme-api:apps/Deployment:shop/{}", "acme-other");
    let mut world = World::of(&[
        ready("acme-api"),
        Row { mark: Some(foreign), ..ready("acme-copy") },
        Row { mark: Some("garbled".into()), ..ready("acme-garbled") },
        Row { mark: Some("acme-up:apps/Deployment:shop/..".into()), ..ready("..") },
    ]);
    assert_eq!(world.asks(), ["acme-api"]);
    assert_eq!(world.reads.progress(), (0, 1));
    let told = world.reads.news().changed;
    assert_eq!(told.len(), 4, "the others are counted");

    // An app's by its label, but a path would be another one with such a name.
    let labelled = |namespace: &str, name: &str| {
        json!({ "cells": [name, "2/2"], "object": { "metadata": {
            "name": name, "namespace": namespace,
            "labels": { "argocd.argoproj.io/instance": "acme-web" },
        } } })
    };
    let table = json!({
        "kind": "Table", "columnDefinitions": [{ "name": "Name" }, { "name": "Ready" }],
        "rows": [labelled("shop", ".."), labelled("..", "acme-up"), labelled("shop", "acme-web")],
    });
    let (listed, _) = list(&Kind::Deployment);
    let reader = Reader::new(&listed, None).keeping(Some(Marked::keep));
    let mut rows = Rows::new(listed.clone());
    rows.list(None, reader.read(table.to_string().as_bytes(), None).unwrap(), NOW);
    let mut world = World::new([]);
    world.reads.rows(&Kind::Deployment, &rows, world.now());
    assert_eq!(world.asks(), ["acme-web"]);

    // Beside Applications: those that have none.
    let mut world = World::of(&numbered(10, ready));
    let app = |name: &str| AppKey { installation: None, app: Instance::of(name).unwrap() };
    world.reads.only(Some(BTreeSet::from([app("acme-svc-007")])));
    assert_eq!(world.asks(), ["acme-svc-007"]);
    assert_eq!(world.reads.progress(), (0, 1));
    world.reads.only(Some(BTreeSet::new()));
    world.hear("acme-svc-007", answer(500, b""));
    assert_eq!(world.asks_after(600), [""; 0]);
    world.reads.only(None);
    assert_eq!(world.asks().len(), 4);
}

#[test]
fn a_request_names_one_object_by_its_path() {
    let mut reads = Reads::new([]);
    let mut minute = Minute::default();
    let now = Now { since: seconds(1), clock: NOW };
    reads.rows(&Kind::StatefulSet, &rows(&Kind::StatefulSet, &[row("acme-store", &["0/3"])]), now);
    let Some(Step::Ask { ask, .. }) = reads.next(&mut minute, now) else { panic!("nothing asked") };
    assert_eq!(ask.path, "/apis/apps/v1/namespaces/shop/statefulsets/acme-store");
}

#[test]
fn what_nothing_marks_is_no_news() {
    let plain = |cells: &[&'static str]| {
        // A mark of nothing at all: no annotation of that name has an empty value.
        let mut rows = rows(&Kind::Deployment, &[]);
        let answer = json!({
            "kind": "Table",
            "columnDefinitions": [{ "name": "Name" }, { "name": "Ready" }],
            "rows": [{ "cells": ["acme-api", cells[0]], "object": { "metadata": {
                "name": "acme-api", "namespace": "shop",
            } } }],
        });
        let reader = Reader::new(rows.kind(), None).keeping(Some(Marked::keep));
        rows.list(None, reader.read(answer.to_string().as_bytes(), None).unwrap(), NOW);
        rows
    };
    let mut world = World::new([]);
    for rows in [plain(&["2/2"]), plain(&["1/2"])] {
        world.reads.rows(&Kind::Deployment, &rows, world.now());
        assert_eq!(world.reads.news(), News::default());
    }
    // It is marked, and then it isn't any more.
    world.list(&Kind::Deployment, &[ready("acme-api")]);
    assert_eq!(world.reads.news().changed.len(), 1);
    world.reads.rows(&Kind::Deployment, &plain(&["2/2"]), world.now());
    assert_eq!(world.reads.news().gone.len(), 1);
    world.reads.rows(&Kind::Deployment, &rows(&Kind::Deployment, &[]), world.now());
    assert_eq!(world.reads.news(), News::default());
}

/// What may happen to a cluster's objects, and to the requests for them.
#[derive(Clone, Debug)]
enum Happens {
    Row(usize, &'static str, bool),
    Gone(usize),
    Waits(u16),
    Heard(usize, u8),
    Looks(bool),
    Retry,
}

fn happens() -> impl Strategy<Value = Happens> {
    let cells = prop::sample::select(vec!["2/2", "1/2", "0/0"]);
    prop_oneof![
        3 => (0..90_usize, cells, any::<bool>()).prop_map(|(at, cell, moves)| Happens::Row(at, cell, moves)),
        1 => (0..90_usize).prop_map(Happens::Gone),
        3 => (0..40_u16).prop_map(Happens::Waits),
        6 => (0..4_usize, 0..10_u8).prop_map(|(at, how)| Happens::Heard(at, how)),
        1 => prop::bool::weighted(0.8).prop_map(Happens::Looks),
        1 => Just(Happens::Retry),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// Whatever happens: never more than four at once, sixty a minute and the same
    /// one twice in fifteen seconds; it never goes round with nothing to do; and
    /// in the end all is read and the apps are as if they were made of that alone.
    #[test]
    fn a_cluster_is_never_asked_for_too_much_and_all_is_read(
        what in prop::collection::vec(happens(), 1..200),
    ) {
        let mut rows: BTreeMap<usize, Row> = numbered(80, ready).into_iter().enumerate().collect();
        let all = |rows: &BTreeMap<usize, Row>| rows.values().cloned().collect::<Vec<_>>();
        let mut world = World::of(&all(&rows));
        let mut apps = Apps::default();
        let mut sent: Vec<(Duration, String)> = Vec::new();
        let finish = [Happens::Looks(true), Happens::Retry];
        for what in what.into_iter().chain(finish) {
            match what {
                Happens::Row(at, cell, moves) => {
                    let name = format!("acme-svc-{at:03}");
                    let row = rows.entry(at).or_insert_with(|| ready(&name));
                    row.cells[0] = cell;
                    row.generation += i64::from(moves);
                    world.list(&Kind::Deployment, &all(&rows));
                }
                Happens::Gone(at) => {
                    rows.remove(&at);
                    world.list(&Kind::Deployment, &all(&rows));
                }
                Happens::Waits(count) => world.at += seconds(count.into()),
                Happens::Heard(at, how) => {
                    let Some(name) = world.open.keys().nth(at).cloned() else { continue };
                    let generation = rows.values().find(|row| row.name == name).map_or(1, |row| row.generation);
                    let whole = deployment(&name, generation, 2).to_string();
                    world.hear(&name, match how {
                        0 => answer(503, b""),
                        1 => answer(403, b""),
                        2 => Heard::Broke("gone"),
                        3 => Heard::Stopped("sign in"),
                        _ => answer(200, whole.as_bytes()),
                    });
                }
                Happens::Looks(is_looked_at) => {
                    let now = world.now();
                    world.reads.look(is_looked_at, &mut world.minute, now);
                }
                Happens::Retry => world.reads.retry(Occasion::Press),
            }
            sent.extend(world.asks().into_iter().map(|name| (world.at, name)));
            prop_assert!(world.open.len() <= 4);
            let News { changed, gone } = world.reads.news();
            apps.merge(changed, &gone);
        }
        // The server answers all from here on.
        for _ in 0..2_000 {
            let whole = |name: &str| {
                let row = rows.values().find(|row| row.name == name);
                deployment(name, row.map_or(1, |row| row.generation), 2)
            };
            for name in world.open.keys().cloned().collect::<Vec<_>>() {
                world.answer(&name, &whole(&name));
            }
            sent.extend(world.asks().into_iter().map(|name| (world.at, name)));
            if world.open.is_empty() {
                match world.reads.wakes(&world.minute, world.now()) {
                    Some(at) => world.at = at,
                    None => break,
                }
                sent.extend(world.asks().into_iter().map(|name| (world.at, name)));
            }
        }
        prop_assert_eq!(world.reads.progress(), (rows.len(), rows.len()));
        for (at, (first, name)) in sent.iter().enumerate() {
            let later = &sent[at..];
            prop_assert!(later.iter().filter(|(at, _)| *at < *first + seconds(60)).count() <= PER_MINUTE);
            let again = later[1..].iter().find(|(_, other)| other == name);
            prop_assert!(again.is_none_or(|(at, _)| *at >= *first + seconds(15)), "{name}");
        }
        let News { changed, gone } = world.reads.news();
        apps.merge(changed, &gone);
        prop_assert_eq!(apps.iter().count(), rows.len());
        for row in rows.values() {
            let app = AppKey { installation: None, app: Instance::of(&row.name).unwrap() };
            let app = apps.get(&app).unwrap();
            // What isn't ready since it was read is said by its row.
            let expected = if row.cells[0] == "1/2" { app.health.health } else { Health::Healthy };
            prop_assert_eq!(app.health.health, expected);
        }
    }
}
