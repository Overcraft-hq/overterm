//! An autoscaler: how many there are between its bounds, and each thing it goes by against
//! its goal.

use std::collections::BTreeMap;

use overterm_chart::{Band, Level, Role, Series, Unit, Window};
use overterm_kube_metrics::history::Of;
use overterm_kube_metrics::objects::{self, Scaler};
use overterm_kube_metrics::ring::PodKey;
use overterm_kube_prometheus::page::Topic;

use super::{Group, Page, refusals, share};
use crate::numbers::{Frame, Lines, Numbers, Read, Runs, last};
use crate::panel::{Chip, From, Panel};

/// Whoever changes more often than this in an hour can't make up its mind.
const FLAPPING: usize = 4;
const HOUR: i64 = 3_600_000;

/// An autoscaler's page. `stands`: how it stood last.
pub fn scaler(of: &PodKey, stands: Option<&Scaler>, numbers: &Numbers) -> Page {
    let id = format!("HorizontalPodAutoscaler/{}/{}", of.namespace, of.name);
    let read = numbers.read();
    let mut group = Group { title: "HorizontalPodAutoscaler".into(), ..Group::default() };
    if let Some(samples) = &numbers.samples {
        let key = Of::Scaler(of.clone());
        let line = |name: &str| samples.said(&key, name);
        let mut frame = samples.frame(&Lines::default()).from(From::Status);
        let lines = ["current", "desired", "least", "most"].map(line);
        let goes_by = stands.map_or(&[][..], |stands| &stands.metrics);
        let metrics = goes_by.iter().map(|metric| {
            let [is, goal] = ["is", "goal"].map(|what| line(&format!("{} {what}", metric.name)));
            goal_of(&frame, &id, &metric.name, &metric.name, of_metric(metric.unit), is, goal)
        });
        let metrics: Vec<_> = metrics.flatten().collect();
        frame.shade(limited(&line("limited")));
        let is_limited = stands.is_some_and(|stands| stands.is_limited);
        group.panels.extend(replicas(&frame, &id, lines, is_limited));
        group.panels.extend(metrics);
    } else if let Some(read) = &read {
        let frame = read.frame.from(From::States);
        let lines = ["current", "desired", "min", "max"].map(|part| read.line("scaler", part));
        let is_limited = stands.is_some_and(|stands| stands.is_limited);
        group.panels.extend(replicas(&frame, &id, lines, is_limited));
        group.panels.extend(goals(&frame, &id, read));
        group.notes = refusals(Some(read), &[Topic::Scaler, Topic::ScalerMetrics]);
    }
    Page { groups: vec![group] }
}

fn replicas(frame: &Frame, id: &str, lines: [Runs; 4], is_limited: bool) -> Option<Panel> {
    let [current, desired, least, most] = lines;
    let now = last(&current)?;
    let changes = changes(&current, frame.window().end);
    let bounds = last(&least).zip(last(&most));
    let mut panel = frame.panel(format!("{id}/replicas"), "Replicas", Unit::Count);
    panel.chart.is_stepped = true;
    let bounds_said = bounds.map(|(least, most)| format!(" · {least:.0}–{most:.0}"));
    panel.headline = Some(format!("{now:.0} now{}", bounds_said.unwrap_or_default()));
    panel.chart.series.push(Series::new("current", "current", current));
    panel.chart.series.push(Series::new("desired", "desired", desired));
    for (name, level, runs) in [("min", Level::Usable, least), ("max", Level::Limit, most)] {
        if !runs.is_empty() {
            let role = Role::Level(level);
            panel.chart.series.push(Series { role, ..Series::new(name, name, runs) });
        }
    }
    if changes > FLAPPING {
        let text = format!("flapping: changed {changes} times in 1h");
        panel.chips.push(Chip { text, is_alert: true });
    }
    if is_limited {
        panel.chips.push(Chip::new("ScalingLimited"));
    }
    Some(panel)
}

/// How often it became another number in the hour before `end`.
fn changes(runs: &Runs, end: i64) -> usize {
    let is_near = |(at, _): &&(i64, f64)| *at >= end.saturating_sub(HOUR);
    let near: Vec<_> = runs.iter().flatten().filter(is_near).collect();
    near.windows(2).filter(|two| two[0].1 != two[1].1).count()
}

/// The stretches in which it would have had more or fewer, and might not.
fn limited(runs: &Runs) -> Vec<Band> {
    let mut bands = Vec::new();
    for run in runs {
        let mut since = None;
        for (at, limited) in run {
            match (since, *limited > 0.0) {
                (None, true) => since = Some(*at),
                (Some(start), false) => {
                    bands.push(band(start, *at));
                    since = None;
                }
                _ => {}
            }
        }
        // It still was when it was seen last.
        bands.extend(since.zip(run.last()).map(|(start, (end, _))| band(start, *end)));
    }
    bands
}

fn band(start: i64, end: i64) -> Band {
    Band { title: "ScalingLimited".into(), window: Window { start, end } }
}

fn of_metric(unit: objects::Unit) -> Unit {
    match unit {
        objects::Unit::Share => Unit::Ratio,
        objects::Unit::Cores => Unit::Cores,
        objects::Unit::Bytes => Unit::Bytes,
        objects::Unit::Count => Unit::Count,
    }
}

/// One thing it goes by; `None` where it was never measured.
fn goal_of(
    frame: &Frame,
    id: &str,
    key: &str,
    title: &str,
    unit: Unit,
    is: Runs,
    goal: Runs,
) -> Option<Panel> {
    let (now, wants) = (last(&is)?, last(&goal));
    let mut panel = frame.panel(format!("{id}/metric/{key}"), title, unit);
    panel.chart.is_stepped = true;
    panel.chart.series.push(Series::new("current", "current", is));
    if !goal.is_empty() {
        let role = Role::Level(Level::Wanted);
        panel.chart.series.push(Series { role, ..Series::new("target", "target", goal) });
    }
    panel.now(Some(now));
    panel.chips.extend(share("% of target", Some(now), wants, 101));
    Some(panel)
}

/// Each thing it goes by, as kube-state-metrics has it. One of them may have two goals, a
/// share and an amount, which are no sum.
fn goals(frame: &Frame, id: &str, read: &Read) -> Vec<Panel> {
    let lines = |part| {
        let name = |line: &overterm_kube_prometheus::answer::Series| {
            let name = line.label("metric_name");
            if name.is_empty() {
                return String::new();
            }
            format!("{}/{name}", line.label("metric_target_type"))
        };
        read.named("scaler-metrics", part, name)
    };
    let mut goals: BTreeMap<String, Runs> = lines("target");
    let panel = |(key, mut is): (String, Runs)| {
        let mut goal = goals.remove(&key).unwrap_or_default();
        let (kind, name) = key.split_once('/').unwrap_or_default();
        let unit = match (kind, name) {
            ("utilization", _) => Unit::Ratio,
            (_, "cpu") => Unit::Cores,
            (_, "memory") => Unit::Bytes,
            _ => Unit::Count,
        };
        if unit == Unit::Ratio {
            // It is said in percent.
            let values = is.iter_mut().chain(&mut goal).flatten();
            values.for_each(|(_, value)| *value /= 100.0);
        }
        goal_of(frame, id, &key, name, unit, is, goal)
    };
    lines("current").into_iter().filter_map(panel).collect()
}
