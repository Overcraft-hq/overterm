//! GPUs, as DCGM's exporter has them: how busy, how full, how much they draw and how hot they
//! are. One that somebody holds and nobody uses is said, for it is paid for.

use std::collections::{BTreeMap, BTreeSet};

use overterm_chart::{Level, Series, Unit, percent};
use overterm_kube_prometheus::answer;
use overterm_kube_prometheus::profile::{GPU_ACTIVE, GpuLabels};
use overterm_kube_prometheus::query::PART;

use super::{Group, against};
use crate::numbers::{Numbers, Read, Runs, last, mean};
use crate::panel::{Chip, From, Panel, within};

/// Whose GPUs they are, by which each has its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Whose {
    Pod,
    Workload,
    Node,
}

/// Never busier than this is idle.
const IDLE: f64 = 0.05;
/// More lines than these nobody can tell apart.
const DRAWN: usize = 12;
const MIB: f64 = 1_048_576.0;

/// A GPU, or a part of one.
#[derive(Default)]
struct Gpu {
    model: String,
    holders: BTreeSet<String>,
    /// By the parts of the answer.
    lines: BTreeMap<&'static str, BTreeMap<i64, f64>>,
}

const PARTS: [&str; 6] = ["busy", "engine", "used", "total", "power", "heat"];

impl Gpu {
    fn runs(&self, part: &str, step: i64) -> Runs {
        let points: Vec<_> =
            self.lines.get(part).into_iter().flatten().map(|(at, value)| (*at, *value)).collect();
        overterm_chart::runs(&points, step)
    }

    /// How busy it was. A part of a GPU has only its engine for that.
    fn busy(&self, step: i64) -> Runs {
        let engine = self.runs("engine", step);
        if engine.is_empty() { self.runs("busy", step) } else { engine }
    }

    /// The most it ever did, of one that somebody holds and nobody uses.
    fn idles_at(&self, step: i64) -> Option<f64> {
        let busy = self.busy(step);
        let values = || busy.iter().flatten().map(|(_, value)| *value);
        let most = values().fold(0.0, f64::max);
        (!self.holders.is_empty() && values().count() > 1 && most <= IDLE).then_some(most)
    }
}

/// `GPU 2`, or `GPU 10` after it.
fn by_number(name: &str) -> (Vec<(String, u64)>, &str) {
    let mut parts = Vec::new();
    let mut rest = name;
    while let Some(at) = rest.find(|c: char| c.is_ascii_digit()) {
        let digits = rest[at..].find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len() - at);
        let number = rest[at..at + digits].parse().unwrap_or(u64::MAX);
        parts.push((rest[..at].to_owned(), number));
        rest = &rest[at + digits..];
    }
    (parts, rest)
}

fn gpus(read: &Read, whose: Whose, labels: &GpuLabels) -> Vec<(String, Gpu)> {
    let mut gpus: BTreeMap<String, Gpu> = BTreeMap::new();
    for line in read.reading.series("gpus") {
        let Some(part) = PARTS.into_iter().find(|part| *part == line.label(PART)) else { continue };
        let index = line.label("gpu");
        let mut name = format!("GPU {}", if index.is_empty() { "?" } else { index });
        let (profile, instance) = (line.label("GPU_I_PROFILE"), line.label("GPU_I_ID"));
        if !profile.is_empty() {
            name += &format!(" · MIG {profile}");
            if !instance.is_empty() {
                name += &format!(" #{instance}");
            }
        }
        let holder = holder(line, whose, labels);
        if whose != Whose::Node {
            name = format!("{} · {name}", holder.as_deref().unwrap_or("pod"));
        }
        let gpu = gpus.entry(name).or_default();
        if gpu.model.is_empty() {
            gpu.model = line.label("modelName").to_owned();
        }
        // The page is of who holds it, even where the exporter doesn't say so.
        let holder = holder.or_else(|| (whose != Whose::Node).then(|| "pod".into()));
        gpu.holders.extend(holder);
        // Held by two in turn it has two lines, and is one GPU.
        let points = gpu.lines.entry(part).or_default();
        for (at, value) in within(line, read.frame.chart()) {
            points.entry(at).and_modify(|known| *known = known.max(value)).or_insert(value);
        }
    }
    let mut gpus: Vec<_> = gpus.into_iter().collect();
    gpus.sort_by(|(a, _), (b, _)| by_number(a).cmp(&by_number(b)));
    gpus
}

/// Who holds the GPU of a line. The exporter that says so doesn't.
fn holder(line: &answer::Series, whose: Whose, labels: &GpuLabels) -> Option<String> {
    let label = |name| Some(line.label(name)).filter(|value| !value.is_empty());
    if whose == Whose::Pod {
        return label(labels.container).map(str::to_owned);
    }
    let pod = label(labels.pod).filter(|pod| !pod.contains("dcgm-exporter"))?;
    let container = line.label(labels.container);
    if ["dcgm-exporter", "nvidia-dcgm-exporter"].contains(&container) {
        return None;
    }
    match (whose, label(labels.namespace)) {
        (Whose::Node, Some(namespace)) => Some(format!("{namespace}/{pod}")),
        _ => Some(pod.to_owned()),
    }
}

