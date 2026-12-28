//! A namespace: the workloads that use the most in it, its quota, and how its pods are.

use overterm_chart::{Level, Role, Series, Unit};
use overterm_kube_metrics::history::Of;
use overterm_kube_metrics::objects::{Phase, Quota};
use overterm_kube_metrics::ring::Key;
use overterm_kube_prometheus::page::{Topic, kind};
use overterm_kube_prometheus::query::Resource;

use super::whole::{Whole, largest};
use super::{BOTH, Group, Page, against, refusals, share, title, topic, unit};
use crate::numbers::{Lines, Numbers, Read, Runs, last};
use crate::panel::{Chip, From};

/// How many workloads are drawn each by itself.
const LARGEST: usize = 8;

/// A namespace's page. `quota`: what its pods may ask for, once that was read; an empty one
/// says that there is none.
pub fn namespace(name: &str, quota: Option<&Quota>, numbers: &Numbers) -> Page {
    let id = format!("Namespace/{name}");
    let read = numbers.read();
    let (frame, wholes) = if let Some(samples) = &numbers.samples {
        let total = samples.lines(&Key::Namespace(name.into()));
        let owner = |key: &Key| match key {
            Key::Share { namespace, owner } if **namespace == *name => {
                Some((owner.to_string(), samples.lines(key)))
            }
            _ => None,
        };
        let each: Vec<_> = samples.ring.pages(samples.now).filter_map(owner).collect();
        let is_there = |(_, lines): &(String, Lines)| !lines.cpu.is_empty();
        let mut each: Vec<_> = each.into_iter().filter(is_there).collect();
        // Those that use as much as each other stay in one order.
        each.sort_by(|(a, _), (b, _)| a.cmp(b));
        let (each, others) = largest(each, LARGEST, |(_, lines)| &lines.cpu);
        let frame = samples.frame(&total);
        let wholes = BOTH.map(|resource| {
            let part = |(owner, lines): &(String, Lines)| {
                (owner.clone(), name_of(owner), lines.of(resource).clone())
            };
            let whole = Whole {
                total: total.of(resource).clone(),
                largest: each.iter().map(part).collect(),
                has_more: !others.is_empty(),
            };
            whole.aligned(frame.step() * 5 / 2)
        });
        (frame, wholes)
    } else if let Some(read) = &read {
        (read.frame.clone(), BOTH.map(|resource| of_reading(read, resource)))
    } else {
        return Page::default();
    };
    let mut group = Group { title: "Namespace".into(), ..Group::default() };
    let mut has_quota = quota.is_none_or(|quota| quota.cpu.or(quota.memory).is_some());
    for (resource, whole) in BOTH.into_iter().zip(&wholes) {
        let mut panel =
            frame.panel(format!("{id}/{}", resource.name()), title(resource), unit(resource));
        whole.stack(&mut panel);
        let over_time = read.as_ref().filter(|_| numbers.samples.is_none());
        let of = |kind| over_time.map(|read| of_quota(read, resource, kind)).unwrap_or_default();
        let (hard, used) = (of("hard"), of("used"));
        let held = quota.and_then(|quota| match resource {
            Resource::Cpu => quota.cpu,
            Resource::Memory => quota.memory,
        });
        let (may, has) = if hard.is_empty() {
            let (may, has) = (held.map(|held| held.may), held.and_then(|held| held.has));
            against(&mut panel, Level::Quota, "quota", "quota (requests)", may);
            against(&mut panel, Level::Guide, "quota-used", "quota used", has);
            (may, has)
        } else {
            has_quota = true;
            let last = (last(&hard), last(&used));
            for (id, name, level, runs) in [
                ("quota", "quota (requests)", Level::Quota, hard),
                ("quota-used", "quota used", Level::Guide, used),
            ] {
                if !runs.is_empty() {
                    let role = Role::Level(level);
                    panel.chart.series.push(Series { role, ..Series::new(id, name, runs) });
                }
            }
            last
        };
        panel.chips.extend(share("requests % of quota", has, may, 90));
        if let Some(read) = over_time {
            // It is a mean over all of the time, and there is one of it.
            let mut idle = crate::panel::part(read.reading, "idle", resource.name());
            let idle = idle.next().and_then(|line| line.last());
            let idle = idle.filter(|idle| idle.is_finite() && *idle > 0.0);
            panel.chips.extend(idle.map(|idle| {
                let idle = unit(resource).say(idle);
                Chip::new(format!("requested but idle: {idle} on average"))
            }));
            panel.why = read.reading.plan.refused.get(&topic(resource)).cloned();
        }
        let newest = last(&whole.total);
        panel.headline = newest.map(|value| format!("total {}", unit(resource).say(value)));
        group.panels.push(panel);
    }
    let phases = match (&numbers.samples, &read) {
        (Some(samples), _) => {
            let key = Of::Phases(name.into());
            let line = |phase: Phase| samples.said(&key, &phase.to_string());
            Some((frame.from(From::Status), Phase::ALL.map(line)))
        }
        (None, Some(read)) => {
            let mut by = read.named("phases", "", |line| line.label("phase").to_owned());
            let line = |phase: Phase| by.remove(&phase.to_string()).unwrap_or_default();
            Some((frame.from(From::States), Phase::ALL.map(line)))
        }
        _ => None,
    };
    if let Some((frame, lines)) = phases {
        let has_any = |runs: &Runs| runs.iter().flatten().any(|(_, count)| *count > 0.0);
        let lines = Phase::ALL.into_iter().zip(lines).filter(|(_, runs)| has_any(runs));
        let series = lines.map(|(phase, runs)| {
            let name = phase.to_string();
            Series::new(name.clone(), name, runs)
        });
        let mut panel = frame.panel(format!("{id}/phases"), "Pods by phase", Unit::Count);
        panel.chart.series = series.collect();
        (panel.chart.is_stacked, panel.chart.is_stepped) = (true, true);
        if !panel.chart.series.is_empty() {
            group.panels.push(panel);
        }
    }
    group.notes = refusals(read.as_ref(), &[Topic::Phases, Topic::Quota, Topic::Idle]);
    if !has_quota {
        group.notes.push("No ResourceQuota on requests here.".into());
    }
    Page { groups: vec![group] }
}

/// `web` of `Deployment/web`.
fn name_of(owner: &str) -> String {
    owner.split_once('/').map_or(owner, |(_, name)| name).to_owned()
}

fn of_reading(read: &Read, resource: Resource) -> Whole {
    let id = if resource == Resource::Cpu { "cpu-largest" } else { "memory-largest" };
    let mut each = read.named(id, "", |line| match line.label("workload") {
        "" => String::new(),
        name => format!("{}/{name}", kind(line.label("workload_type"))),
    });
    let names = read.reading.ranking.names(topic(resource)).unwrap_or_default();
    let part = |owner: &String| Some((owner.clone(), name_of(owner), each.remove(owner)?));
    let largest = names.iter().filter_map(part).collect();
    Whole { total: read.line(resource.name(), ""), largest, has_more: false }
}

/// `requests.cpu` is what is meant by `cpu` alone.
fn of_quota(read: &Read, resource: Resource, kind: &str) -> Runs {
    let mut lines = read.named("quota", "", |line| match line.label("type") == kind {
        true => line.label("resource").to_owned(),
        false => String::new(),
    });
    let name = resource.name();
    lines.remove(&format!("requests.{name}")).or_else(|| lines.remove(name)).unwrap_or_default()
}
