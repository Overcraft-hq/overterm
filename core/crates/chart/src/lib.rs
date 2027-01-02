//! Charts over time, up to where they are drawn: a machine's, a cluster's, a query's.
//!
//! A [`Chart`] is what is shown: series over a [`Window`] of time, in one [`Unit`], what they
//! are held against, a limit say, and the moments that are marked. A [`Plot`] is where all of
//! that is at a size: each line as points on the screen, the ticks, and the value under the
//! pointer. Whoever draws needs no other numbers. A row of cells beside a name is a
//! [`strip`](strip::strip).
//!
//! What this has to keep right:
//!
//! - **A gap is never nought.** Where nothing was measured there is no line: not one through
//!   it, and not one at the bottom.
//! - **A peak is seen.** Where there are more points than pixels each column keeps its lowest
//!   and its highest.
//! - **No number is too large.** They come from elsewhere: what isn't a number, or is one of
//!   three hundred digits, is still said and still drawn within the chart.
//!
//! Times are milliseconds since 1970. What a clock on the wall shows then is the caller's to
//! say ([`Zone`]), for only it knows where the person is. Colours are the drawer's: a series
//! has a place in the legend, a [`Level`] and a [`Marker`] have a meaning.

mod csv;
mod plot;
mod scale;
pub mod strip;
mod time;
mod unit;

pub use csv::cell as csv_cell;
pub use plot::{Drawn, Held, Hidden, Label, Mark, Plot, Shade, Tip, TipRow};
pub use scale::{decimate, scale, spaced};
pub use time::Zone;
pub use unit::{Unit, percent};

/// A moment, in milliseconds since 1970, and what was measured then.
pub type Point = (i64, f64);

/// The time that a chart shows, in milliseconds since 1970.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Window {
    pub start: i64,
    pub end: i64,
}

impl Window {
    pub fn has(&self, at: i64) -> bool {
        (self.start..=self.end).contains(&at)
    }

    pub fn length(&self) -> i64 {
        self.end.saturating_sub(self.start)
    }
}

/// What a series is to its chart.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Role {
    /// What was measured: a line, or a band on the others where they are stacked.
    #[default]
    Line,
    /// The highest in each stretch of which a point of a line is the mean: a faint area behind
    /// it, never added to anything.
    Peak,
    /// What the lines are held against, from edge to edge.
    Level(Level),
    /// Where a line goes if it goes on so: straight, from its last point to the right edge.
    Projection,
}

/// What it means that a line is above or below a level. Each has a colour and dashes of its
/// own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Level {
    /// What was asked for.
    Wanted,
    /// More than this isn't allowed, or isn't survived.
    Limit,
    /// All that there is.
    Whole,
    /// What of all that there is may be used.
    Usable,
    /// What everybody may have together.
    Quota,
    /// Worth looking at.
    Guide,
}

impl Role {
    /// Whether it says what was, and not what it is held against or where it may go.
    pub fn is_measured(self) -> bool {
        matches!(self, Self::Line | Self::Peak)
    }

    /// The dashes and gaps it is drawn with, for a colour alone tells nothing to some. None
    /// for a line without gaps.
    pub fn dashes(self) -> &'static [f32] {
        match self {
            Self::Line | Self::Peak => &[],
            Self::Level(Level::Wanted) => &[3.0, 3.0],
            Self::Level(Level::Limit) => &[6.0, 2.0],
            Self::Level(Level::Whole) => &[1.0, 2.0],
            Self::Level(Level::Usable) => &[4.0, 2.0, 1.0, 2.0, 1.0, 2.0],
            Self::Level(Level::Quota) => &[6.0, 2.0, 1.0, 2.0],
            Self::Level(Level::Guide) => &[2.0, 4.0],
            Self::Projection => &[1.0, 3.0],
        }
    }
}

/// One of the things that a chart shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Series {
    /// By which it is hidden and found again.
    pub id: String,
    pub name: String,
    pub role: Role,
    /// The stretches in which it was measured, each in the order of time. Where a value isn't
    /// a number nothing was.
    pub runs: Vec<Vec<Point>>,
    /// Shown only once somebody asks for it in the legend.
    pub is_off: bool,
}

