//! Where everything of a chart is, at a size.

use std::collections::{BTreeSet, HashMap};

use crate::scale::{decimate, moments, scale, spaced};
use crate::unit::percent;
use crate::{Chart, Point, Role, Series, Unit, Window, Zone};

/// Left of the lines, for what is written at the ticks.
const GUTTER: f32 = 44.0;
const ABOVE: f32 = 8.0;
const RIGHT: f32 = 4.0;
/// What a line of words takes.
const WORDS: f32 = 12.0;

/// What a person has hidden in the legend.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Hidden {
    /// Of the lines and the peaks, by their ids. What is off by itself is in it until somebody
    /// asks for it ([`Hidden::at_first`]).
    pub series: BTreeSet<String>,
    /// All that the lines are held against.
    pub beside: bool,
}

impl Hidden {
    /// What isn't shown before anybody has done anything.
    pub fn at_first(chart: &Chart) -> Self {
        let off = chart.series.iter().filter(|series| series.is_off);
        Self { series: off.map(|series| series.id.clone()).collect(), beside: false }
    }

    pub(crate) fn shows(&self, series: &Series) -> bool {
        if series.role.is_measured() { !self.series.contains(&series.id) } else { !self.beside }
    }
}

/// Points on the screen, from the upper left corner.
type Path = Vec<[f32; 2]>;

/// A line, or the area of its peaks.
#[derive(Clone, Debug, PartialEq)]
pub struct Drawn {
    pub id: String,
    pub name: String,
    /// Its place in the legend: which of the colours it has, whatever is hidden.
    pub colour: usize,
    /// Each stretch by itself. One of a single point is there to be drawn as a dot.
    pub strokes: Vec<Path>,
    /// What is under it, or between it and the one below: the corners of each stretch. None
    /// where areas over one another would only hide the lines.
    pub areas: Vec<Path>,
}

/// Something that the lines are held against.
#[derive(Clone, Debug, PartialEq)]
pub struct Held {
    pub id: String,
    pub role: Role,
    pub stroke: Path,
    /// What stands at its right end; empty where another has said it.
    pub label: String,
    /// The middle of those words.
    pub label_y: f32,
}

/// Words beside an axis.
#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    pub at: f32,
    pub text: String,
}

/// A stretch that is marked, from left to right.
#[derive(Clone, Debug, PartialEq)]
pub struct Shade {
    pub title: String,
    pub from: f32,
    pub to: f32,
}

/// A moment that is marked: which of the chart's markers, and where.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    pub marker: usize,
    pub x: f32,
}

/// The values of one line, for whoever points at it.
#[derive(Clone, Debug)]
struct Track {
    name: String,
    role: Role,
    colour: usize,
    points: Vec<Point>,
}

/// What stands beside the pointer.
#[derive(Clone, Debug, PartialEq)]
pub struct Tip {
    pub at: i64,
    pub x: f32,
    /// `Nov 7, 14:32:15 GMT+3`.
    pub time: String,
    pub rows: Vec<TipRow>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TipRow {
    pub name: String,
    pub value: String,
    pub role: Role,
    /// None for what the lines are held against.
    pub colour: Option<usize>,
}

#[derive(Clone, Debug)]
pub struct Plot {
    /// Where the lines are: left, top, right and bottom.
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    /// The value at the top; nought is at the bottom.
    pub highest: f64,
    /// At the left, from the bottom up.
    pub ticks: Vec<Label>,
    /// Under it.
    pub moments: Vec<Label>,
    pub lines: Vec<Drawn>,
    /// Behind the lines.
    pub peaks: Vec<Drawn>,
    pub held: Vec<Held>,
    pub bands: Vec<Shade>,
    pub marks: Vec<Mark>,
    window: Window,
    step: i64,
    unit: Unit,
    /// The lines are one thing, or parts of one: a limit is for all of it together.
    is_one: bool,
    zone: Zone,
    tracks: Vec<Track>,
}

/// A line's stretches as they are drawn: each with what it stands on.
type Runs = Vec<(Vec<Point>, Option<Vec<Point>>)>;

/// The parts of a stretch that are numbers: where one isn't there is a gap.
fn numbers(series: &Series) -> impl Iterator<Item = &[Point]> {
    let parts = series.runs.iter().flat_map(|run| run.split(|(_, value)| value.is_nan()));
    parts.filter(|part| !part.is_empty())
}

/// The stretches, stacked on what is `below` at the same moments, if they are to be.
fn stretches(series: &Series, below: Option<&mut HashMap<i64, f64>>) -> Runs {
    let Some(below) = below else {
        return numbers(series).map(|run| (run.to_vec(), None)).collect();
    };
    let mut stack = |run: &[Point]| {
        let (mut upper, mut lower) = (Vec::new(), Vec::new());
        for (at, value) in run {
            let sum = below.entry(*at).or_insert(0.0);
            lower.push((*at, *sum));
            *sum += value;
            upper.push((*at, *sum));
        }
        (upper, Some(lower))
    };
    numbers(series).map(&mut stack).collect()
}

impl Plot {
    pub fn new(chart: &Chart, size: (f32, f32), hidden: &Hidden, zone: Zone) -> Self {
        Self::within(chart, size, hidden, zone, [GUTTER, ABOVE, RIGHT])
    }

