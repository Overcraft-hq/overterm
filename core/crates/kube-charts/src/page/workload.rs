//! A workload: its pods together and the largest of them, its revisions, its replicas.

use std::collections::BTreeMap;

use overterm_chart::{Level, Series, Unit};
use overterm_kube_metrics::history::Of;
use overterm_kube_metrics::objects::{Scaler, Template, together};
use overterm_kube_metrics::ring::{Key, PodKey, WorkloadKey};
use overterm_kube_prometheus::page::Topic;
use overterm_kube_prometheus::query::Resource;

use super::whole::{Whole, largest};
use super::{BOTH, Group, Page, against, gpus, refusals, restarts, scaler, shares};
use super::{title, topic, unit};
use crate::numbers::{Frame, Numbers, Read, Runs, last, sum};
use crate::panel::{From, Panel};

/// How many pods are drawn each by itself.
const LARGEST: usize = 5;
/// Of more pods than these only the sum is sampled.
const SAMPLED: usize = 50;
/// More lines than these nobody can tell apart.
const LINES: usize = 12;

/// Whose page it is, and what is known of it.
#[derive(Clone, Copy, Debug)]
pub struct Workload<'a> {
    pub of: &'a WorkloadKey,
    pub template: &'a Template,
    /// Its pods, as they were sampled last.
    pub pods: &'a [PodKey],
    /// What its revisions are called, by the hash that their pods have.
    pub revisions: &'a BTreeMap<String, String>,
    pub scaler: Option<ScaledBy<'a>>,
    /// How the person wants to see it.
    pub view: Option<View>,
}

/// The autoscaler of a workload, and how it stood last.
#[derive(Clone, Copy, Debug)]
pub struct ScaledBy<'a> {
    pub name: &'a str,
    pub stands: Option<&'a Scaler>,
}

/// How a workload's usage is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum View {
    /// Its pods upon each other, against what all of them ask for.
    Total,
    /// Each by itself, against what one asks for.
    EachPod,
}

impl View {
    /// What is shown of so many pods unless somebody wants it otherwise.
    pub fn usual(pods: usize) -> Self {
        if pods <= LARGEST { Self::EachPod } else { Self::Total }
    }
}

pub fn workload(workload: &Workload, numbers: &Numbers) -> Page {
    let Workload { of, template, pods, .. } = workload;
    let id = format!("{}/{}/{}", of.kind, of.namespace, of.name);
    let read = numbers.read();
    let replicas = template.replicas.max(0) as f64;
    let mut group = Group { title: of.kind.to_string(), ..Group::default() };
    let (frame, wholes, view) = if let Some(samples) = &numbers.samples {
        let total = samples.lines(&Key::Workload((*of).clone()));
        let is_too_many = pods.len() > SAMPLED;
        let each = pods.iter().filter(|_| !is_too_many);
        let each = each.map(|pod| (&*pod.name, samples.lines(&Key::Pod(pod.clone()))));
        // The same pods in both charts, so that they can be told apart.
        let (each, others) = largest(each.collect(), LARGEST, |(_, lines)| &lines.cpu);
        let frame = samples.frame(&total);
        let wholes = BOTH.map(|resource| {
            let part = |(name, lines): &(&str, crate::numbers::Lines)| {
                ((*name).to_owned(), (*name).to_owned(), lines.of(resource).clone())
            };
            Whole {
                total: total.of(resource).clone(),
                largest: each.iter().map(part).collect(),
                has_more: !others.is_empty(),
            }
        });
        let view = match is_too_many {
            true => {
                let note =
                    format!("More than {SAMPLED} pods: all of them together, and none by itself.");
                group.notes.push(note);
                View::Total
            }
            false => workload.view.unwrap_or(View::usual(pods.len())),
        };
        let wholes = match view {
            View::Total => wholes.map(|whole| whole.aligned(frame.step() * 5 / 2)),
            View::EachPod => wholes,
        };
        (frame, wholes, view)
    } else if let Some(read) = &read {
        let wholes = BOTH.map(|resource| of_reading(read, resource, replicas));
        let view = workload.view.unwrap_or(View::usual(replicas as usize));
        (read.frame.clone(), wholes, view)
    } else {
        return Page::default();
    };
    for (resource, whole) in BOTH.into_iter().zip(&wholes) {
        let mut panel = panel_of(workload, &frame, &id, resource, whole, view);
        if numbers.samples.is_none() {
            let refused = &read.as_ref().map(|read| &read.reading.plan.refused);
            panel.why = refused.and_then(|refused| refused.get(&topic(resource)).cloned());
        }
        group.panels.push(panel);
    }
    group.panels.extend(revisions(workload, numbers, &frame, read.as_ref(), &id));
    group.panels.extend(replicas_of(workload, numbers, &frame, read.as_ref(), &id));
    group.panels.extend(read.as_ref().and_then(|read| restarts(&id, read)));
    group.notes.extend(refusals(
        read.as_ref(),
        &[Topic::Revisions, Topic::Replicas, Topic::Restarts, Topic::Gpus],
    ));
    let asks = &template.containers;
    if replicas > 0.0 && asks.iter().any(|it| it.asks.cpu.is_none() || it.asks.memory.is_none()) {
        group.notes.push(
            "One of its containers doesn't say what it asks for, so what all of them ask for \
             isn't known."
                .into(),
        );
    }
    let mut page = Page { groups: vec![group] };
    page.groups.extend(gpus::group(&id, gpus::Whose::Workload, numbers));
    if let Some(ScaledBy { name, stands }) = workload.scaler {
        let of = PodKey::new(&of.namespace, name);
        let mut group = scaler(&of, stands, numbers).groups.remove(0);
        if !group.panels.is_empty() || !group.notes.is_empty() {
            group.title = format!("Autoscaler {name}");
            page.groups.push(group);
        }
    }
    page
}

