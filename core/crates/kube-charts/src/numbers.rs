//! Where a page's numbers are from, and its lines as they are read there.

use std::collections::BTreeMap;

use overterm_chart::{Band, Chart, Point, Unit, Window, Zone, runs};
use overterm_kube_metrics::history::{History, Of};
use overterm_kube_metrics::ring::{Key, MINUTES_SPAN, Ring, SPAN};
use overterm_kube_metrics::usage::Usage;
use overterm_kube_prometheus::profile::Profile;
use overterm_kube_prometheus::query::Resource;
use overterm_kube_prometheus::reads::Reading;
use overterm_kube_rows::wire::Now;

use crate::overview::apart;
use crate::panel::{From, Panel, chart_of, part, within};

/// The stretches of a line.
pub(crate) type Runs = Vec<Vec<Point>>;

/// Where the numbers of a page are from. What the samples have is taken from them, for they
/// are newer, and everything else from Prometheus.
#[derive(Clone, Copy, Debug)]
pub struct Numbers<'a> {
    pub samples: Option<Samples<'a>>,
    pub reading: Option<&'a Reading>,
    /// What that Prometheus holds.
    pub profile: Option<&'a Profile>,
    pub zone: Zone,
}

/// What was sampled of a cluster while somebody looked.
#[derive(Clone, Copy, Debug)]
pub struct Samples<'a> {
    pub ring: &'a Ring,
    pub history: &'a History,
    pub back: Back,
    pub now: Now,
}

/// How far back samples are shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Back {
    /// Fifteen minutes, as they came.
    Quarter,
    /// Six hours by the minute: of CPU the mean, of memory the highest.
    SixHours,
}

const MINUTE: i64 = 60_000;

/// What something uses.
#[derive(Clone, Debug, Default)]
pub(crate) struct Lines {
    pub cpu: Runs,
    pub memory: Runs,
}

impl Lines {
    pub fn of(&self, resource: Resource) -> &Runs {
        match resource {
            Resource::Cpu => &self.cpu,
            Resource::Memory => &self.memory,
        }
    }
}

/// How the charts of one source begin: their time, and what is shaded in all of them.
#[derive(Clone, Debug)]
pub(crate) struct Frame {
    chart: Chart,
    from: From,
}

impl Frame {
    pub fn panel(&self, id: String, title: &str, unit: Unit) -> Panel {
        Panel::new(id, Chart { title: title.into(), unit, ..self.chart.clone() }, self.from)
    }

    pub fn from(&self, from: From) -> Self {
        Self { from, ..self.clone() }
    }

    /// How far apart its points are, in milliseconds.
    pub fn step(&self) -> i64 {
        self.chart.step
    }

    pub fn window(&self) -> Window {
        self.chart.window
    }

    pub fn chart(&self) -> &Chart {
        &self.chart
    }

    pub fn shade(&mut self, bands: impl IntoIterator<Item = Band>) {
        self.chart.bands.extend(bands);
    }
}

impl Samples<'_> {
    pub fn window(&self) -> Window {
        let back = match self.back {
            Back::Quarter => SPAN,
            Back::SixHours => MINUTES_SPAN,
        };
        let end = self.now.clock;
        Window { start: end.saturating_sub(back.as_millis() as i64), end }
    }

    pub(crate) fn lines(&self, key: &Key) -> Lines {
        let window = self.window();
        if self.back == Back::SixHours {
            let minutes = self.ring.minutes(key, self.now);
            let of = |of: fn(&overterm_kube_metrics::ring::Minute) -> f64| {
                let points = minutes.iter().filter(|it| window.has(it.at));
                runs(&points.map(|it| (it.at, of(it))).collect::<Vec<_>>(), MINUTE)
            };
            return Lines { cpu: of(|it| it.mean.cpu), memory: of(|it| it.most.memory) };
        }
        let runs = self.ring.runs(key, self.now);
        let of = |of: fn(Usage) -> f64| {
            let points = |run: &Vec<overterm_kube_metrics::ring::Point>| {
                let points = run.iter().filter(|it| window.has(it.at));
                points.map(|it| (it.at, of(it.usage))).collect::<Vec<_>>()
            };
            runs.iter().map(points).filter(|run| !run.is_empty()).collect()
        };
        Lines { cpu: of(|it| it.cpu), memory: of(|it| it.memory) }
    }

    /// The charts of what was sampled as `lines` were.
    pub(crate) fn frame(&self, lines: &Lines) -> Frame {
        let (step, from) = match self.back {
            Back::Quarter => {
                let step = apart(&lines.cpu);
                (step, From::Samples(step / 1_000))
            }
            Back::SixHours => (MINUTE, From::Minutes),
        };
        Frame { chart: Chart::new("", Unit::Count, self.window(), step), from }
    }

    /// A number that an object said of itself.
    pub(crate) fn said(&self, of: &Of, name: &str) -> Runs {
        self.history.line(of, name, self.window().start, self.now)
    }
}