    /// Without room for words beside the lines, for a chart that is as high as a few of them.
    pub fn bare(chart: &Chart, size: (f32, f32), hidden: &Hidden, zone: Zone) -> Self {
        // So much that the highest line isn't cut.
        Self::within(chart, size, hidden, zone, [0.0, 1.0, 0.0])
    }

    fn within(
        chart: &Chart,
        (width, height): (f32, f32),
        hidden: &Hidden,
        zone: Zone,
        [left, top, beside_right]: [f32; 3],
    ) -> Self {
        let is_shown = |series: &&Series| hidden.shows(series);
        let lines: Vec<_> = chart.lines().filter(is_shown).collect();
        let peaks: Vec<_> = chart.peaks().filter(is_shown).collect();
        let beside: Vec<_> =
            chart.beside().filter(is_shown).filter(|series| !series.is_empty()).collect();
        let colour = |series: &Series| {
            chart.legend().position(|other| other.id == series.id).unwrap_or_default()
        };

        let mut below = chart.is_stacked.then(HashMap::new);
        let runs: Vec<Runs> =
            lines.iter().map(|series| stretches(series, below.as_mut())).collect();
        let of_lines = runs.iter().flatten().flat_map(|(upper, _)| upper);
        let of_others = peaks.iter().chain(&beside).flat_map(|series| series.points());
        let values = of_lines.chain(of_others).map(|(_, value)| *value);
        let (highest, ticks) =
            scale(values.filter(|value| value.is_finite()).fold(0.0, f64::max), chart.unit);

        let (width, height) = (width.max(left + beside_right + 1.0), height.max(top + 1.0));
        let end = chart.window.end.max(chart.window.start.saturating_add(1));
        let track = |series: &&Series| Track {
            name: series.name.clone(),
            role: series.role,
            colour: colour(series),
            points: series.points().copied().collect(),
        };
        let mut plot = Self {
            left,
            top,
            right: width - beside_right,
            bottom: height,
            highest,
            ticks: Vec::new(),
            moments: Vec::new(),
            lines: Vec::new(),
            peaks: Vec::new(),
            held: Vec::new(),
            bands: Vec::new(),
            marks: Vec::new(),
            window: Window { end, ..chart.window },
            step: chart.step,
            unit: chart.unit,
            is_one: chart.is_stacked || lines.len() == 1,
            zone,
            tracks: lines.iter().chain(&peaks).chain(&beside).map(track).collect(),
        };
        plot.write(ticks);
        // One area is a picture; several over one another are mud.
        let has_area = |at| chart.is_stacked || at == 0;
        let each = lines.iter().zip(&runs).enumerate();
        let line = |(at, (series, runs)): (usize, (&&Series, &Runs))| {
            plot.draw(series, colour(series), runs, chart.is_stepped, has_area(at))
        };
        let lines = each.map(line).collect();
        let area = |series: &&Series| {
            plot.draw(series, colour(series), &stretches(series, None), false, true)
        };
        let peaks = peaks.iter().map(area).collect();
        let held = plot.apart(beside.iter().filter_map(|series| plot.hold(series)).collect());
        (plot.lines, plot.peaks, plot.held) = (lines, peaks, held);
        plot.shade(chart);
        plot
    }

    /// The words at both axes.
    fn write(&mut self, ticks: Vec<f64>) {
        let label = |value: f64| Label { at: self.y(value), text: self.unit.say(value) };
        let ticks = spaced(ticks, self.bottom - self.top).into_iter().map(label).collect();
        let label = |(at, text)| Label { at: self.x(at), text };
        let moments = moments(self.window, self.right - self.left, self.zone).into_iter();
        (self.moments, self.ticks) = (moments.map(label).collect(), ticks);
    }

    /// What is marked behind and across the lines.
    fn shade(&mut self, chart: &Chart) {
        let shade = |band: &crate::Band| {
            let from = band.window.start.max(self.window.start);
            let to = band.window.end.min(self.window.end);
            let title = band.title.clone();
            (from < to).then(|| Shade { title, from: self.x(from), to: self.x(to) })
        };
        let bands = chart.bands.iter().filter_map(shade).collect();
        let markers = chart.markers.iter().enumerate();
        let inside = markers.filter(|(_, marker)| self.window.has(marker.at));
        let marks = inside.map(|(at, marker)| Mark { marker: at, x: self.x(marker.at) }).collect();
        (self.bands, self.marks) = (bands, marks);
    }

