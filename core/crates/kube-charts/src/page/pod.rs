//! A pod, all of it and container by container.

use std::collections::{BTreeMap, BTreeSet};

use overterm_chart::{Level, Role, Series, Unit};
use overterm_kube_metrics::objects::{Container, Share, together};
use overterm_kube_metrics::ring::{Key, PodKey};
use overterm_kube_prometheus::overview::Source;
use overterm_kube_prometheus::page::Topic;
use overterm_kube_prometheus::query::Resource;

use super::{BOTH, Group, Page, against, network, refusals, restarts, share, shares};
use super::{gpus, title, topic, unit};
use crate::numbers::{Frame, Lines, Numbers, Read, Runs, last};
use crate::panel::{Chip, From, Panel};

/// So much of its time a container may be held back before somebody should look.
const HELD_BACK: f64 = 0.25;

/// A pod's page. `containers`: as its object has them, in the order in which they are to be
/// shown.
pub fn pod(of: &PodKey, containers: &[Container], numbers: &Numbers) -> Page {
    let id = format!("Pod/{}/{}", of.namespace, of.name);
    let read = numbers.read();
    let mut names: Vec<String> =
        containers.iter().map(|container| container.name.clone()).collect();
    let mut whole = None;
    let (frame, each) = if let Some(samples) = &numbers.samples {
        let own = samples.lines(&Key::Pod(of.clone()));
        let lines = |name: &String| samples.lines(&Key::Container(of.clone(), (&**name).into()));
        let each: Vec<_> = names.iter().map(lines).collect();
        let frame = samples.frame(&own);
        whole = Some(own);
        (frame, each)
    } else if let Some(read) = &read {
        let [mut cpu, mut memory] = BOTH.map(|resource| by_container(read, resource.name()));
        // One that was there once and is in the object no more.
        let others: BTreeSet<_> = cpu.keys().chain(memory.keys()).cloned().collect();
        names.extend(
            others
                .into_iter()
                .filter(|name| !containers.iter().any(|container| container.name == *name)),
        );
        let mut take = |name: &String| Lines {
            cpu: cpu.remove(name).unwrap_or_default(),
            memory: memory.remove(name).unwrap_or_default(),
        };
        (read.frame.clone(), names.iter().map(&mut take).collect())
    } else {
        return Page::default();
    };
    let of_all = |resource, share: fn(&Container) -> &Share| {
        together(containers, |container| of_share(share(container), resource))
    };
    let mut all = Group { title: "Pod".into(), ..Group::default() };
    for resource in BOTH {
        let (asks, may) = (of_all(resource, |it| &it.asks), of_all(resource, |it| &it.may));
        let mut panel = panel_of(&frame, &id, resource);
        let lines = names.iter().zip(&each).filter(|(_, lines)| !lines.of(resource).is_empty());
        let series = lines.map(|(name, lines)| Series::new(name, name, lines.of(resource).clone()));
        panel.chart.series.extend(series);
        let own = whole.as_ref().map(|own| own.of(resource));
        if panel.chart.series.is_empty() {
            let runs = own.cloned().unwrap_or_default();
            panel.chart.series.push(Series::new(resource.name(), title(resource), runs));
        }
        panel.chart.is_stacked = panel.chart.series.len() > 1;
        let newest = own.and_then(last);
        let newest = newest.or_else(|| panel.chart.total().last().map(|(_, value)| *value));
        finish(&mut panel, resource, newest, asks, may);
        if numbers.samples.is_none() {
            panel.why = read.as_ref().and_then(|read| why(read, topic(resource)));
        }
        all.panels.push(panel);
    }
    if let Some(read) = &read {
        if read.has("network") {
            let mut panel =
                network(&id, read, "network", From::Prometheus(Some(Source::Containers)));
            let dropped = read.last("network", "dropped").filter(|dropped| *dropped > 0.0);
            panel.chips.extend(dropped.map(|dropped| Chip {
                text: format!("drops {}", Unit::PerSecond.say(dropped)),
                is_alert: true,
            }));
            all.panels.push(panel);
        }
        all.panels.extend(restarts(&id, read));
        if read.has("storage") && by(read, "storage", "used").is_empty() {
            all.notes.push(NO_STORAGE.into());
        }
    }
    let others = [Topic::Throttling, Topic::Network, Topic::Storage, Topic::Restarts, Topic::Gpus];
    all.notes.extend(refusals(read.as_ref(), &others));

    let extras = read.as_ref().map(Extras::of);
    let mut page = Page { groups: vec![all] };
    page.groups.extend(gpus::group(&id, gpus::Whose::Pod, numbers));
    for (name, lines) in names.iter().zip(&each) {
        let id = format!("{id}/container/{name}");
        let container = containers.iter().find(|container| container.name == *name);
        let mut group =
            Group { title: name.clone(), container: Some(name.clone()), ..Group::default() };
        for resource in BOTH {
            let mut panel = panel_of(&frame, &id, resource);
            let runs = lines.of(resource);
            let line = if resource == Resource::Cpu { "CPU" } else { "Working set" };
            panel.chart.series.push(Series::new(resource.name(), line, runs.clone()));
            if let Some(extras) = extras.as_ref().filter(|_| numbers.samples.is_none()) {
                panel.chart.series.extend(extras.beside(name, resource));
            }
            let of = |share: fn(&Container) -> &Share| of_share(share(container?), resource);
            let newest = last(runs);
            let (asks, may) = (of(|it| &it.asks), of(|it| &it.may));
            finish(&mut panel, resource, newest, asks, may);
            if container.is_none() {
                // Nobody knows what it might use.
                panel.chips.clear();
            }
            group.panels.push(panel);
        }
        if let (Some(read), Some(extras)) = (&read, &extras) {
            let is_free = container.is_some_and(|container| container.may.cpu.is_none());
            let is_refused = read.reading.plan.refused.contains_key(&Topic::Throttling);
            if is_free && !is_refused {
                group.notes.push("No CPU limit: it is never held back.".into());
            } else {
                group.panels.extend(extras.throttling(&id, name, read));
            }
            group.panels.extend(extras.storage(&id, name, read));
        }
        page.groups.push(group);
    }
    page
}