fn of_reading(read: &Read, resource: Resource, replicas: f64) -> Whole {
    let id = if resource == Resource::Cpu { "cpu-largest" } else { "memory-largest" };
    let mut each = read.named(id, "", |line| line.label("pod").to_owned());
    let names = read.reading.ranking.names(topic(resource)).unwrap_or_default();
    let part = |name: &String| Some((name.clone(), name.clone(), each.remove(name)?));
    let mut largest: Vec<_> = names.iter().filter_map(part).collect();
    if largest.len() == 1 && replicas <= 1.0 {
        // It is all there is, or all but its predecessors.
        largest.clear();
    }
    let has_more = replicas > largest.len() as f64;
    Whole { total: read.line(resource.name(), ""), largest, has_more }
}

fn panel_of(
    workload: &Workload,
    frame: &Frame,
    id: &str,
    resource: Resource,
    whole: &Whole,
    view: View,
) -> Panel {
    let template = workload.template;
    let mut panel =
        frame.panel(format!("{id}/{}", resource.name()), title(resource), unit(resource));
    match view {
        View::EachPod if !whole.largest.is_empty() => whole.each(&mut panel),
        _ => whole.stack(&mut panel),
    }
    let [asks, may] = [false, true].map(|is_limit| {
        together(&template.containers, |container| {
            let share = if is_limit { container.may } else { container.asks };
            if resource == Resource::Cpu { share.cpu } else { share.memory }
        })
    });
    let replicas = template.replicas.max(0);
    let of_all = |one: Option<f64>| one.map(|one| one * replicas as f64);
    if view == View::EachPod || replicas > 0 {
        let (suffix, of): (_, &dyn Fn(Option<f64>) -> Option<f64>) = match view {
            View::EachPod => (" a pod".into(), &|one| one),
            View::Total => (format!(" × {replicas}"), &of_all),
        };
        against(&mut panel, Level::Wanted, "request", format!("request{suffix}"), of(asks));
        against(&mut panel, Level::Limit, "limit", format!("limit{suffix}"), of(may));
    }
    let newest = last(&whole.total);
    panel.headline = newest.map(|value| format!("total {}", unit(resource).say(value)));
    panel.chips = shares(resource, newest, of_all(asks), of_all(may));
    panel
}