    /// The marker nearest to the pointer, if it is on one.
    pub fn marker(&self, x: f32) -> Option<usize> {
        /// As wide as a finger is sure.
        const REACH: f32 = 5.0;
        let near = |mark: &&Mark| (mark.x - x).abs() <= REACH;
        let nearest = self.marks.iter().filter(near);
        nearest.min_by(|a, b| (a.x - x).abs().total_cmp(&(b.x - x).abs())).map(|mark| mark.marker)
    }

    /// Where a moment is, within the chart's frame or beside it.
    pub fn x(&self, at: i64) -> f32 {
        let from = at.saturating_sub(self.window.start) as f64;
        let part = (from / self.window.length() as f64).clamp(-10.0, 10.0);
        self.left + (self.right - self.left) * part as f32
    }

    /// Where a value is. One that is higher than the chart is at its top.
    pub fn y(&self, value: f64) -> f32 {
        let part = (value.max(0.0) / self.highest).min(1.0);
        self.bottom - (self.bottom - self.top) * part as f32
    }

    /// The moment at `x`, within the chart.
    pub fn at(&self, x: f32) -> i64 {
        let part = ((x - self.left) / (self.right - self.left)).clamp(0.0, 1.0);
        let from = self.window.length() as f64 * f64::from(part);
        self.window.start.saturating_add(from.round() as i64)
    }

    /// The points on the screen of a stretch, no more than there is room for.
    fn path(&self, run: &[Point], is_stepped: bool) -> Path {
        let columns = (self.right - self.left).max(2.0) as usize;
        let mut path: Path = Vec::new();
        for (at, value) in decimate(run, columns, self.window) {
            let point = [self.x(at), self.y(value)];
            if let Some([_, before]) = path.last().filter(|_| is_stepped) {
                path.push([point[0], *before]);
            }
            path.push(point);
        }
        path
    }

    fn draw(
        &self,
        series: &Series,
        colour: usize,
        runs: &Runs,
        is_stepped: bool,
        has_area: bool,
    ) -> Drawn {
        let (mut strokes, mut areas) = (Vec::new(), Vec::new());
        for (upper, lower) in runs {
            let stroke = self.path(upper, is_stepped);
            if has_area && stroke.len() > 1 {
                let mut area = stroke.clone();
                match lower {
                    Some(lower) => area.extend(self.path(lower, is_stepped).into_iter().rev()),
                    None => {
                        let ends = [stroke[stroke.len() - 1][0], stroke[0][0]];
                        area.extend(ends.map(|x| [x, self.bottom]));
                    }
                }
                areas.push(area);
            }
            strokes.push(stroke);
        }
        let (id, name) = (series.id.clone(), series.name.clone());
        Drawn { id, name, colour, strokes, areas }
    }

    fn hold(&self, series: &Series) -> Option<Held> {
        let points: Vec<Point> = series.points().copied().collect();
        let is_projection = series.role == Role::Projection;
        let mut stroke = self.path(&points, !is_projection);
        if is_projection {
            // It leads from one point to another, and no further.
            stroke.get(1)?;
        } else {
            // What held before the first is what held then, and the last holds still.
            stroke.first_mut()?[0] = self.left;
            let last = stroke[stroke.len() - 1][1];
            stroke.push([self.right, last]);
        }
        let y = stroke[stroke.len() - 1][1];
        let (id, label) = (series.id.clone(), series.name.clone());
        Some(Held { id, role: series.role, stroke, label, label_y: y })
    }

    /// The words at the right end one under another, and lines that are in the same place
    /// said once: `allocatable = capacity`.
    fn apart(&self, mut held: Vec<Held>) -> Vec<Held> {
        let end = |held: &Held| held.stroke[held.stroke.len() - 1];
        let is_at_end = |held: &Held| end(held)[0] >= self.right - 1.0;
        let mut order: Vec<usize> = (0..held.len())
            .filter(|at| held[*at].role != Role::Projection && is_at_end(&held[*at]))
            .collect();
        order.sort_by(|a, b| end(&held[*a])[1].total_cmp(&end(&held[*b])[1]));
        let mut said: Vec<usize> = Vec::new();
        for at in order {
            if let Some(first) = said.last().copied()
                && (end(&held[first])[1] - end(&held[at])[1]).abs() < 0.5
            {
                let label = std::mem::take(&mut held[at].label);
                held[first].label += &format!(" = {label}");
            } else {
                said.push(at);
            }
        }
        let mut least = self.top;
        for at in said {
            let y = self.beside(&held, at, least);
            held[at].label_y = y;
            least = y + WORDS / 2.0;
        }
        held
    }