impl Series {
    pub fn new(id: impl Into<String>, name: impl Into<String>, runs: Vec<Vec<Point>>) -> Self {
        Self { id: id.into(), name: name.into(), runs, ..Self::default() }
    }

    /// Something that the lines are held against, with one value all along.
    pub fn level(level: Level, id: &str, name: impl Into<String>, value: f64) -> Self {
        Self { role: Role::Level(level), ..Self::new(id, name, vec![vec![(0, value)]]) }
    }

    pub fn points(&self) -> impl DoubleEndedIterator<Item = &Point> {
        self.runs.iter().flatten().filter(|(_, value)| !value.is_nan())
    }

    /// The newest value.
    pub fn last(&self) -> Option<f64> {
        self.points().next_back().map(|(_, value)| *value)
    }

    pub fn is_empty(&self) -> bool {
        self.points().next().is_none()
    }

    /// What a level is at a moment: what it was last, and before all that is known what it was
    /// first.
    fn held(&self, at: i64) -> Option<f64> {
        let before = self.points().rfind(|(its, _)| *its <= at);
        before.or_else(|| self.points().next()).map(|(_, value)| *value)
    }
}

/// `points` in stretches: a new one begins where two are further apart than two steps, in
/// milliseconds.
pub fn runs(points: &[Point], step: i64) -> Vec<Vec<Point>> {
    let is_near = |a: &Point, b: &Point| b.0.saturating_sub(a.0) <= step.saturating_mul(2);
    points.chunk_by(is_near).map(<[Point]>::to_vec).collect()
}

/// A stretch that is shaded across the chart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Band {
    pub title: String,
    pub window: Window,
}

/// A moment at which something happened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Marker {
    /// The same thing has the same, from wherever it is known.
    pub id: String,
    pub at: i64,
    pub tone: Tone,
    /// In a line: `Restarted at 14:11`.
    pub title: String,
    pub detail: Option<String>,
}

/// What kind of thing a marker is, by which it has its colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tone {
    /// Somebody changed something.
    Change,
    /// It changed by itself, as it should.
    Quiet,
    Warning,
    /// It went wrong, and goes on.
    Trouble,
    /// It went as wrong as it can.
    Failure,
}

/// What a chart shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Chart {
    pub title: String,
    pub unit: Unit,
    pub window: Window,
    /// How far apart its points are, in milliseconds.
    pub step: i64,
    /// In the order of the legend.
    pub series: Vec<Series>,
    /// The lines are parts of one thing, the first at the bottom.
    pub is_stacked: bool,
    /// Each value holds until the next: how many there are of something.
    pub is_stepped: bool,
    pub bands: Vec<Band>,
    /// The newest of what happened, in the order of time ([`Chart::mark`]).
    pub markers: Vec<Marker>,
    /// How many more there were before those.
    pub earlier: usize,
}

/// More markers than these are a wall.
const MARKERS: usize = 50;

impl Chart {
    pub fn new(title: impl Into<String>, unit: Unit, window: Window, step: i64) -> Self {
        Self {
            title: title.into(),
            unit,
            window,
            step,
            series: Vec::new(),
            is_stacked: false,
            is_stepped: false,
            bands: Vec::new(),
            markers: Vec::new(),
            earlier: 0,
        }
    }

    pub fn lines(&self) -> impl Iterator<Item = &Series> {
        self.series.iter().filter(|series| series.role == Role::Line)
    }

    pub fn peaks(&self) -> impl Iterator<Item = &Series> {
        self.series.iter().filter(|series| series.role == Role::Peak)
    }

    /// What the lines are held against, and where they go.
    pub fn beside(&self) -> impl Iterator<Item = &Series> {
        self.series.iter().filter(|series| !series.role.is_measured())
    }

