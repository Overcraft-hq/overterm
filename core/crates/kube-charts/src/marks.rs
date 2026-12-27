//! What changed, marked on the charts: somebody rolled out, it scaled, a container ran out of
//! memory. That is what most of the steps in a line are about.
//!
//! A mark is made of what is known already; nothing is read for it but the pods, whose
//! containers say how they ended.

use std::collections::BTreeSet;

use overterm_chart::{Marker, Tone, Window, Zone};
use overterm_kube_metrics::objects::Ended;
use overterm_kube_metrics::restarts::Restarts;
use overterm_kube_prometheus::reads::Reading;

use crate::page::Page;
use crate::panel::Panel;

/// Something that happened, and what there is to open of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub marker: Marker,
    pub opens: Opens,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opens {
    /// What was changed, in the object's history.
    History,
    Event,
    /// What the container wrote until it ended.
    LogBefore {
        pod: String,
        container: String,
    },
}

/// What an event is marked with.
#[derive(Clone, Copy, Debug)]
pub struct Event<'a> {
    pub is_warning: bool,
    pub reason: &'a str,
    pub message: &'a str,
    pub count: i64,
    pub at: i64,
}

/// A cluster forgets its events after about an hour.
const EVENTS: i64 = 3_600_000;
/// Either side of a mark that is looked at more closely.
const AROUND: i64 = 1_800_000;

/// What is marked on a page.
#[derive(Clone, Debug, Default)]
pub struct Marks {
    /// On all of its charts.
    pub all: Vec<Mark>,
    /// On those that say what its containers use.
    pub containers: Vec<Mark>,
    /// Whether events were read, even if there were none.
    pub has_events: bool,
}

impl Mark {
    /// Of an event: a warning, or that it was scaled. Nothing else is worth a mark.
    pub fn of(event: &Event, zone: Zone) -> Option<Self> {
        let is_scaling = ["SuccessfulRescale", "ScalingReplicaSet"].contains(&event.reason);
        let tone = match event.is_warning {
            true => Tone::Warning,
            false if is_scaling => Tone::Quiet,
            false => return None,
        };
        let count = if event.count > 1 { format!(" ×{}", event.count) } else { String::new() };
        let Event { reason, message, at, .. } = *event;
        let marker = Marker {
            id: format!("event/{reason}/{at}/{message}"),
            at,
            tone,
            title: format!("{reason}{count} at {}", zone.clock(at)),
            detail: Some(message.to_owned()).filter(|message| !message.is_empty()),
        };
        Some(Self { marker, opens: Opens::Event })
    }

    fn of_container(
        pod: &str,
        container: &str,
        names_pods: bool,
        at: i64,
        tone: Tone,
        what: String,
    ) -> Self {
        let who = if names_pods { format!("{pod}/{container}") } else { container.to_owned() };
        let kind = if tone == Tone::Failure { "killed" } else { "restarted" };
        let marker = Marker {
            id: format!("{kind}/{pod}/{container}/{at}"),
            at,
            tone,
            title: format!("{who}: {what}"),
            detail: None,
        };
        let opens = Opens::LogBefore { pod: pod.to_owned(), container: container.to_owned() };
        Self { marker, opens }
    }

    fn container(&self) -> Option<&str> {
        match &self.opens {
            Opens::LogBefore { container, .. } => Some(container),
            _ => None,
        }
    }

    /// The half hour before it and the one after.
    pub fn around(&self, now: i64) -> Window {
        let end = self.marker.at.saturating_add(AROUND).min(now);
        let start = self.marker.at.saturating_sub(AROUND).min(end.saturating_sub(60_000));
        Window { start, end }
    }
}