    /// Where the words of one of `held` stand: above its line or under it, and on no line,
    /// with nothing of theirs above `least`.
    fn beside(&self, held: &[Held], at: usize, least: f32) -> f32 {
        const HALF: f32 = WORDS / 2.0;
        // About as wide as they are drawn.
        let from = self.right - 5.5 * held[at].label.chars().count() as f32;
        let steps = held.iter().flat_map(|it| it.stroke.windows(2));
        let near: Vec<[f32; 2]> = steps
            .filter(|step| step[1][0] >= from)
            .map(|step| [step[0][1].min(step[1][1]), step[0][1].max(step[1][1])])
            .collect();
        let is_free = |y: &f32| {
            y - HALF >= least && !near.iter().any(|it| it[0] < y + HALF && it[1] > y - HALF)
        };
        let line = held[at].label_y;
        let beside = [line - HALF - 1.0, line + HALF + 1.0];
        let lower = (0..).map(|step| (line - HALF).max(least) + HALF + step as f32);
        let lower = lower.take_while(|y| y + HALF <= self.bottom);
        let mut places = beside.into_iter().chain(lower);
        // Where there is no room they stand on something.
        places.find(is_free).unwrap_or_else(|| beside[0].max(least + HALF))
    }

    /// What is under the pointer at `x`: the moment nearest to it at which something was
    /// measured, and what everything was then. `None` where nothing ever was.
    pub fn tip(&self, x: f32) -> Option<Tip> {
        let target = self.at(x);
        let measured = self.tracks.iter().filter(|track| track.role.is_measured());
        let moments = measured.filter_map(|track| Some(nearest(&track.points, target)?.0));
        self.tip_at(moments.min_by_key(|at| at.abs_diff(target))?)
    }

    /// Where the lines are at a moment, each with its colour: those that were measured then.
    pub fn dots(&self, at: i64) -> Vec<(usize, f32)> {
        let near = self.step.max(1_000).unsigned_abs();
        let mut below = 0.0;
        let lines = self.tracks.iter().filter(|track| track.role == Role::Line);
        let dot = |track: &Track| {
            let (_, value) =
                nearest(&track.points, at).filter(|(its, _)| its.abs_diff(at) <= near)?;
            // Of parts of one thing each stands on those before it.
            let value = if self.is_one { below + value } else { value };
            below = value;
            Some((track.colour, self.y(value)))
        };
        lines.filter_map(dot).collect()
    }

    /// The same of a moment: another chart's pointer is there.
    pub fn tip_at(&self, at: i64) -> Option<Tip> {
        let near = self.step.max(1_000).unsigned_abs();
        let mut lines = Vec::new();
        let mut others = Vec::new();
        for track in &self.tracks {
            if is_beside(track) {
                let before = track.points.partition_point(|(its, _)| *its <= at);
                others.extend(track.points.get(before.max(1) - 1).map(|it| (track, it.1)));
                continue;
            }
            // In a gap there is nothing.
            let value = nearest(&track.points, at).filter(|(its, _)| its.abs_diff(at) <= near);
            let Some((_, value)) = value else { continue };
            if track.role == Role::Peak { &mut others } else { &mut lines }.push((track, value));
        }
        if lines.is_empty() && others.iter().all(|(track, _)| is_beside(track)) {
            return None;
        }
        // Each by itself, so its own and not the sum it is drawn at.
        let total: f64 = lines.iter().map(|(_, value)| value).sum();
        lines.sort_by(|(_, a), (_, b)| b.total_cmp(a));
        let row = |(track, value): (&Track, f64)| {
            let mut said = self.unit.say(value);
            let is_beside = is_beside(track);
            // How much of a limit several things use that each have their own says nothing.
            let part = percent(total, value).filter(|_| is_beside && self.is_one);
            if let Some(part) = part.filter(|_| !lines.is_empty()) {
                said += &format!(" · {part}%");
            }
            let colour = (!is_beside).then_some(track.colour);
            TipRow { name: track.name.clone(), value: said, role: track.role, colour }
        };
        let rows = lines.iter().chain(&others).copied().map(row).collect();
        Some(Tip { at, x: self.x(at), time: self.zone.full(at), rows })
    }
}

fn is_beside(track: &Track) -> bool {
    !track.role.is_measured()
}

/// The point nearest to `at`; of two as near the earlier.
fn nearest(points: &[Point], at: i64) -> Option<Point> {
    let after = points.partition_point(|(its, _)| *its < at);
    let around = points[after.saturating_sub(1)..].iter().take(2);
    around.min_by_key(|(its, _)| its.abs_diff(at)).copied()
}
