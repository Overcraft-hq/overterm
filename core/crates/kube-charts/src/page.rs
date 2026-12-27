//! An object's page of numbers: a pod's, a workload's, an autoscaler's, a node's, a
//! namespace's.
//!
//! Each is made the same way of either source ([`Numbers`]). Where there is a metrics-server
//! and a Prometheus, what the last quarter of an hour used is from the samples, and what only
//! Prometheus has stands beside it.

mod gpus;
mod namespace;
mod node;
mod pod;
mod saved;
mod scaler;
mod whole;
mod workload;

use std::collections::BTreeSet;

use overterm_chart::{Level, Series, Unit, Window, percent};
use overterm_kube_prometheus::page::{Subject, Topic};
use overterm_kube_prometheus::profile::Profile;
use overterm_kube_prometheus::query::Resource;

pub use namespace::namespace;
pub use node::{largest_pods, machine, node};
pub use pod::pod;
pub use saved::{Saved, names, saved};
pub use scaler::scaler;
pub use workload::{ScaledBy, View, Workload, workload};

use crate::numbers::{Read, last};
use crate::panel::{Chip, From, Panel};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Page {
    pub groups: Vec<Group>,
}

/// Charts under one title.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Group {
    pub title: String,
    /// The container that all of them are of.
    pub container: Option<String>,
    pub panels: Vec<Panel>,
    /// Why there is no more here, each in a sentence.
    pub notes: Vec<String>,
}

impl Page {
    pub fn panels(&self) -> impl Iterator<Item = &Panel> {
        self.groups.iter().flat_map(|group| &group.panels)
    }

    /// The same page of a part of its time.
    pub fn within(mut self, window: Window) -> Self {
        for panel in self.groups.iter_mut().flat_map(|group| &mut group.panels) {
            panel.chart = panel.chart.within(window);
        }
        self
    }
}

/// What a page asks of Prometheus. `is_sampled`: what the object uses is there already.
pub fn topics(subject: &Subject, is_sampled: bool) -> BTreeSet<Topic> {
    use Topic::*;
    let all: &[Topic] = match subject {
        Subject::Pod { .. } => &[
            Cpu,
            CpuPeaks,
            Memory,
            ResidentMemory,
            Throttling,
            Network,
            Storage,
            Restarts,
            OutOfMemory,
            Gpus,
        ],
        Subject::Workload { .. } => {
            &[Cpu, Memory, Revisions, Restarts, OutOfMemory, Replicas, Scaler, ScalerMetrics, Gpus]
        }
        Subject::Scaler { .. } => &[Scaler, ScalerMetrics],
        Subject::Node(_) => &[Cpu, Memory, Pods, Conditions, Gpus],
        Subject::Namespace(_) => &[Cpu, Memory, Phases, Quota, Idle],
    };
    let only_there = [Throttling, Network, Storage, Restarts, OutOfMemory, Gpus];
    all.iter().filter(|topic| !is_sampled || only_there.contains(topic)).copied().collect()
}

/// A group further down that costs a lot to read, and so is read only while it is on screen:
/// it is shown to [`Reads`](overterm_kube_prometheus::reads::Reads) by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Later {
    /// Each pod of a node ([`largest_pods`]).
    LargestPods,
    /// A node's disks and network ([`machine`]).
    Machine,
    /// The person's own queries ([`saved`]).
    Saved,
}

impl Later {
    pub fn title(self) -> &'static str {
        match self {
            Self::LargestPods => "Largest pods",
            Self::Machine => "Disks and network (node-exporter)",
            Self::Saved => "Saved queries",
        }
    }

    pub fn topics(self) -> BTreeSet<Topic> {
        match self {
            Self::LargestPods => [Topic::CpuOfPods, Topic::MemoryOfPods].into(),
            Self::Machine => [Topic::Disks, Topic::NodeNetwork].into(),
            Self::Saved => [Topic::Saved].into(),
        }
    }
}

/// Which of them a page has. That is known from what Prometheus holds, before they are read:
/// a group that went away once it was read would come back when it isn't on screen, and be
/// read again. `saved`: how many queries the person saved.
pub fn later(subject: &Subject, profile: &Profile, saved: usize) -> Vec<Later> {
    match subject {
        Subject::Node(_) => {
            let has_disks = profile.may_have("node_filesystem_avail_bytes");
            let has_any = has_disks || profile.may_have("node_network_receive_bytes_total");
            let has_machine = !profile.is_known() || (profile.knows_nodes() && has_any);
            let pods = profile.label_of_node().map(|_| Later::LargestPods);
            pods.into_iter().chain(has_machine.then_some(Later::Machine)).collect()
        }
        Subject::Workload { .. } if saved > 0 => vec![Later::Saved],
        _ => Vec::new(),
    }
}