/// The CPU of each revision's pods.
fn revisions(
    workload: &Workload,
    numbers: &Numbers,
    frame: &Frame,
    read: Option<&Read>,
    id: &str,
) -> Option<Panel> {
    let of = workload.of;
    let mut lines: Vec<(String, Runs)> = match (&numbers.samples, read) {
        (Some(samples), _) => {
            let hash = |key: &Key| match key {
                Key::Revision(its, hash) if its == of => Some(hash.to_string()),
                _ => None,
            };
            let hashes = samples.ring.pages(samples.now).filter_map(hash);
            let line = |hash: String| {
                let runs = samples.lines(&Key::Revision(of.clone(), (&*hash).into())).cpu;
                (hash, runs)
            };
            hashes.map(line).filter(|(_, runs)| !runs.is_empty()).collect()
        }
        (None, Some(read)) => {
            let name = |line: &overterm_kube_prometheus::answer::Series| {
                line.label("replicaset").to_owned()
            };
            read.named("revisions", "", name).into_iter().collect()
        }
        _ => return None,
    };
    // A ReplicaSet is called after its Deployment and the hash.
    let hash_of = |name: &str| {
        let hash = name.strip_prefix(&*of.name).and_then(|rest| rest.strip_prefix('-'));
        hash.unwrap_or(name).to_owned()
    };
    lines.iter_mut().for_each(|(name, _)| *name = hash_of(name));
    let count = lines.len();
    if count == 0 {
        return None;
    }
    let (mut lines, others) = largest(lines, LINES, |(_, runs)| runs);
    lines.sort_by(|(a, _), (b, _)| a.cmp(b));
    let mut panel = frame.panel(format!("{id}/revisions"), "CPU by revision", Unit::Cores);
    for (hash, runs) in lines {
        let name = workload.revisions.get(&hash).cloned();
        let name = name.unwrap_or_else(|| format!("rev {hash}"));
        panel.chart.series.push(Series::new(hash, name, runs));
    }
    if !others.is_empty() {
        let others = sum(others.iter().map(|(_, runs)| runs), frame.step());
        panel.chart.series.push(Series::new("(other)", "other", others));
    }
    panel.headline = Some(format!("{count} revision{}", if count == 1 { "" } else { "s" }));
    Some(panel)
}

/// How many it has, wants and lacks; of a Job, how its pods went.
fn replicas_of(
    workload: &Workload,
    numbers: &Numbers,
    frame: &Frame,
    read: Option<&Read>,
    id: &str,
) -> Option<Panel> {
    let of = workload.of;
    let key = Of::Replicas(of.clone());
    let is_job = &*of.kind == "Job";
    let names: &[_] = match is_job {
        true => &["active", "succeeded", "failed"],
        false => &["available", "unavailable", "desired"],
    };
    let (frame, mut lines): (_, Vec<(&str, Runs)>) = match (&numbers.samples, read) {
        (Some(samples), _) => {
            let line = |name: &&'static str| (*name, samples.said(&key, name));
            (frame.from(From::Status), names.iter().map(line).collect())
        }
        (None, Some(read)) => {
            let line = |name: &&'static str| (*name, read.line("replicas", name));
            (read.frame.from(From::States), names.iter().map(line).collect())
        }
        _ => return None,
    };
    if let [(_, available), (_, lacks), (_, desired)] = &mut lines[..]
        && !is_job
        && lacks.is_empty()
        && !available.is_empty()
    {
        // A StatefulSet doesn't say it.
        let has: BTreeMap<i64, f64> = available.iter().flatten().copied().collect();
        let lack = |(at, wants): &(i64, f64)| Some((*at, (wants - has.get(at)?).max(0.0)));
        let points: Vec<_> = desired.iter().flatten().filter_map(lack).collect();
        *lacks = overterm_chart::runs(&points, frame.step());
    }
    if lines.iter().all(|(_, runs)| runs.is_empty()) {
        return None;
    }
    let title = if is_job { "Pods" } else { "Replicas" };
    let mut panel = frame.panel(format!("{id}/replicas"), title, Unit::Count);
    panel.chart.is_stepped = true;
    for (name, runs) in lines {
        if name != "desired" {
            panel.chart.series.push(Series::new(name, name, runs));
        } else if !runs.is_empty() {
            let role = overterm_chart::Role::Level(Level::Guide);
            panel.chart.series.push(Series { role, ..Series::new(name, name, runs) });
        }
    }
    let stands = workload.scaler.and_then(|scaler| scaler.stands);
    let bounds = stands.map(|stands| (stands.least as f64, stands.most as f64));
    let last = |part| read.and_then(|read| read.last("scaler", part));
    let bounds = bounds.or_else(|| last("min").zip(last("max")));
    against(&mut panel, Level::Usable, "scaler-min", "HPA min", bounds.map(|(least, _)| least));
    against(&mut panel, Level::Limit, "scaler-max", "HPA max", bounds.map(|(_, most)| most));
    Some(panel)
}
