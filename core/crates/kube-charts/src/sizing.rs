//! What containers should ask for, beside what they ask for now.
//!
//! It is advice: nothing here changes anything.

use std::collections::BTreeMap;

use overterm_chart::{Unit, Window, Zone, csv_cell};
use overterm_kube_metrics::objects::{Container, Share};
use overterm_kube_metrics::usage;
use overterm_kube_prometheus::overview::Source;
use overterm_kube_prometheus::reads::Reading;
use overterm_kube_prometheus::sizing::{
    Figures, Row as Spare, cpu_request, figures, memory_request, said,
};
use overterm_kube_prometheus::span::Span;

use crate::panel::window;

const MEGA: f64 = 1_048_576.0;

/// What stands under every card.
pub const ADVICE: &str = "Advice only: nothing is changed. Requests are per pod: each pod's own \
                          usage, and of those the highest.";

/// What a container should ask for and may have: CPU in cores, memory in bytes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Suggestion {
    pub container: String,
    /// Its request. No limit is suggested: it would only make it slower.
    pub cpu: Option<f64>,
    /// Its request and its limit.
    pub memory: Option<f64>,
}

impl Suggestion {
    pub fn of(figures: &Figures) -> Self {
        Self {
            container: figures.container.clone(),
            cpu: figures.cpu_p95.map(cpu_request),
            memory: figures.memory_max.map(memory_request),
        }
    }
}

/// A CPU as a manifest has it: `245m`.
pub fn cpu_quantity(cores: f64) -> String {
    format!("{}m", (cores * 1_000.0).round() as i64)
}

/// A memory as a manifest has it, no less than it is: `46Mi`.
pub fn memory_quantity(bytes: f64) -> String {
    format!("{}Mi", (bytes / MEGA).ceil() as i64)
}

/// What was read of a pod or a workload, beside what its containers ask for.
#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    /// `Sizing · 7 days · per pod · recording rules · by owner`.
    pub title: String,
    pub containers: Vec<Sized>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sized {
    pub name: String,
    pub cpu: Option<Measure>,
    pub memory: Option<Measure>,
    /// Even the highest is too little, and why.
    pub note: Option<String>,
}

/// One of the two, as bars that are held against what is asked for.
#[derive(Clone, Debug, PartialEq)]
pub struct Measure {
    pub title: &'static str,
    pub unit: Unit,
    /// `p95`, and how much that is.
    pub bars: Vec<(&'static str, f64)>,
    pub request: Option<f64>,
    pub limit: Option<f64>,
    pub suggested: f64,
    /// How the suggestion was made.
    how: &'static str,
}

/// As `kubectl top` says it, for that is what a request is compared with.
fn say(unit: Unit, value: f64) -> String {
    if unit == Unit::Cores { usage::cpu(value) } else { usage::memory(value) }
}

impl Measure {
    /// `suggested request ≈ p95 × 1.15 = 245m`.
    pub fn suggestion(&self) -> String {
        format!("suggested {} = {}", self.how, say(self.unit, self.suggested))
    }

    /// `now: request 1000m · limit none`.
    pub fn now(&self) -> String {
        let or_none = |of: Option<f64>| of.map_or("none".into(), |value| say(self.unit, value));
        format!("now: request {} · limit {}", or_none(self.request), or_none(self.limit))
    }

    /// What the longest bar is long.
    pub fn longest(&self) -> f64 {
        let beside = [self.request, self.limit, Some(self.suggested)].into_iter().flatten();
        self.bars.iter().map(|(_, value)| *value).chain(beside).fold(1e-9, f64::max)
    }
}

impl std::fmt::Display for Measure {
    /// `CPU p50 100m, p95 200m, suggested …, now: …`, for who can't see the bars.
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let bars =
            self.bars.iter().map(|(name, value)| format!("{name} {}", say(self.unit, *value)));
        let bars = bars.collect::<Vec<_>>().join(", ");
        write!(f, "{} {bars}, {}, {}.", self.title, self.suggestion(), self.now())
    }
}

impl std::fmt::Display for Sized {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{}:", self.name)?;
        for measure in [&self.cpu, &self.memory].into_iter().flatten() {
            write!(f, " {measure}")?;
        }
        self.note.iter().try_for_each(|note| write!(f, " {note}"))
    }
}

