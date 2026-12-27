use std::fmt;

use overterm_chart::{Band, Chart, Level, Point, Series, Unit, Window, Zone, runs};
use overterm_kube_prometheus::answer::Series as Line;
use overterm_kube_prometheus::overview::Source;
use overterm_kube_prometheus::query::PART;
use overterm_kube_prometheus::reads::Reading;
use overterm_kube_prometheus::span::Span;

/// A chart with what stands around it.
#[derive(Clone, Debug, PartialEq)]
pub struct Panel {
    /// The same for the same chart, from wherever its numbers are.
    pub id: String,
    pub chart: Chart,
    /// Its newest value: `1200m now`.
    pub headline: Option<String>,
    pub chips: Vec<Chip>,
    pub from: From,
    /// Why there is no line, or not all of it.
    pub why: Option<String>,
}

/// What a value means, in a word or two.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chip {
    pub text: String,
    /// Somebody should do something.
    pub is_alert: bool,
}

/// Where the numbers of a chart are from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum From {
    /// metrics-server, every so many seconds while somebody looked.
    Samples(i64),
    Prometheus(Option<Source>),
    /// The kubelet's word on a volume, through Prometheus.
    Kubelet,
    /// metrics-server by the minute: of CPU the mean, of memory the highest.
    Minutes,
    /// What an object says of itself, read while somebody looked.
    Status,
    /// What objects say of themselves, from kube-state-metrics through Prometheus.
    States,
    /// DCGM's exporter, through Prometheus.
    Gpus,
    /// What a person asked Prometheus themselves.
    Saved,
}

impl fmt::Display for From {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Self::Samples(every) => {
                return write!(f, "metrics-server, sampled every {every} s while shown");
            }
            Self::Prometheus(None) => "Prometheus",
            Self::Prometheus(Some(Source::Rules)) => {
                "Prometheus, recording rules (means of 5 minutes)"
            }
            Self::Prometheus(Some(Source::NodeExporter)) => "Prometheus, node-exporter",
            Self::Prometheus(Some(Source::Containers)) => "Prometheus, cAdvisor",
            Self::Kubelet => "Prometheus, the kubelet's volume stats",
            Self::Minutes => "metrics-server, by the minute (CPU the mean, memory the highest)",
            Self::Status => "the cluster's objects, read while shown",
            Self::States => "Prometheus, kube-state-metrics",
            Self::Gpus => "Prometheus, DCGM exporter",
            Self::Saved => "Prometheus, a saved query",
        })
    }
}

impl Chip {
    pub(crate) fn new(text: impl Into<String>) -> Self {
        Self { text: text.into(), is_alert: false }
    }
}

impl Panel {
    pub(crate) fn new(id: impl Into<String>, chart: Chart, from: From) -> Self {
        let (id, headline) = (id.into(), None);
        Self { id, chart, headline, chips: Vec::new(), from, why: None }
    }

    /// Says `value` as its newest.
    pub(crate) fn now(&mut self, value: Option<f64>) {
        self.headline = value.map(|value| format!("{} now", self.chart.unit.say(value)));
    }
}

/// `span` in milliseconds.
pub(crate) fn window(span: &Span) -> Window {
    let ms = |seconds: i64| seconds.saturating_mul(1_000);
    Window { start: ms(span.start), end: ms(span.end) }
}

/// The chart of a reading, without lines: its time, and what of that Prometheus doesn't keep.
/// `kept_from`: from when on it has something, if it says so, in seconds since 1970.
pub(crate) fn chart_of(
    reading: &Reading,
    title: &str,
    unit: Unit,
    kept_from: Option<i64>,
    zone: Zone,
) -> Chart {
    let span = reading.span;
    let step = span.map_or(1, |span| span.step).saturating_mul(1_000);
    let window = span.as_ref().map(window).unwrap_or_default();
    let mut chart = Chart::new(title, unit, window, step);
    let kept_from = kept_from.map(|from| from.saturating_mul(1_000));
    if let Some(from) = kept_from.filter(|from| *from > window.start) {
        let title = format!("Prometheus keeps data from {}", zone.day(from));
        let window = Window { end: from.min(window.end), ..window };
        chart.bands.push(Band { title, window });
    }
    chart
}

/// The series of one part of an answer.
pub(crate) fn part<'a>(
    reading: &'a Reading,
    id: &str,
    part: &'static str,
) -> impl Iterator<Item = &'a Line> {
    reading.series(id).iter().filter(move |line| line.label(PART) == part)
}

/// The points of a part that is one line, those within the chart's time.
pub(crate) fn line(reading: &Reading, id: &str, name: &'static str, chart: &Chart) -> Vec<Point> {
    part(reading, id, name).next().map(|line| within(line, chart)).unwrap_or_default()
}

/// Its points in the chart's time: what was kept from before may begin earlier.
pub(crate) fn within(line: &Line, chart: &Chart) -> Vec<Point> {
    let points = line.points.iter().filter(|(at, _)| chart.window.has(*at));
    points.copied().collect()
}

pub(crate) fn series(id: &str, name: &str, points: &[Point], chart: &Chart) -> Series {
    Series::new(id, name, runs(points, chart.step))
}

/// What the lines are held against, as it was at each time; nothing where that isn't known.
pub(crate) fn level(level: Level, name: &str, points: Vec<Point>) -> Option<Series> {
    let role = overterm_chart::Role::Level(level);
    (!points.is_empty()).then(|| Series { role, ..Series::new(name, name, vec![points]) })
}