const BOTH: [Resource; 2] = [Resource::Cpu, Resource::Memory];

fn topic(resource: Resource) -> Topic {
    match resource {
        Resource::Cpu => Topic::Cpu,
        Resource::Memory => Topic::Memory,
    }
}

fn title(resource: Resource) -> &'static str {
    match resource {
        Resource::Cpu => "CPU",
        Resource::Memory => "Memory",
    }
}

fn unit(resource: Resource) -> Unit {
    match resource {
        Resource::Cpu => Unit::Cores,
        Resource::Memory => Unit::Bytes,
    }
}

/// At so much of its limit a container isn't far from its end.
const NEAR_ITS_END: f64 = 0.9;

/// What `used` is of what is asked for and of what may be used.
pub fn shares(
    resource: Resource,
    used: Option<f64>,
    asks: Option<f64>,
    may: Option<f64>,
) -> Vec<Chip> {
    let Some(used) = used else { return Vec::new() };
    let of = |whole: Option<f64>| percent(used, whole?);
    let mut chips: Vec<_> =
        of(asks).map(|percent| Chip::new(format!("{percent}% of request"))).into_iter().collect();
    match (resource, of(may)) {
        (Resource::Cpu, Some(percent)) => chips.push(Chip::new(format!("{percent}% of limit"))),
        // It is held back by nobody.
        (Resource::Cpu, None) if may.is_none() => chips.push(Chip::new("no limit")),
        (Resource::Memory, Some(percent)) => {
            let is_alert = may.is_some_and(|may| used >= may * NEAR_ITS_END);
            let risk = if is_alert { " · OOM risk" } else { "" };
            chips.push(Chip { text: format!("working set {percent}% of limit{risk}"), is_alert });
        }
        _ => {}
    }
    chips
}

/// `40% of allocatable`, an alert from `alert` on.
fn share(what: &str, used: Option<f64>, whole: Option<f64>, alert: i64) -> Option<Chip> {
    let percent = percent(used?, whole?)?;
    let (before, of) = what.split_once('%').unwrap_or(("", what));
    Some(Chip { text: format!("{before}{percent}%{of}"), is_alert: percent >= alert })
}

/// Holds the lines of a panel against a value.
fn against(panel: &mut Panel, level: Level, id: &str, name: impl Into<String>, value: Option<f64>) {
    let value = value.filter(|value| value.is_finite());
    panel.chart.series.extend(value.map(|value| Series::level(level, id, name, value)));
}

/// How often containers were started again, from step to step.
fn restarts(id: &str, read: &Read) -> Option<Panel> {
    if !read.has("restarts") {
        return None;
    }
    let mut runs = read.line("restarts", "");
    runs.iter_mut().flatten().for_each(|(_, count)| *count = count.round());
    let total: f64 = runs.iter().flatten().map(|(_, count)| count).sum();
    let frame = read.frame.from(From::States);
    let mut panel = frame.panel(format!("{id}/restarts"), "Restarts", Unit::Count);
    panel.chart.is_stepped = true;
    panel.chart.series.push(Series::new("restarts", "restarts", runs));
    panel.headline = Some(format!("{total:.0} in this time"));
    Some(panel)
}

/// What comes in and goes out.
fn network(id: &str, read: &Read, answer: &str, from: From) -> Panel {
    let both = [("received", "rx"), ("sent", "tx")].map(|(name, short)| {
        let runs = read.line(answer, name);
        let said = last(&runs).map(|value| format!("{short} {}", Unit::BytesPerSecond.say(value)));
        (Series::new(name, name, runs), said)
    });
    let frame = read.frame.from(from);
    let mut panel = frame.panel(format!("{id}/network"), "Network", Unit::BytesPerSecond);
    let said: Vec<_> = both.iter().filter_map(|(_, said)| said.clone()).collect();
    panel.headline = (!said.is_empty()).then(|| said.join(" · "));
    panel.chart.series.extend(both.map(|(series, _)| series));
    panel
}

/// Why these weren't asked for, each sentence once.
fn refusals(read: Option<&Read>, topics: &[Topic]) -> Vec<String> {
    let mut why = Vec::new();
    for (topic, sentence) in read.iter().flat_map(|read| &read.reading.plan.refused) {
        if topics.contains(topic) && !why.contains(sentence) {
            why.push(sentence.clone());
        }
    }
    why
}

#[cfg(test)]
mod tests;