/// The group of an object's GPUs; `None` where they weren't asked for.
pub(super) fn group(id: &str, whose: Whose, numbers: &Numbers) -> Option<Group> {
    let read = numbers.read().filter(|read| read.has("gpus"))?;
    let profile = numbers.profile?;
    let labels = profile.gpus.as_ref()?;
    let mut group = Group { title: "GPUs (DCGM exporter)".into(), ..Group::default() };
    let mut all = gpus(&read, whose, labels);
    if all.is_empty() {
        // Most have none.
        return None;
    }
    let step = read.frame.step();
    let mut idle = 0;
    for (name, gpu) in &all {
        let Some(most) = gpu.idles_at(step) else { continue };
        idle += 1;
        let holders: Vec<_> = gpu.holders.iter().map(String::as_str).collect();
        let held = match whose {
            Whose::Node => format!(", held by {},", holders.join(", ")),
            _ => String::new(),
        };
        if idle <= DRAWN {
            group.notes.push(format!(
                "{name}{held} was idle all this time (never above {}): it is held and paid for, \
                 and nobody uses it.",
                Unit::Ratio.say(most)
            ));
        }
    }
    let is_part = |(name, _): &(String, Gpu)| name.contains(" · MIG ");
    let is_unknown = |(_, gpu): &(String, Gpu)| gpu.busy(step).is_empty();
    if all.iter().any(|gpu| is_part(gpu) && is_unknown(gpu)) {
        group.notes.push(format!(
            "How busy a part of a GPU is needs DCGM's profiling metrics ({GPU_ACTIVE})."
        ));
    }
    if all.len() > DRAWN {
        group.notes.push(format!(
            "{} more GPUs aren't drawn: these are the {DRAWN} busiest.",
            all.len() - DRAWN
        ));
        all.sort_by(|(_, a), (_, b)| mean(&b.busy(step)).total_cmp(&mean(&a.busy(step))));
        all.truncate(DRAWN);
        all.sort_by(|(a, _), (b, _)| by_number(a).cmp(&by_number(b)));
    }

    let frame = read.frame.from(From::Gpus);
    let panel = |part: &str, title: &str, unit| {
        let line = |(name, gpu): &(String, Gpu)| {
            let runs = if part == "busy" { gpu.busy(step) } else { gpu.runs(part, step) };
            (!runs.is_empty()).then(|| Series::new(name, name, runs))
        };
        let mut panel = frame.panel(format!("{id}/gpus/{part}"), title, unit);
        panel.chart.series = all.iter().filter_map(line).collect();
        (!panel.chart.series.is_empty()).then_some(panel)
    };
    let newest = |panel: &Panel| -> Vec<f64> {
        panel.chart.series.iter().filter_map(Series::last).collect()
    };
    if let Some(mut panel) = panel("busy", "GPU utilisation", Unit::Ratio) {
        let values = newest(&panel);
        let models: BTreeSet<_> =
            all.iter().map(|(_, gpu)| &*gpu.model).filter(|model| !model.is_empty()).collect();
        let models: Vec<_> = models.into_iter().collect();
        let mut said = vec![format!(
            "{} now",
            Unit::Ratio.say(values.iter().sum::<f64>() / values.len().max(1) as f64)
        )];
        said.extend((!models.is_empty()).then(|| models.join(", ")));
        panel.headline = Some(said.join(" · "));
        let plural = if idle == 1 { "" } else { "s" };
        panel.chips.extend(
            (idle > 0)
                .then(|| Chip { text: format!("{idle} held GPU{plural} idle"), is_alert: true }),
        );
        group.panels.push(panel);
    }
    if let Some(mut panel) = panel("used", "GPU memory", Unit::Bytes) {
        let used: f64 = newest(&panel).iter().sum();
        let count = panel.chart.series.len();
        let is_drawn = |(_, gpu): &&(String, Gpu)| !gpu.runs("used", step).is_empty();
        let sizes: Option<Vec<f64>> =
            all.iter().filter(is_drawn).map(|(_, gpu)| last(&gpu.runs("total", step))).collect();
        let total = sizes.as_ref().map(|sizes| sizes.iter().sum::<f64>());
        // A line for all of them, where they are alike.
        let first = sizes.as_ref().and_then(|sizes| sizes.first().copied());
        let is_like = |first: &f64| sizes.iter().flatten().all(|size| (size - first).abs() < MIB);
        let name = if count == 1 { "total" } else { "total a GPU" };
        against(&mut panel, Level::Whole, "total", name, first.filter(is_like));
        let of = total.map(|total| format!(" of {}", Unit::Bytes.say(total)));
        panel.headline = Some(format!("{}{}", Unit::Bytes.say(used), of.unwrap_or_default()));
        let part = total.and_then(|total| percent(used, total));
        panel.chips.extend(
            part.map(|part| Chip { text: format!("{part}% of total"), is_alert: part >= 95 }),
        );
        group.panels.push(panel);
    }
    if let Some(mut panel) = panel("power", "GPU power", Unit::Watts) {
        panel.now(Some(newest(&panel).iter().sum()));
        group.panels.push(panel);
    }
    if let Some(mut panel) = panel("heat", "GPU temperature", Unit::Celsius) {
        let hottest = newest(&panel).into_iter().fold(f64::MIN, f64::max);
        panel.headline = Some(format!("hottest {}", Unit::Celsius.say(hottest)));
        group.panels.push(panel);
    }
    Some(group)
}
