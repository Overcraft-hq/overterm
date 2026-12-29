//! The chosen row, looked at closely: its process with what it used over the
//! last quarter of an hour, and of a port who has it.

use std::sync::Arc;

use jiff::Timestamp;
use jiff::tz::TimeZone;
use overterm_activity::detail::Detail;
use overterm_activity::list::{Fold, Name};
use overterm_activity::page::{Census, Page};
use overterm_activity::ports::PortRow;
use overterm_activity::process::Id;
use overterm_activity::ring::{Key, Point};
use overterm_activity::snapshot::Snapshot;
use overterm_activity::subject::Reader;
use overterm_chart::{Chart, Series, Unit, Window, Zone};

use crate::making::At;
use crate::verbs::{Offer, offers, offers_left};

const SPAN: i64 = 15 * 60 * 1_000;

/// A chart, and by what it is known when there is a newer one.
#[derive(Clone)]
pub(crate) struct Named {
    pub id: String,
    pub chart: Arc<Chart>,
}

#[derive(Clone)]
pub(crate) struct Closer {
    pub at: At,
    pub port: Option<PortRow>,
    /// None of a port whose holder isn't known.
    pub process: Option<Detail>,
    pub charts: Vec<Named>,
    /// An agent's: of it and all that is under it.
    pub under: Vec<Named>,
    /// What can be done to it. Nothing to one that has ended.
    pub offers: Arc<[Offer]>,
}

/// What can be done to a process of that reading.
pub(crate) fn offers_of(id: Id, census: &Census) -> Vec<Offer> {
    let Census { snapshot, context, known, owners, .. } = census;
    let reader = Reader::new(snapshot, owners, context, known);
    let mut all = reader.subject(id).map(|it| offers(&it, reader.policy())).unwrap_or_default();
    all.extend(census.row(id).into_iter().flat_map(|it| offers_left(it, census)));
    all
}

impl Closer {
    /// `None` of what is no process and no port, and of one that has ended.
    pub fn of(at: &At, census: &Census, page: &Page) -> Option<Self> {
        let (port, id) = match at {
            At::Item(Name::Fold(Fold::Process(id))) => (None, Some(*id)),
            At::Item(_) => return None,
            At::Port(name) => {
                let port = page.ports.iter().find(|it| *it.id == **name)?;
                (Some(port.clone()), port.holder)
            }
        };
        let process = id.and_then(|id| Detail::of(id, census, page));
        if process.is_none() && port.is_none() {
            return None;
        }
        let snapshot = &census.snapshot;
        let own = process.as_ref().filter(|it| it.row.is_own).map(|it| it.row.id());
        let of = |key: Key, what: &str, id: Id, most| {
            charts(key, &format!("{what}.{}.{}", id.pid, id.start), &MEASURES[..most], snapshot)
        };
        let all = own.map(|id| of(Key::Process(id), "process", id, MEASURES.len()));
        let agent = own.filter(|id| snapshot.history.has_detail(Key::Agent(*id)));
        let under = agent.map(|id| of(Key::Agent(id), "agent", id, 2));
        let offers = process.as_ref().map(|it| offers_of(it.row.id(), census));
        Some(Self {
            at: at.clone(),
            offers: offers.unwrap_or_default().into(),
            port,
            process,
            charts: all.unwrap_or_default(),
            under: under.unwrap_or_default(),
        })
    }

    pub fn id(&self) -> Option<Id> {
        self.process.as_ref().map(|it| it.row.id())
    }

    /// The port that a browser finds, if there is one alone.
    pub(crate) fn site(&self) -> Option<&PortRow> {
        let mut all = match &self.port {
            Some(port) => std::slice::from_ref(port),
            None => self.process.as_ref().map_or(&[][..], |it| &it.listeners),
        }
        .iter()
        .filter(|it| it.url.is_some());
        all.next().filter(|_| all.next().is_none())
    }
}

type Line = (&'static str, fn(&Point) -> f32);

struct Measure {
    id: &'static str,
    title: &'static str,
    unit: Unit,
    lines: &'static [Line],
    /// Drawn only where it is ever more than nothing.
    is_rare: bool,
}

const MEASURES: [Measure; 5] = [
    Measure {
        id: "cpu",
        title: "CPU",
        unit: Unit::Ratio,
        lines: &[("CPU", |it| it.cpu / 100.0)],
        is_rare: false,
    },
    Measure {
        id: "memory",
        title: "Memory",
        unit: Unit::Memory,
        lines: &[("Memory", |it| it.memory)],
        is_rare: false,
    },
    Measure {
        id: "energy",
        title: "Energy (estimate)",
        unit: Unit::Watts,
        lines: &[("Energy", |it| it.energy)],
        is_rare: true,
    },
    Measure {
        id: "wakeups",
        title: "Idle wake-ups",
        unit: Unit::PerSecond,
        lines: &[("Idle wake-ups", |it| it.idle_wakeups)],
        is_rare: true,
    },
    Measure {
        id: "disk",
        title: "Disk",
        unit: Unit::MemoryPerSecond,
        lines: &[("Read", |it| it.disk_read), ("Written", |it| it.disk_written)],
        is_rare: true,
    },
];

/// One's that has ended: the history has it a while longer.
pub(crate) fn of_ended(id: Id, snapshot: &Snapshot) -> Vec<Named> {
    let subject = format!("ended.{}.{}", id.pid, id.start);
    charts(Key::Process(id), &subject, &MEASURES[..2], snapshot)
}

/// The computer's own two, for the page's side.
pub(crate) fn of_the_computer(snapshot: &Snapshot) -> Vec<Named> {
    charts(Key::System, "computer", &MEASURES[..2], snapshot)
}

fn charts(key: Key, subject: &str, measures: &[Measure], snapshot: &Snapshot) -> Vec<Named> {
    let now = snapshot.now;
    let points = snapshot.history.points(key, now.continuous);
    let end = now.wall.as_millisecond();
    let window = Window { start: end - SPAN, end };
    let of = |measure: &Measure| {
        let series = measure.lines.iter().map(|(name, value)| {
            // Broken where nothing was read, and where this wasn't told.
            let runs = points.split(|it| it.is_gap() || value(it).is_nan());
            let moment = |it: &Point| now.wall_at(it.time).as_millisecond();
            let run =
                |it: &[Point]| it.iter().map(|it| (moment(it), f64::from(value(it)))).collect();
            let runs = runs.filter(|it| !it.is_empty()).map(run).collect();
            Series::new(*name, *name, runs)
        });
        let mut chart = Chart::new(measure.title, measure.unit, window, 5_000);
        chart.series = series.collect();
        let is_any = || chart.series.iter().flat_map(Series::points).any(|(_, value)| *value > 0.0);
        let is_drawn = !chart.is_empty() && (!measure.is_rare || is_any());
        let id = format!("{subject}.{}", measure.id);
        is_drawn.then(|| Named { id, chart: Arc::new(chart) })
    };
    measures.iter().filter_map(of).collect()
}

/// The clock on the person's wall.
pub(crate) const HERE: Zone = Zone(|at| {
    let at = Timestamp::from_millisecond(at).unwrap_or_default();
    TimeZone::system().to_offset(at).seconds()
});
