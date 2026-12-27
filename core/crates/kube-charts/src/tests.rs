use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::Duration;

use overterm_chart::{Level, Role, Zone};
use overterm_kube_metrics::objects::{Container, Room, Share};
use overterm_kube_metrics::ring::{Kept, Key, Point, Ring};
use overterm_kube_metrics::usage::Usage;
use overterm_kube_prometheus::answer::Series;
use overterm_kube_prometheus::overview::Source;
use overterm_kube_prometheus::page::{Query, Topic};
use overterm_kube_prometheus::query::PART;
use overterm_kube_prometheus::reads::Reading;
use overterm_kube_prometheus::span::Span;
use overterm_kube_rows::wire::Now;
use proptest::prelude::*;

use super::*;

/// 2027-01-15T08:00:00Z.
pub(crate) const END: i64 = 1_800_000_000;
pub(crate) const HOUR: Span = Span { start: END - 3_600, end: END, step: 30 };

/// A line of an answer: its labels, and its values up to the end, 30 seconds apart.
pub(crate) fn line(labels: &[(&str, &str)], values: &[f64]) -> Series {
    let labels = labels.iter().map(|(name, value)| ((*name).into(), (*value).into())).collect();
    let at = |place: usize| (END - 30 * (values.len() - 1 - place) as i64) * 1_000;
    Series { labels, points: values.iter().enumerate().map(|(i, value)| (at(i), *value)).collect() }
}