fn sort<T>(all: &mut [T], containers: &[Container], name: fn(&T) -> &str) {
    all.sort_by_key(|one| {
        let at = containers.iter().position(|container| container.name == name(one));
        (at.unwrap_or(usize::MAX), name(one).to_owned())
    });
}

impl Card {
    /// `containers`: what its pod asks for, or the template of its pods, in that order.
    /// `ran_out`: when each last ran out of memory, as the pods themselves say it, in
    /// milliseconds since 1970. `None` while nothing was read.
    pub fn new(
        reading: &Reading,
        containers: &[Container],
        ran_out: &BTreeMap<String, i64>,
        zone: Zone,
    ) -> Option<Self> {
        let span = reading.span?;
        let mut title = format!("Sizing · {} · per pod", said(&span));
        title.push_str(match reading.plan.source {
            Some(Source::Rules) => " · recording rules",
            Some(_) => " · cAdvisor",
            None => "",
        });
        title.extend(reading.plan.by.map(|by| format!(" · {by}")));
        let mut all = figures(reading);
        sort(&mut all, containers, |one| &one.container);
        let sized = |figures: &Figures| {
            let spec = containers.iter().find(|container| container.name == figures.container);
            let of = |share: fn(&Container) -> Share, of: fn(Share) -> Option<f64>| {
                spec.and_then(|spec| of(share(spec)))
            };
            let suggestion = Suggestion::of(figures);
            let bars = |all: &[(&'static str, Option<f64>)]| {
                all.iter().filter_map(|(name, value)| Some((*name, (*value)?))).collect()
            };
            let cpu = suggestion.cpu.map(|suggested| Measure {
                title: "CPU",
                unit: Unit::Cores,
                bars: bars(&[
                    ("p50", figures.cpu_p50),
                    ("p95", figures.cpu_p95),
                    ("max", figures.cpu_max),
                ]),
                request: of(|it| it.asks, |it| it.cpu),
                limit: of(|it| it.may, |it| it.cpu),
                suggested,
                how: "request ≈ p95 × 1.15",
            });
            let memory = suggestion.memory.map(|suggested| Measure {
                title: "Memory",
                unit: Unit::Bytes,
                bars: bars(&[("p95", figures.memory_p95), ("max", figures.memory_max)]),
                request: of(|it| it.asks, |it| it.memory),
                limit: of(|it| it.may, |it| it.memory),
                suggested,
                how: "request and limit ≈ max × 1.15",
            });
            let note = note(figures, ran_out.get(&figures.container).copied(), &span, zone);
            Sized { name: figures.container.clone(), cpu, memory, note }
        };
        Some(Self { title, containers: all.iter().map(sized).collect() })
    }
}

/// That a container ran out of memory while it was read. When, only its pod's object says;
/// where that is another time than this it isn't said at all.
fn note(figures: &Figures, at: Option<i64>, span: &Span, zone: Zone) -> Option<String> {
    let when = match at {
        Some(at) => {
            let Window { start, end } = window(span);
            // Two clocks needn't be the same.
            let is_in_it = (start..=end.saturating_add(60_000)).contains(&at);
            let is_today = zone.day(at) == zone.day(end);
            let day = if is_today { String::new() } else { format!("{}, ", zone.day(at)) };
            is_in_it.then(|| format!("OOMKilled at {day}{}", zone.clock(at)))?
        }
        None if figures.ran_out => "A pod's last end was OOMKilled".into(),
        None => return None,
    };
    Some(format!("{when}; the max understates the need."))
}

/// What each container should ask for, in the order of `containers`. Those of which nothing
/// is known are left out.
pub fn suggestions(reading: &Reading, containers: &[Container]) -> Vec<Suggestion> {
    let all = figures(reading);
    let mut all: Vec<_> = all.iter().map(Suggestion::of).collect();
    all.retain(|one| one.cpu.is_some() || one.memory.is_some());
    sort(&mut all, containers, |one| &one.container);
    all
}

/// The suggestions as a manifest has them, to paste under a template's containers. A CPU limit
/// that a container has stays, and it is said if that is too little now.
pub fn manifest(suggestions: &[Suggestion], containers: &[Container], span: &Span) -> String {
    let mut lines = vec![
        format!(
            "# Sizing's suggestion over {}, per pod: CPU request p95 × 1.15, memory request and \
             limit max × 1.15.",
            said(span)
        ),
        "# Each container's resources, to merge into the workload's template (a pod's own spec \
         is made again from it)."
            .into(),
        "containers:".into(),
    ];
    for one in suggestions {
        lines.push(format!("  - name: {}", scalar(&one.container)));
        lines.push("    resources:".into());
        let memory = one.memory.map(|memory| format!("memory: {}", memory_quantity(memory)));
        let cpu = one.cpu.map(|cpu| format!("cpu: {}", cpu_quantity(cpu)));
        let spec = containers.iter().find(|container| container.name == one.container);
        let limit = spec.and_then(|spec| spec.may.cpu).map(|limit| {
            let is_under = one.cpu.is_some_and(|cpu| cpu > limit);
            let more = if is_under { " — under the suggested request: raise it too" } else { "" };
            format!("cpu: {}  # as it is{more}", cpu_quantity(limit))
        });
        for (title, of) in [("requests", [cpu, memory.clone()]), ("limits", [limit, memory])] {
            let of: Vec<_> = of.into_iter().flatten().collect();
            if !of.is_empty() {
                lines.push(format!("      {title}:"));
                lines.extend(of.iter().map(|line| format!("        {line}")));
            }
        }
    }
    lines.join("\n") + "\n"
}

/// A name as YAML reads it as that name: it is Prometheus' word, which may be anything.
fn scalar(name: &str) -> String {
    let is_word = ["true", "false", "null", "yes", "no", "on", "off", "y", "n"].contains(&name);
    let is_plain = name.starts_with(|c: char| c.is_ascii_lowercase())
        && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if is_plain && !is_word {
        return name.into();
    }
    let mut quoted = String::from('"');
    for c in name.chars() {
        match c {
            '"' | '\\' => quoted.extend(['\\', c]),
            c if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}' | '\u{feff}') => {
                quoted.push_str(&format!("\\u{:04x}", u32::from(c)));
            }
            c => quoted.push(c),
        }
    }
    quoted + "\""
}