/// How the containers of these pods ended: each its last time, and those times that were seen.
/// `names_pods`: they are a workload's.
pub fn restarts(restarts: &Restarts, names_pods: bool, zone: Zone) -> Vec<Mark> {
    let ended = |pod: &str, container: &str, ended: &Ended| {
        let at = ended.at?;
        let code = ended.code.map(|code| format!(" (exit {code})")).unwrap_or_default();
        let (tone, what) = match &*ended.reason {
            "OOMKilled" => (Tone::Failure, "OOMKilled".to_owned()),
            reason => (Tone::Trouble, format!("restarted after {reason}")),
        };
        let what = format!("{what}{code} at {}", zone.clock(at));
        Some(Mark::of_container(pod, container, names_pods, at, tone, what))
    };
    let mut marks = Vec::new();
    for (pod, containers) in restarts.pods().into_iter().flat_map(|pods| &pods.containers) {
        let last = containers.iter().filter_map(|it| ended(pod, &it.name, it.ended.as_ref()?));
        marks.extend(last);
    }
    for seen in restarts.seen() {
        let (pod, container) = (&*seen.pod, &*seen.container);
        let last = seen.ended.as_ref().and_then(|it| ended(pod, container, it));
        // Whose moment is known isn't said again.
        let others = seen.times - i64::from(last.is_some());
        marks.extend(last);
        if others > 0 {
            let times = if others > 1 { format!(" {others} times") } else { String::new() };
            let [after, before] = [seen.after, seen.before].map(|at| zone.clock(at));
            let what = format!("restarted{times} between {after} and {before}");
            let tone = Tone::Trouble;
            marks.push(Mark::of_container(pod, container, names_pods, seen.before, tone, what));
        }
    }
    let mut ids = BTreeSet::new();
    marks.retain(|mark| ids.insert(mark.marker.id.clone()));
    marks
}

/// The containers that ran out of memory, as Prometheus has it: only in which step. `known`:
/// those of which more is known, which aren't marked twice. `pod`: whose they are, where the
/// answer doesn't say it.
pub fn killed(reading: &Reading, known: &[Mark], pod: Option<&str>, zone: Zone) -> Vec<Mark> {
    let step = reading.span.map_or(0, |span| span.step).saturating_mul(1_000);
    let mut marks = Vec::new();
    for line in reading.series("out-of-memory") {
        let container = line.label("container");
        let whose = pod.unwrap_or(line.label("pod"));
        if container.is_empty() || whose.is_empty() {
            continue;
        }
        let is_known = |at: i64| {
            let is_it = |mark: &&Mark| {
                let is_its = matches!(&mark.opens, Opens::LogBefore { pod, container: of }
                    if pod == whose && of == container);
                is_its && mark.marker.tone == Tone::Failure
            };
            known.iter().filter(is_it).any(|mark| mark.marker.at.abs_diff(at) <= step as u64)
        };
        let mut last: Option<i64> = None;
        for &(at, _) in line.points.iter().filter(|(_, value)| *value > 0.0) {
            // It is in every step for as long as the container was ended by it.
            let goes_on = last.is_some_and(|last| at.saturating_sub(last) <= step * 3 / 2);
            last = Some(at);
            if goes_on || is_known(at) {
                continue;
            }
            let [after, before] = [at.saturating_sub(step), at].map(|at| zone.clock(at));
            let what = format!("OOMKilled between {after} and {before}");
            let tone = Tone::Failure;
            marks.push(Mark::of_container(whose, container, pod.is_none(), at, tone, what));
        }
    }
    marks
}

impl Marks {
    /// What a marker opens.
    pub fn opens(&self, id: &str) -> Option<&Opens> {
        let mut all = self.all.iter().chain(&self.containers);
        all.find(|mark| mark.marker.id == id).map(|mark| &mark.opens)
    }
}

/// Whether a chart says what containers do: all of a pod's, and what a workload uses.
fn is_of_containers(panel: &Panel) -> bool {
    let id: Vec<_> = panel.id.split('/').collect();
    match id[..] {
        ["Pod", ..] => true,
        [_, _, _, last] => ["cpu", "memory"].contains(&last),
        _ => false,
    }
}

impl Page {
    /// Marks what happened on the charts that it is about.
    pub fn mark(&mut self, marks: &Marks, now: i64) {
        let mut reaches_back = false;
        for group in &mut self.groups {
            for panel in &mut group.panels {
                let of = group.container.as_deref();
                let is_its = |mark: &&Mark| of.is_none() || mark.container() == of;
                let containers = marks.containers.iter().filter(is_its);
                let is_of_containers = is_of_containers(panel);
                let containers = containers.filter(|_| is_of_containers);
                let its = marks.all.iter().chain(containers);
                panel.chart.mark(its.map(|mark| mark.marker.clone()));
                reaches_back |= panel.chart.window.start < now.saturating_sub(EVENTS);
            }
        }
        if let Some(group) = self.groups.first_mut().filter(|_| marks.has_events && reaches_back) {
            let note = "A cluster keeps its events for about an hour: older ones aren't marked.";
            group.notes.push(note.into());
        }
    }
}

#[cfg(test)]
mod tests;
