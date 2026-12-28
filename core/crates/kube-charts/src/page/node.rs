//! A node: what its pods use and ask for against what it has, how many they are, and what the
//! machine itself says.

use overterm_chart::{Band, Level, Role, Series, Unit, Window, percent};
use overterm_kube_metrics::history::Of;
use overterm_kube_metrics::objects::Machine;
use overterm_kube_metrics::ring::{Key, PodKey};
use overterm_kube_metrics::usage::Usage;
use overterm_kube_prometheus::overview::Source;
use overterm_kube_prometheus::page::Topic;
use overterm_kube_prometheus::query::Resource;

use super::whole::largest;
use super::{BOTH, Group, Later, Page, against, gpus, network, refusals, share};
use super::{title, topic, unit};
use crate::numbers::{Lines, Numbers, Read, Runs, at_times_of, last, sum};
use crate::panel::{Chip, From, Panel};

/// How many pods are drawn each by itself.
const LARGEST: usize = 8;

fn of_usage(usage: Usage, resource: Resource) -> f64 {
    match resource {
        Resource::Cpu => usage.cpu,
        Resource::Memory => usage.memory,
    }
}

/// A node's page. `machine`: what its object says it has.
pub fn node(name: &str, machine: &Machine, numbers: &Numbers) -> Page {
    let id = format!("Node/{name}");
    let read = numbers.read();
    let key = Of::Placed(name.into());
    let (mut frame, lines, asks) = if let Some(samples) = &numbers.samples {
        let lines = samples.lines(&Key::Node(name.into()));
        let asks = BOTH.map(|resource| samples.said(&key, resource.name()));
        (samples.frame(&lines), lines, asks)
    } else if let Some(read) = &read {
        let of = |part| BOTH.map(|resource| read.line(resource.name(), part));
        let [cpu, memory] = of("usage");
        (read.frame.clone(), Lines { cpu, memory }, of("requests"))
    } else {
        return Page::default();
    };
    match read.as_ref().filter(|_| numbers.samples.is_none()) {
        Some(read) => frame.shade(conditions(read)),
        // Only how it is now, and since when.
        None => {
            let Window { start, end } = frame.window();
            frame.shade(machine.spells.iter().map(|spell| Band {
                title: spell.title.into(),
                window: Window { start: spell.since.unwrap_or(start).clamp(start, end), end },
            }));
        }
    }
    let mut group = Group { title: "Node".into(), ..Group::default() };
    for (resource, asks) in BOTH.into_iter().zip(asks) {
        let mut panel =
            frame.panel(format!("{id}/{}", resource.name()), title(resource), unit(resource));
        let runs = lines.of(resource).clone();
        let (newest, asked) = (last(&runs), last(&asks));
        panel.chart.series.push(Series::new(resource.name(), title(resource), runs));
        if let Some(read) = read.as_ref().filter(|_| numbers.samples.is_none()) {
            // With what the system uses, and the kubelet.
            let total = read.line(resource.name(), "total");
            if !total.is_empty() {
                panel.chart.series.push(Series::new("total", "node total", total));
            }
            panel.why = read.reading.plan.refused.get(&topic(resource)).cloned();
        }
        if !asks.is_empty() {
            let role = Role::Level(Level::Wanted);
            panel.chart.series.push(Series { role, ..Series::new("requested", "requested", asks) });
        }
        let of = |usage: Option<Usage>| {
            usage.map(|usage| of_usage(usage, resource)).filter(|has| *has > 0.0)
        };
        let allocatable = of(machine.room.allocatable);
        against(&mut panel, Level::Usable, "allocatable", "allocatable", allocatable);
        against(&mut panel, Level::Whole, "capacity", "capacity", of(machine.room.capacity));
        panel.now(newest);
        panel.chips.extend(share("% of allocatable", newest, allocatable, 90));
        panel.chips.extend(share("requests % of allocatable", asked, allocatable, 101));
        group.panels.push(panel);
    }
    let pods = match (&numbers.samples, &read) {
        (Some(samples), _) => Some((frame.from(From::Status), samples.said(&key, "pods"))),
        (None, Some(read)) => Some((frame.from(From::States), read.line("pods", ""))),
        _ => None,
    };
    if let Some((frame, runs)) = pods.filter(|(_, runs)| !runs.is_empty()) {
        let mut panel = frame.panel(format!("{id}/pods"), "Pods", Unit::Count);
        panel.chart.is_stepped = true;
        let newest = last(&runs);
        panel.chart.series.push(Series::new("pods", "pods", runs));
        let most = machine.pods.map(|most| most as f64);
        against(&mut panel, Level::Usable, "allocatable", "allocatable", most);
        panel.headline = newest.map(|count| format!("{count:.0} active"));
        panel.chips.extend(share("% of allocatable", newest, most, 90));
        group.panels.push(panel);
    }
    group.notes = refusals(read.as_ref(), &[Topic::Pods, Topic::Conditions, Topic::Gpus]);
    let mut page = Page { groups: vec![group] };
    page.groups.extend(gpus::group(&id, gpus::Whose::Node, numbers));
    page
}