/// By what a namespace's rows are sorted, the one that asks for the most too much first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Order {
    #[default]
    Cpu,
    Memory,
}

impl Order {
    pub fn sort(self, rows: &mut [Spare]) {
        overterm_kube_prometheus::sizing::sort(
            rows,
            match self {
                Self::Cpu => Spare::cpu_spare,
                Self::Memory => Spare::memory_spare,
            },
        );
    }
}

/// `deployment/api`, or the pod's own name for one that is nobody's.
pub fn name(row: &Spare) -> String {
    match &*row.kind {
        "" => row.workload.clone(),
        kind => format!("{}/{}", kind.to_lowercase(), row.workload),
    }
}

/// How much more they ask for than they need, all that ask for too much.
pub fn too_much(rows: &[Spare]) -> Option<String> {
    let of = |spare: fn(&Spare) -> Option<f64>| {
        rows.iter().filter_map(spare).filter(|spare| *spare > 0.0).fold(0.0, |a, b| a + b)
    };
    let (cpu, memory) = (of(Spare::cpu_spare), of(Spare::memory_spare));
    let said = (usage::cpu(cpu), usage::memory(memory));
    (cpu > 0.0 || memory > 0.0)
        .then(|| format!("Requested over need, where over: CPU {}, memory {}.", said.0, said.1))
}

/// The rows for a spreadsheet, as they are sorted: CPU in cores and memory in bytes.
pub fn csv(rows: &[Spare]) -> String {
    let mut out = String::from(
        "workload,kind,container,pods,cpu_request,cpu_p95,cpu_suggested,cpu_over_need,\
         memory_request,memory_max,memory_suggested,memory_over_need\n",
    );
    for row in rows {
        let cores = [row.cpu_asked, row.cpu_p95, row.cpu_p95.map(cpu_request), row.cpu_spare()];
        let bytes = [
            row.memory_asked,
            row.memory_max,
            row.memory_max.map(memory_request),
            row.memory_spare(),
        ];
        let number = |digits: usize| {
            move |value: Option<f64>| value.map(|it| format!("{it:.digits$}")).unwrap_or_default()
        };
        let mut cells =
            vec![csv_cell(&row.workload), csv_cell(&row.kind), csv_cell(&row.container)];
        cells.push(row.pods.to_string());
        cells.extend(cores.map(number(3)));
        cells.extend(bytes.map(number(0)));
        out += &(cells.join(",") + "\n");
    }
    out
}