const NO_STORAGE: &str = "This pod's kubelet doesn't report what its containers write \
                          (containerd's usually doesn't).";

fn of_share(share: &Share, resource: Resource) -> Option<f64> {
    match resource {
        Resource::Cpu => share.cpu,
        Resource::Memory => share.memory,
    }
}

fn panel_of(frame: &Frame, id: &str, resource: Resource) -> Panel {
    frame.panel(format!("{id}/{}", resource.name()), title(resource), unit(resource))
}

/// Its newest value, what it is held against, and what it is of that.
fn finish(
    panel: &mut Panel,
    resource: Resource,
    newest: Option<f64>,
    asks: Option<f64>,
    may: Option<f64>,
) {
    against(panel, Level::Wanted, "request", "request", asks);
    against(panel, Level::Limit, "limit", "limit", may);
    panel.now(newest);
    panel.chips = shares(resource, newest, asks, may);
}

fn why(read: &Read, topic: Topic) -> Option<String> {
    read.reading.plan.refused.get(&topic).cloned()
}

fn by(read: &Read, id: &str, part: &'static str) -> BTreeMap<String, Runs> {
    read.named(id, part, |line| line.label("container").to_owned())
}

fn by_container(read: &Read, id: &str) -> BTreeMap<String, Runs> {
    by(read, id, "")
}

/// What only Prometheus has of each container.
struct Extras {
    peaks: BTreeMap<String, Runs>,
    resident: BTreeMap<String, Runs>,
    throttled: BTreeMap<String, Runs>,
    written: BTreeMap<String, Runs>,
    may_write: BTreeMap<String, Runs>,
}

impl Extras {
    fn of(read: &Read) -> Self {
        Self {
            peaks: by_container(read, "peaks"),
            resident: by_container(read, "resident"),
            throttled: by_container(read, "throttling"),
            written: by(read, "storage", "used"),
            may_write: by(read, "storage", "limit"),
        }
    }

    fn beside(&self, name: &str, resource: Resource) -> Option<Series> {
        match resource {
            Resource::Cpu => {
                let peaks = Series::new("peak", "peak", self.peaks.get(name)?.clone());
                Some(Series { role: Role::Peak, ..peaks })
            }
            Resource::Memory => {
                let resident = Series::new("resident", "RSS", self.resident.get(name)?.clone());
                Some(Series { is_off: true, ..resident })
            }
        }
    }

    fn throttling(&self, id: &str, name: &str, read: &Read) -> Option<Panel> {
        let runs = self.throttled.get(name)?.clone();
        let newest = last(&runs);
        let frame = read.frame.from(From::Prometheus(Some(Source::Containers)));
        let mut panel = frame.panel(format!("{id}/throttling"), "Throttling", Unit::Ratio);
        panel.chart.series.push(Series::new("throttled", "throttled periods", runs));
        against(&mut panel, Level::Guide, "guide", "25% guide", Some(HELD_BACK));
        panel.now(newest);
        panel.chips.extend(newest.map(|share| Chip {
            text: format!("{} throttled", Unit::Ratio.say(share)),
            is_alert: share > HELD_BACK,
        }));
        Some(panel)
    }

    fn storage(&self, id: &str, name: &str, read: &Read) -> Option<Panel> {
        let runs = self.written.get(name)?.clone();
        let (newest, may) = (last(&runs), self.may_write.get(name).and_then(last));
        let frame = read.frame.from(From::Prometheus(Some(Source::Containers)));
        let mut panel = frame.panel(format!("{id}/storage"), "Ephemeral storage", Unit::Bytes);
        panel.chart.series.push(Series::new("used", "written", runs));
        against(&mut panel, Level::Limit, "limit", "limit", may);
        panel.now(newest);
        panel.chips.extend(match may {
            Some(_) => share("% of limit", newest, may, 90),
            None => Some(Chip::new("no limit")),
        });
        Some(panel)
    }
}
