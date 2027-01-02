//! What a person asks of Prometheus for themselves, drawn on a workload's page.

use std::collections::{BTreeMap, BTreeSet};

use overterm_chart::{Series, Unit};
use overterm_kube_metrics::ring::WorkloadKey;
use overterm_kube_prometheus::query::PART;
use overterm_kube_prometheus::saved::MOST;

use super::whole::largest;
use super::{Group, Later};
use crate::numbers::{Numbers, Runs, last, sum};
use crate::panel::{From, within};

/// A query that a person saved, but for its text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    pub title: String,
    pub unit: Unit,
}

/// More lines than these nobody can tell apart.
const LINES: usize = 12;

/// The person's own queries ([`Later::Saved`]), in the order in which they were asked.
pub fn saved(of: &WorkloadKey, queries: &[Saved], numbers: &Numbers) -> Group {
    let id = format!("{}/{}/{}", of.kind, of.namespace, of.name);
    let mut group = Group { title: Later::Saved.title().into(), ..Group::default() };
    if let Some(more) = queries.len().checked_sub(MOST).filter(|more| *more > 0) {
        group.notes.push(format!("{more} more saved queries aren't asked: at most {MOST} are."));
    }
    let Some(read) = numbers.read() else { return group };
    for (place, query) in queries.iter().take(MOST).enumerate() {
        let mut note = |why: &str| group.notes.push(format!("“{}”: {why}", query.title));
        if let Some(why) = read.reading.plan.refused_saved.get(&place) {
            note(why);
            continue;
        }
        let answer = format!("saved-{place}");
        if !read.has(&answer) {
            continue;
        }
        let frame = read.frame.from(From::Saved);
        let mut panel = frame.panel(format!("{id}/saved/{place}"), &query.title, query.unit);
        let lines: Vec<_> = read.reading.series(&answer).iter().collect();
        let labels: Vec<_> = lines.iter().map(|line| &line.labels).collect();
        let runs = |line| overterm_chart::runs(&within(line, &panel.chart), frame.step());
        let lines = names(&labels).into_iter().zip(lines.into_iter().map(runs));
        let lines: Vec<(String, Runs)> = lines.filter(|(_, runs)| !runs.is_empty()).collect();
        if lines.is_empty() {
            note("Prometheus has nothing for this workload in this time.");
            continue;
        }
        let count = lines.len();
        let (lines, others) = largest(lines, LINES, |(_, runs)| runs);
        panel.headline = Some(match &lines[..] {
            [(_, only)] => match last(only) {
                Some(value) => format!("{} now", query.unit.say(value)),
                None => "1 line".into(),
            },
            _ => format!("{count} lines"),
        });
        let series = lines.into_iter().enumerate();
        // Two may have the same name.
        let series = series.map(|(at, (name, runs))| Series::new(at.to_string(), name, runs));
        panel.chart.series.extend(series);
        // Of shares and of durations there is no sum.
        let is_sum = !matches!(query.unit, Unit::Ratio | Unit::Seconds | Unit::Celsius);
        if !others.is_empty() && is_sum {
            let others = sum(others.iter().map(|(_, runs)| runs), frame.step());
            panel.chart.series.push(Series::new("(other)", "other", others));
        } else if !others.is_empty() {
            note(&format!("{} more lines aren't drawn: these are the largest.", others.len()));
        }
        group.panels.push(panel);
    }
    group
}

/// What tells lines apart: the values of those labels that aren't the same in all of them.
pub fn names(lines: &[&BTreeMap<String, String>]) -> Vec<String> {
    if let [_] = lines {
        return vec!["value".into()];
    }
    let all: BTreeSet<&str> =
        lines.iter().flat_map(|labels| labels.keys()).map(|it| &**it).collect();
    let value = |labels: &BTreeMap<String, String>, name: &str| {
        labels.get(name).cloned().unwrap_or_default()
    };
    let varies = |name: &&str| {
        let first = lines.first().map(|labels| value(labels, name));
        ![PART, "__name__"].contains(name)
            && lines.iter().any(|labels| Some(value(labels, name)) != first)
    };
    let varying: Vec<&str> = all.into_iter().filter(varies).collect();
    let name = |(at, labels): (usize, &&BTreeMap<String, String>)| match &varying[..] {
        [] => format!("series {}", at + 1),
        [only] => value(labels, only),
        _ => {
            let each = varying.iter().map(|name| format!("{name}={}", value(labels, name)));
            each.collect::<Vec<_>>().join(" · ")
        }
    };
    lines.iter().enumerate().map(name).collect()
}