/// When it was under pressure, or took no more pods.
fn conditions(read: &Read) -> Vec<Band> {
    let named = read.named("conditions", "", |line| line.label("condition").to_owned());
    let (step, end) = (read.frame.step(), read.frame.window().end);
    let mut bands = Vec::new();
    for (name, mut runs) in named {
        let title = if name == "Unschedulable" { "Cordoned".into() } else { name };
        runs.iter_mut().for_each(|run| run.retain(|(_, value)| *value > 0.0));
        for run in &runs {
            let Some(((start, _), (last, _))) = run.first().zip(run.last()) else { continue };
            // Its last point stands for the step after it.
            let window = Window { start: *start, end: last.saturating_add(step).min(end) };
            bands.push(Band { title: title.clone(), window });
        }
    }
    bands.sort_by_key(|band| band.window.start);
    bands
}

/// A node's largest pods ([`Later::LargestPods`]). `pods`: those that are sampled each by
/// itself, which are the ones that ask for the most.
pub fn largest_pods(name: &str, pods: &[PodKey], numbers: &Numbers) -> Group {
    let id = format!("Node/{name}");
    let mut group = Group { title: Later::LargestPods.title().into(), ..Group::default() };
    let named = |pod: &PodKey| (format!("{}/{}", pod.namespace, pod.name), pod.name.to_string());
    let mut stack =
        |frame: &crate::numbers::Frame, resource, lines: Vec<(String, String, Runs)>| {
            let name = if resource == Resource::Cpu { "CPU" } else { "memory" };
            let mut panel = frame.panel(
                format!("{id}/pods/{}", Resource::name(resource)),
                &format!("Largest pods' {name}"),
                unit(resource),
            );
            panel.chart.is_stacked = true;
            panel.chart.series =
                lines.into_iter().map(|(id, name, runs)| Series::new(id, name, runs)).collect();
            group.panels.push(panel);
        };
    if let Some(samples) = &numbers.samples {
        let own = samples.lines(&Key::Node(name.into()));
        let frame = samples.frame(&own);
        let each: Vec<_> =
            pods.iter().map(|pod| (named(pod), samples.lines(&Key::Pod(pod.clone())))).collect();
        for resource in BOTH {
            let line = |((id, name), lines): &((String, String), Lines)| {
                let runs = at_times_of(&own.cpu, lines.of(resource), frame.step() * 5 / 2);
                (id.clone(), name.clone(), runs)
            };
            stack(&frame, resource, each.iter().map(line).collect());
        }
    } else if let Some(read) = numbers.read() {
        for (resource, answer) in BOTH.into_iter().zip(["cpu-of-pods", "memory-of-pods"]) {
            if !read.has(answer) {
                continue;
            }
            let lines = read.named(answer, "", |line| {
                format!("{}/{}", line.label("namespace"), line.label("pod"))
            });
            let (most, others) = largest(lines.into_iter().collect(), LARGEST, |(_, runs)| runs);
            let line = |(id, runs): (String, Runs)| {
                let name = id.split_once('/').map_or(&*id, |(_, name)| name).to_owned();
                (id, name, runs)
            };
            let mut lines: Vec<_> = most.into_iter().map(line).collect();
            if !others.is_empty() {
                let others = sum(others.iter().map(|(_, runs)| runs), read.frame.step());
                lines.push(("(other)".into(), "other".into(), others));
            }
            stack(&read.frame, resource, lines);
        }
        let topics = [Topic::CpuOfPods, Topic::MemoryOfPods];
        group.notes = refusals(Some(&read), &topics);
    }
    group
}

/// A node's own disks and network, as node-exporter has them ([`Later::Machine`]).
pub fn machine(name: &str, numbers: &Numbers) -> Group {
    let id = format!("Node/{name}");
    let mut group = Group { title: Later::Machine.title().into(), ..Group::default() };
    let Some(read) = numbers.read() else { return group };
    let from = From::Prometheus(Some(Source::NodeExporter));
    if read.has("disks") {
        let of = |part| read.named("disks", part, |line| line.label("mountpoint").to_owned());
        let (used, sizes) = (of("used"), of("size"));
        if used.is_empty() {
            group.notes.push("node-exporter has neither / nor /local of this node.".into());
        }
        for (mount, runs) in used {
            let size = sizes.get(&mount).and_then(last).filter(|size| *size > 0.0);
            let newest = last(&runs);
            let frame = read.frame.from(from);
            let mut panel =
                frame.panel(format!("{id}/disk{mount}"), &format!("Disk {mount}"), Unit::Bytes);
            panel.chart.series.push(Series::new("used", "used", runs));
            against(&mut panel, Level::Whole, "size", "size", size);
            let of = size.map(|size| format!(" of {}", Unit::Bytes.say(size)));
            let of = of.unwrap_or_default();
            panel.headline = newest.map(|used| format!("{}{of}", Unit::Bytes.say(used)));
            let part = newest.zip(size).and_then(|(used, size)| percent(used, size));
            panel.chips.extend(
                part.map(|part| Chip { text: format!("{part}% used"), is_alert: part >= 90 }),
            );
            group.panels.push(panel);
        }
    }
    if read.has("node-network") {
        let panel: Panel = network(&id, &read, "node-network", from);
        if panel.chart.is_empty() {
            let note = "node-exporter has no network interface of this node but virtual ones.";
            group.notes.push(note.into());
        } else {
            group.panels.push(panel);
        }
    }
    group.notes.extend(refusals(Some(&read), &[Topic::Disks, Topic::NodeNetwork]));
    group
}