    /// What the legend has: the lines, then the peaks. The place here is the colour.
    pub fn legend(&self) -> impl Iterator<Item = &Series> {
        self.lines().chain(self.peaks())
    }

    /// Whether nothing was measured.
    pub fn is_empty(&self) -> bool {
        self.lines().all(Series::is_empty)
    }

    /// Marks what of these is in the window, each once, beside what is marked already.
    pub fn mark(&mut self, markers: impl IntoIterator<Item = Marker>) {
        let mut ids: std::collections::BTreeSet<String> =
            self.markers.iter().map(|marker| marker.id.clone()).collect();
        let is_new = |marker: &Marker| self.window.has(marker.at) && ids.insert(marker.id.clone());
        let new: Vec<_> = markers.into_iter().filter(is_new).collect();
        self.markers.extend(new);
        self.markers.sort_by_key(|marker| marker.at);
        let more = self.markers.len().saturating_sub(MARKERS);
        self.markers.drain(..more);
        self.earlier += more;
    }

    /// The lines that are shown unless somebody hides them.
    fn shown(&self) -> Vec<&Series> {
        self.lines().filter(|series| !series.is_off).collect()
    }

    /// All lines together at each moment that one of them has.
    pub fn total(&self) -> Vec<Point> {
        let lines = self.shown();
        if let [line] = lines[..] {
            return line.points().copied().collect();
        }
        let mut sums = std::collections::BTreeMap::new();
        for (at, value) in lines.iter().flat_map(|line| line.points()) {
            *sums.entry(*at).or_insert(0.0) += value;
        }
        sums.into_iter().collect()
    }

    /// It in a sentence, for who can't see it: `CPU, last 1h: 120m now, peak 480m at 14:10,
    /// limit 500m`. Lines that aren't parts of one thing are said each by itself. What ended
    /// before the window did is said with its time, for that isn't now.
    pub fn said(&self, window: &str, zone: Zone) -> String {
        let lines = self.shown();
        let say = |value| self.unit.say(value);
        let near = self.window.end.saturating_sub(self.step.saturating_mul(2));
        let newest = |(at, value): &Point, now: &str| match *at >= near {
            true => format!("{}{now}", say(*value)),
            false => format!("last {} at {}", say(*value), zone.clock(*at)),
        };
        let mut said = Vec::new();
        let points = if self.is_stacked || lines.len() < 2 {
            let total = self.total();
            said.extend(total.last().map(|point| newest(point, " now")));
            total
        } else {
            let last = |series: &&Series| {
                let point = series.points().next_back()?;
                Some(format!("{} {}", series.name, newest(point, "")))
            };
            said.extend(lines.iter().filter_map(last).take(5));
            lines.iter().flat_map(|series| series.points()).copied().collect()
        };
        // The first of those that are as high.
        match points.iter().min_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0))) {
            Some((at, peak)) => said.push(format!("peak {} at {}", say(*peak), zone.clock(*at))),
            None => said.push("nothing measured".into()),
        }
        for series in self.beside() {
            said.extend(series.last().map(|value| format!("{} {}", series.name, say(value))));
        }
        format!("{}, {window}: {}", self.title, said.join(", "))
    }

    /// The same chart of a part of its window. A level holds from before.
    pub fn within(&self, window: Window) -> Self {
        let mut chart = Self { window, ..self.clone() };
        for series in &mut chart.series {
            let is_level = matches!(series.role, Role::Level(_));
            let stands = series.held(window.start);
            for run in &mut series.runs {
                run.retain(|(at, _)| window.has(*at));
            }
            series.runs.retain(|run| !run.is_empty());
            if let Some(value) = stands.filter(|_| is_level) {
                match series.runs.first_mut() {
                    Some(run) if run[0].0 > window.start => run.insert(0, (window.start, value)),
                    Some(_) => {}
                    None => series.runs.push(vec![(window.start, value)]),
                }
            }
        }
        let markers = std::mem::take(&mut chart.markers);
        chart.mark(markers);
        chart
    }
}

#[cfg(test)]
mod tests;
