use overterm_chart::{Chart, Unit};
use overterm_kube_metrics::objects::Container;
use overterm_kube_metrics::restarts::Pods;

use super::*;
use crate::page::Group;
use crate::panel::From;
use crate::tests::{END, line, reading};

const NOW: i64 = END * 1_000;
const MINUTE: i64 = 60_000;

fn pods(ends: &[(&str, &str, i64)]) -> Pods {
    let ended =
        |reason: &str| Ended { reason: reason.into(), code: Some(137), at: Some(NOW - 90_000) };
    let container = |(name, reason, restarts): &(&str, &str, i64)| Container {
        name: (*name).into(),
        restarts: *restarts,
        ended: (!reason.is_empty()).then(|| ended(reason)),
        ..Container::default()
    };
    let containers = ends.iter().map(container).collect();
    Pods { containers: [("api-1".to_owned(), containers)].into(), is_cut: false }
}

fn titles(marks: &[Mark]) -> Vec<&str> {
    marks.iter().map(|mark| &*mark.marker.title).collect()
}

#[test]
fn a_container_is_marked_where_it_ended() {
    let mut read = Restarts::default();
    read.take(pods(&[("app", "", 1), ("proxy", "", 0)]), NOW - 5 * MINUTE);
    assert!(restarts(&read, false, Zone::UTC).is_empty());
    read.take(pods(&[("app", "OOMKilled", 4), ("proxy", "Error", 1)]), NOW);
    let marks = restarts(&read, false, Zone::UTC);
    let at = |ago: i64| Zone::UTC.clock(NOW - ago);
    // Three times, of which only one says when. The proxy's one time is that moment.
    let expected = [
        format!("app: OOMKilled (exit 137) at {}", at(90_000)),
        format!("proxy: restarted after Error (exit 137) at {}", at(90_000)),
        format!("app: restarted 2 times between {} and {}", at(5 * MINUTE), at(0)),
    ];
    assert_eq!(titles(&marks), expected);
    let tones: Vec<_> = marks.iter().map(|mark| mark.marker.tone).collect();
    assert_eq!(tones, [Tone::Failure, Tone::Trouble, Tone::Trouble]);
    let named = restarts(&read, true, Zone::UTC);
    assert!(named[0].marker.title.starts_with("api-1/app: "));
}

#[test]
fn what_prometheus_saw_is_marked_unless_it_is_known() {
    // Two in a row are one time; the last is another.
    let app = line(&[("container", "app"), ("pod", "api-1")], &[1.0, 1.0, 0.0, 0.0, 1.0]);
    let odd = line(&[("container", "")], &[1.0]);
    let reading = reading(&[("out-of-memory", vec![app, odd])]);
    let marks = killed(&reading, &[], None, Zone::UTC);
    let at: Vec<_> = marks.iter().map(|mark| (NOW - mark.marker.at) / 1_000).collect();
    let step = reading.span.unwrap().step;
    assert_eq!(at, [4 * step, 0]);
    assert!(marks[0].marker.title.starts_with("api-1/app: OOMKilled between "));
    let mark =
        |what, pod| Mark::of_container(pod, "app", false, NOW - step * 1_000, what, String::new());
    let known = [mark(Tone::Failure, "api-1")];
    assert_eq!(killed(&reading, &known, Some("api-1"), Zone::UTC).len(), 1);
    let others = [mark(Tone::Trouble, "api-1"), mark(Tone::Failure, "api-2")];
    assert_eq!(killed(&reading, &others, Some("api-1"), Zone::UTC).len(), 2);
}

#[test]
fn an_event_is_marked_if_it_is_worth_it() {
    let event = |is_warning, reason, count| {
        Mark::of(&Event { is_warning, reason, message: "Why.", count, at: NOW }, Zone::UTC)
    };
    let at = Zone::UTC.clock(NOW);
    let warning = event(true, "BackOff", 3).unwrap().marker;
    assert_eq!((warning.title, warning.tone), (format!("BackOff ×3 at {at}"), Tone::Warning));
    assert_eq!(event(false, "SuccessfulRescale", 1).unwrap().marker.tone, Tone::Quiet);
    assert_eq!(event(false, "Pulled", 1), None);
}

fn page(kind: &str, back: i64) -> Page {
    let panel = |id: &str| {
        let window = Window { start: NOW - back, end: NOW };
        Panel::new(
            format!("{kind}/shop/api-1/{id}"),
            Chart::new(id, Unit::Cores, window, 1),
            From::Status,
        )
    };
    let whole =
        Group { panels: ["cpu", "replicas", "metric/cpu"].map(panel).into(), ..Group::default() };
    let container = |name: &str| Group {
        container: Some(name.into()),
        panels: vec![panel(&format!("container/{name}/cpu"))],
        ..Group::default()
    };
    Page { groups: vec![whole, container("app"), container("proxy")] }
}

#[test]
fn a_mark_stands_on_the_charts_that_it_is_about() {
    let mut read = Restarts::default();
    read.take(pods(&[("app", "OOMKilled", 1)]), NOW);
    let event = Event { is_warning: true, reason: "BackOff", message: "", count: 1, at: NOW - 1 };
    let marks = Marks {
        all: Mark::of(&event, Zone::UTC).into_iter().collect(),
        containers: restarts(&read, false, Zone::UTC),
        has_events: true,
    };
    let counts =
        |page: &Page| -> Vec<_> { page.panels().map(|panel| panel.chart.markers.len()).collect() };
    let mut pod = page("Pod", 15 * MINUTE);
    pod.mark(&marks, NOW);
    assert_eq!(counts(&pod), [2, 2, 2, 2, 1]);
    assert!(pod.groups[0].notes.is_empty());
    let mut workload = page("Deployment", 90 * MINUTE);
    workload.mark(&marks, NOW);
    assert_eq!(counts(&workload)[..3], [2, 1, 1]);
    assert_eq!(workload.groups[0].notes.len(), 1);
    let marker = &pod.groups[0].panels[0].chart.markers[0];
    let log = Opens::LogBefore { pod: "api-1".into(), container: "app".into() };
    assert_eq!(marks.opens(&marker.id), Some(&log));
    assert_eq!(marks.opens("other"), None);
}

#[test]
fn a_closer_look_never_reaches_past_now() {
    let mark = |ago| Mark::of_container("a", "b", false, NOW - ago, Tone::Trouble, String::new());
    let around = |ago| mark(ago).around(NOW);
    assert_eq!(around(0), Window { start: NOW - AROUND, end: NOW });
    let old = Window { start: NOW - 3 * AROUND, end: NOW - AROUND };
    assert_eq!(around(2 * AROUND), old);
    // Somebody's clock is ahead.
    assert_eq!(around(-9 * AROUND), Window { start: NOW - MINUTE, end: NOW });
}