pub(crate) fn reading(answers: &[(&'static str, Vec<Series>)]) -> Reading {
    let mut reading = Reading { span: Some(HOUR), ..Reading::default() };
    for (id, series) in answers {
        reading.answers.insert((*id).into(), Arc::new(series.clone()));
        let (id, text) = ((*id).into(), String::new());
        reading.plan.queries.push(Query { id, topic: Topic::Cpu, text, is_instant: false });
    }
    reading.plan.source = Some(Source::Containers);
    reading
}

pub(crate) fn texts(panel: &Panel) -> Vec<(&str, bool)> {
    panel.chips.iter().map(|chip| (&*chip.text, chip.is_alert)).collect()
}

pub(crate) fn ids(panel: &Panel) -> Vec<&str> {
    panel.chart.series.iter().map(|series| &*series.id).collect()
}

pub(crate) fn now() -> Now {
    Now { since: Duration::from_secs(10_000), clock: END * 1_000 }
}

fn room(cpu: f64, memory: f64) -> Room {
    let usage = Some(Usage { cpu, memory });
    Room { allocatable: usage, capacity: usage.map(|it| it + it) }
}

#[test]
fn a_cluster_is_held_against_what_it_has() {
    let of = |name, value| line(&[(PART, name)], &[value, value]);
    let mut reading = reading(&[
        ("cpu", vec![of("usage", 3.0), of("requests", 9.0), of("allocatable", 8.0)]),
        ("memory", vec![of("allocatable", 8.0), of("requests", 4.0), of("limits", 8.0)]),
    ]);
    let why = "over 24h would read about 29M samples";
    reading.plan.refused.insert(Topic::Memory, why.into());
    let [cpu, memory] = overview::cluster(&reading, Some(END - 1_800), Zone::UTC);
    assert_eq!(cpu.headline.as_deref(), Some("3000m now"));
    assert_eq!(texts(&cpu), [("requests 113% of allocatable · overcommitted", true)]);
    assert_eq!(ids(&cpu), ["cpu", "requests", "allocatable"]);
    assert_eq!(cpu.chart.series[2].role, Role::Level(Level::Usable));
    assert_eq!(cpu.from.to_string(), "Prometheus, cAdvisor");
    // What came before Prometheus kept anything isn't nought.
    let band = &cpu.chart.bands[0];
    assert_eq!(band.title, "Prometheus keeps data from Jan 15");
    assert_eq!(
        (band.window.start, band.window.end),
        ((END - 3_600) * 1_000, (END - 1_800) * 1_000)
    );
    // What it uses wasn't asked for, and the rest is shown all the same.
    assert_eq!((memory.headline.as_deref(), memory.why.as_deref()), (None, Some(why)));
    assert_eq!(
        texts(&memory),
        [("requests 50% of allocatable", false), ("limits 100% of allocatable", false)]
    );
    assert!(memory.chart.is_empty());
}

#[test]
fn the_largest_namespaces_and_all_others_are_the_whole() {
    let each = |name, values: &[f64]| line(&[(PART, "each"), ("namespace", name)], values);
    let total = line(&[(PART, "total")], &[5.0, 6.0, 7.0]);
    let mut all = reading(&[(
        "cpu",
        vec![each("shop", &[4.0]), total.clone(), each("other", &[1.0, 1.0, 1.0])],
    )]);
    all.ranking.names.insert(Topic::Cpu, vec!["shop".into(), "gone".into(), "other".into()]);
    let panel = overview::namespaces(&all, None, Zone::UTC).unwrap();
    // A namespace may be called as the rest is.
    assert_eq!(ids(&panel), ["namespace/shop", "namespace/other", "other"]);
    let others: Vec<_> = panel.chart.series[2].points().map(|(_, value)| *value).collect();
    assert_eq!(others, [4.0, 5.0, 2.0]);
    assert_eq!(panel.headline.as_deref(), Some("7000m now"));
    assert_eq!(texts(&panel), [("most: shop 4000m", false)]);
    let sum: f64 = panel.chart.series.iter().filter_map(|series| series.last()).sum();
    assert_eq!(sum, 7.0);

    // The two were read a moment apart: less than nothing isn't left.
    all.answers.insert("cpu".into(), Arc::new(vec![total.clone(), each("shop", &[9.0, 9.0, 9.0])]));
    let panel = overview::namespaces(&all, None, Zone::UTC).unwrap();
    assert_eq!(ids(&panel), ["namespace/shop"]);
    all.answers.insert("cpu".into(), Arc::new(vec![total.clone(), each("shop", &[9.0, 1.0, 1.0])]));
    let panel = overview::namespaces(&all, None, Zone::UTC).unwrap();
    let others: Vec<_> = panel.chart.series[1].points().map(|(_, value)| *value).collect();
    assert_eq!(others, [0.0, 5.0, 6.0]);
    // It isn't known yet which are the largest.
    let panel = overview::namespaces(&reading(&[("cpu", vec![total])]), None, Zone::UTC).unwrap();
    assert_eq!(panel.chart.series[0].name, "all namespaces");
    assert_eq!(overview::namespaces(&reading(&[]), None, Zone::UTC), None);
}

#[test]
fn only_the_hottest_nodes_have_a_row() {
    let of = |name: &str, part, value| {
        // Where cAdvisor's series don't name the node they name where it is scraped.
        let label = if name == "n-07" { "instance" } else { "node" };
        line(&[(PART, part), (label, name)], &[value])
    };
    let names: Vec<_> = (0..60).map(|at| format!("n-{at:02}")).collect();
    let used = names.iter().enumerate().map(|(at, name)| of(name, "usage", at as f64 / 30.0));
    let has = names.iter().map(|name| of(name, "allocatable", 2.0));
    let rooms =
        HashMap::from([("n-07".to_owned(), room(1.0, 1.0)), ("x".to_owned(), room(1.0, 1.0))]);
    let reading = reading(&[
        ("cpu", used.chain(has).collect()),
        // Prometheus doesn't say how much memory it has, and the node does.
        ("memory", vec![of("n-07", "usage", 2.0), of("n-08", "usage", 2.0)]),
    ]);
    let nodes = overview::nodes(&reading, &rooms);
    assert_eq!((nodes.nodes.len(), nodes.more), (50, 10));
    assert_eq!((&*nodes.nodes[0].name, &*nodes.nodes[1].name), ("n-07", "n-11"));
    let part = |strip: &Option<strip::Strip>| strip.as_ref().and_then(|strip| strip.now());
    assert_eq!(part(&nodes.nodes[0].memory), Some(2.0));
    assert_eq!(nodes.nodes[1].memory, None);
    assert_eq!(part(&nodes.nodes[49].cpu), Some(59.0 / 60.0));
}

#[test]
fn a_cluster_is_sampled_with_its_gaps() {
    let mut ring = Ring::default();
    let clock = END * 1_000;
    let mut take = |key: &Key, kept, ago: i64, cpu| {
        let point = Point { at: clock - ago * 1_000, usage: Usage { cpu, memory: 5.0 } };
        ring.take(key, kept, point, Duration::from_secs(30), now());
    };
    let node = Key::Node("a".into());
    for (ago, cpu) in [(500, 1.0), (470, 2.0), (90, 3.0), (60, 3.8)] {
        take(&Key::Cluster, Kept::List, ago, cpu);
        take(&node, Kept::List, ago, cpu);
    }
    let mut rooms =
        HashMap::from([("a".to_owned(), room(3.0, 9.0)), ("b".to_owned(), room(1.0, 1.0))]);
    let [cpu, memory] = overview::cluster_sampled(&ring, &rooms, now());
    assert_eq!(cpu.chart.series[0].runs.len(), 2);
    assert_eq!((cpu.chart.step, cpu.from), (30_000, From::Samples(30)));
    assert_eq!(cpu.chart.window.start, clock - 600_000);
    assert_eq!(ids(&cpu), ["cpu", "allocatable", "capacity"]);
    let need = ("requests need Prometheus (kube-state-metrics)", false);
    assert_eq!(texts(&cpu), [("95% of allocatable", true), need]);
    assert_eq!(texts(&memory), [("50% of allocatable", false), need]);
    let nodes = overview::nodes_sampled(&ring, &rooms);
    // One of which nothing was seen has no row.
    assert_eq!(nodes.nodes.len(), 1);
    let strip = nodes.nodes[0].cpu.as_ref().unwrap();
    assert_eq!((strip.end, strip.filled()), (clock - 60_000, 6));
    // Without what one of them has, the sum would be too small.
    rooms.insert("c".into(), Room::default());
    let [cpu, _] = overview::cluster_sampled(&ring, &rooms, now());
    assert_eq!((ids(&cpu), texts(&cpu)), (vec!["cpu"], vec![need]));
    let [none, _] = overview::cluster_sampled(&Ring::default(), &HashMap::new(), now());
    assert!(none.chart.is_empty() && none.headline.is_none());
}

#[test]
fn a_volume_says_when_it_is_full() {
    let part = |name, value| line(&[(PART, name)], &[value]);
    let giga = 1_073_741_824.0;
    let of = |used, size, fills| {
        let filled = vec![part("used", used), part("capacity", size)];
        let fills = vec![part("free", size - used), part("fills", fills)];
        volume::filled(
            &reading(&[("filled", filled), ("fills", fills)]),
            "shop/data",
            None,
            Zone::UTC,
        )
    };
    let panel = of(8.0 * giga, 10.0 * giga, 2.0 * giga / 600.0);
    assert_eq!(panel.headline.as_deref(), Some("8.0Gi of 10Gi · 80%"));
    assert_eq!(texts(&panel), [("full in ~10 min", true)]);
    assert_eq!(ids(&panel), ["used", "capacity", "forecast"]);
    // It goes on a quarter of the time after now, and the line ends where the volume is full.
    assert_eq!(panel.chart.window.end, (END + 900) * 1_000);
    assert_eq!(panel.chart.series[2].runs[0][1], ((END + 600) * 1_000, 10.0 * giga));
    let still = of(8.0 * giga, 10.0 * giga, 0.0);
    assert_eq!(texts(&still), [("not filling", false)]);
    assert_eq!((ids(&still).len(), still.chart.window.end), (2, END * 1_000));
    // One that grows with what is in it is never full.
    let elastic = of(8.0 * giga, 9_223_372_036_853_727_232.0, 1e9);
    assert_eq!(elastic.headline.as_deref(), Some("8.0Gi (no fixed size)"));
    assert!(elastic.why.unwrap().starts_with("The volume says that it has 8.0Ei, as EFS does"));
    assert_eq!((elastic.chips, elastic.chart.series.len()), (vec![], 1));
}

#[test]
fn each_claims_volume_is_found_by_its_name() {
    let of = |part, claim, value| {
        line(&[(PART, part), ("namespace", "shop"), ("persistentvolumeclaim", claim)], &[value])
    };
    let answers = vec![of("used", "a", 1.0), of("capacity", "a", 4.0), of("used", "b", 2.0)];
    let volumes = volume::volumes(&reading(&[("volumes", answers)]));
    let said: Vec<_> = volumes.iter().map(|((_, name), of)| (&**name, of.said())).collect();
    assert_eq!(said, [("a", "1B of 4B · 25%".into()), ("b", "2B".to_owned())]);
}

fn sized(ran_out: bool) -> Reading {
    let of = |name, value| line(&[("container", name)], &[value]);
    let mut answers = vec![
        ("cpu-p95", vec![of("app", 0.2), of("sidecar", 0.01)]),
        ("cpu-max", vec![of("app", 0.9)]),
        ("memory-max", vec![of("app", 1e8)]),
    ];
    answers.extend(ran_out.then(|| ("out-of-memory", vec![of("app", 1.0)])));
    let mut reading = reading(&answers);
    reading.span = Some(Span { start: END - 7 * 86_400, end: END, step: 300 });
    reading
}

#[test]
fn what_to_ask_for_stands_beside_what_is_asked_for() {
    let container = |name: &str, cpu| {
        let (asks, may) = (Share { cpu, memory: Some(5e8) }, Share::default());
        Container { name: name.into(), asks, may, ..Container::default() }
    };
    let containers = [container("sidecar", None), container("app", Some(1.0))];
    let card = |ran_out: &[(&str, i64)], reading: &Reading| {
        let ran_out = ran_out.iter().map(|(name, at)| ((*name).to_owned(), *at)).collect();
        sizing::Card::new(reading, &containers, &ran_out, Zone::UTC).unwrap()
    };
    let shown = card(&[], &sized(false));
    assert_eq!(shown.title, "Sizing · 7 days · per pod · cAdvisor");
    assert_eq!(
        shown.containers.iter().map(ToString::to_string).collect::<Vec<_>>(),
        [
            "sidecar: CPU p95 10m, suggested request ≈ p95 × 1.15 = 15m, \
             now: request none · limit none.",
            "app: CPU p95 200m, max 900m, suggested request ≈ p95 × 1.15 = 230m, \
             now: request 1000m · limit none. Memory max 95Mi, suggested request and limit \
             ≈ max × 1.15 = 110Mi, now: request 477Mi · limit none.",
        ]
    );
    assert_eq!(shown.containers[1].cpu.as_ref().unwrap().longest(), 1.0);
    let note = |ran_out: &[(&str, i64)], reading: &Reading| {
        card(ran_out, reading).containers[1].note.clone().unwrap_or_default()
    };
    let more = "; the max understates the need.";
    let at = |ago: i64| [("app", (END - ago) * 1_000)];
    assert_eq!(note(&at(3_600), &sized(false)), format!("OOMKilled at 07:00{more}"));
    assert_eq!(note(&at(86_400), &sized(false)), format!("OOMKilled at Jan 14, 08:00{more}"));
    // The pod says when it was, and that was before: these seven days have nothing of it.
    assert_eq!(note(&at(8 * 86_400), &sized(true)), "");
    assert_eq!(note(&[], &sized(true)), format!("A pod's last end was OOMKilled{more}"));
    let suggested = sizing::suggestions(&sized(false), &containers);
    assert_eq!(suggested.iter().map(|it| &*it.container).collect::<Vec<_>>(), ["sidecar", "app"]);
}

#[test]
fn a_name_in_a_manifest_is_only_a_name() {
    let of = |name: &str| {
        let one = sizing::Suggestion { container: name.into(), cpu: Some(0.1), memory: None };
        let text = sizing::manifest(&[one], &[], &HOUR);
        text.lines().find(|line| line.starts_with("  - name: ")).unwrap()[10..].to_owned()
    };
    assert_eq!(of("web-1"), "web-1");
    for (name, quoted) in [
        ("on", "\"on\""),
        ("1", "\"1\""),
        ("", "\"\""),
        ("a\n    image: evil", "\"a\\u000a    image: evil\""),
        ("a\": \\", "\"a\\\": \\\\\""),
        ("a\u{85}b\u{2028}", "\"a\\u0085b\\u2028\""),
    ] {
        assert_eq!(of(name), quoted);
    }
}

fn number() -> impl Strategy<Value = f64> {
    let odd = [f64::INFINITY, f64::NEG_INFINITY, f64::MAX, f64::MIN, f64::MIN_POSITIVE, 0.0, -1.0];
    prop_oneof![proptest::sample::select(odd.to_vec()), any::<f64>(), 0.0..1e12]
}

fn moment() -> impl Strategy<Value = i64> {
    prop_oneof![any::<i64>(), (END - 4_000) * 1_000..(END + 100) * 1_000]
}

proptest! {
    /// Prometheus may say anything.
    #[test]
    fn no_number_and_no_moment_is_too_odd(
        lines in proptest::collection::vec(
            (0..9_usize, 0..3_usize, proptest::collection::vec((moment(), number()), 0..6)), 0..12),
        end in prop_oneof![Just(END), any::<i64>()],
        length in prop_oneof![Just(3_600), 0..i64::MAX],
    ) {
        const PARTS: [&str; 9] = ["usage", "requests", "allocatable", "total", "each", "used",
            "capacity", "free", "fills"];
        let line = |(part, name, points): (usize, usize, Vec<_>)| {
            let name = ["", "a", "b"][name];
            let labels = [(PART, PARTS[part]), ("namespace", name), ("node", name), ("pod", name),
                ("container", name), ("persistentvolumeclaim", name)];
            let labels = labels.map(|(name, value)| (name.to_owned(), value.to_owned()));
            Series { labels: labels.into(), points }
        };
        let lines: Vec<_> = lines.into_iter().map(line).collect();
        let ids = ["cpu", "memory", "filled", "fills", "inodes", "volumes", "cpu-p95", "memory-max",
            "cpu-asked", "memory-asked"];
        let mut reading = reading(&ids.map(|id| (id, lines.clone())));
        reading.span = Some(Span { start: end.saturating_sub(length), end, step: 30 });
        reading.ranking.names.insert(Topic::Cpu, vec!["a".into(), "b".into()]);
        overview::cluster(&reading, Some(end), Zone::UTC);
        overview::namespaces(&reading, None, Zone::UTC);
        overview::nodes(&reading, &HashMap::from([("a".into(), room(1.0, 1.0))]));
        volume::filled(&reading, "a", None, Zone::UTC);
        volume::inodes(&reading, "a", None, Zone::UTC);
        volume::volumes(&reading);
        let ran_out = BTreeMap::from([("a".to_owned(), end)]);
        let card = sizing::Card::new(&reading, &[], &ran_out, Zone::UTC);
        card.iter().flat_map(|card| &card.containers).for_each(|one| drop(one.to_string()));
        sizing::manifest(&sizing::suggestions(&reading, &[]), &[], &HOUR);
        let mut rows = overterm_kube_prometheus::sizing::rows(&reading);
        sizing::Order::Memory.sort(&mut rows);
        sizing::csv(&rows);
        sizing::too_much(&rows);
        let runs: Vec<Vec<_>> = lines.into_iter().map(|line| line.points).collect();
        strip::Strip::sampled(&runs, Some(3.0)).and_then(|strip| strip.peak());
    }
}