/// What was read of Prometheus, once something was.
#[derive(Clone, Debug)]
pub(crate) struct Read<'a> {
    pub reading: &'a Reading,
    pub frame: Frame,
}

impl<'a> Numbers<'a> {
    pub(crate) fn read(&self) -> Option<Read<'a>> {
        let reading = self.reading.filter(|reading| reading.span.is_some())?;
        let kept_from = self.profile.and_then(|profile| profile.kept_from);
        let chart = chart_of(reading, "", Unit::Count, kept_from, self.zone);
        let from = From::Prometheus(reading.plan.source);
        Some(Read { reading, frame: Frame { chart, from } })
    }
}

impl Read<'_> {
    /// Whether it was answered, be it with nothing.
    pub fn has(&self, id: &str) -> bool {
        self.reading.answers.contains_key(id)
    }

    fn runs(&self, line: &overterm_kube_prometheus::answer::Series) -> Runs {
        runs(&within(line, &self.frame.chart), self.frame.step())
    }

    /// The line of a part that is one; the part of an answer that has none is `""`.
    pub fn line(&self, id: &str, name: &'static str) -> Runs {
        part(self.reading, id, name).next().map(|line| self.runs(line)).unwrap_or_default()
    }

    /// The newest value of a part that is one line.
    pub fn last(&self, id: &str, name: &'static str) -> Option<f64> {
        last(&self.line(id, name))
    }

    /// The lines of a part by what `name` makes of them, those that have points.
    pub fn named(
        &self,
        id: &str,
        name: &'static str,
        by: impl Fn(&overterm_kube_prometheus::answer::Series) -> String,
    ) -> BTreeMap<String, Runs> {
        let mut named = BTreeMap::new();
        for line in part(self.reading, id, name) {
            let (name, runs) = (by(line), self.runs(line));
            if !name.is_empty() && !runs.is_empty() {
                named.entry(name).or_insert(runs);
            }
        }
        named
    }
}

pub(crate) fn last(runs: &Runs) -> Option<f64> {
    runs.last()?.last().map(|(_, value)| *value)
}

/// Nought for what was never measured: by it the largest are found.
pub(crate) fn mean(runs: &Runs) -> f64 {
    let (count, sum) =
        runs.iter().flatten().fold((0, 0.0), |(count, sum), (_, value)| (count + 1, sum + value));
    if count == 0 { 0.0 } else { sum / f64::from(count) }
}

/// All of `lines` at each moment that one of them has.
pub(crate) fn sum<'a>(lines: impl IntoIterator<Item = &'a Runs>, step: i64) -> Runs {
    let mut sums = BTreeMap::new();
    for (at, value) in lines.into_iter().flatten().flatten() {
        *sums.entry(*at).or_insert(0.0) += value;
    }
    runs(&sums.into_iter().collect::<Vec<_>>(), step)
}

/// What `parts` leave of `total` at each of its moments. They were read a moment apart, and
/// less than nothing isn't somebody's.
pub(crate) fn rest<'a>(total: &Runs, parts: impl IntoIterator<Item = &'a Runs>) -> Runs {
    let mut taken = BTreeMap::new();
    for (at, value) in parts.into_iter().flatten().flatten() {
        *taken.entry(*at).or_insert(0.0) += value;
    }
    let left = |(at, value): &Point| (*at, (value - taken.get(at).unwrap_or(&0.0)).max(0.0));
    total.iter().map(|run| run.iter().map(left).collect()).collect()
}

/// `line` at the moments of `total`: what it was last, if that isn't longer ago than
/// `longest`. Nodes are looked at each at its own time, and what is stacked needs the same.
pub(crate) fn at_times_of(total: &Runs, line: &Runs, longest: i64) -> Runs {
    let points: Vec<Point> = line.iter().flatten().copied().collect();
    let at_time = |(at, _): &Point| {
        let before = points.partition_point(|(its, _)| its <= at).checked_sub(1)?;
        let (its, value) = points[before];
        (at.saturating_sub(its) <= longest).then_some((*at, value))
    };
    let runs = total.iter().map(|run| run.iter().filter_map(at_time).collect::<Vec<_>>());
    runs.filter(|run| !run.is_empty()).collect()
}
