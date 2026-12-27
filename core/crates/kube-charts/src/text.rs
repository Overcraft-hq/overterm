//! A chart in words, for an agent: of each line its lowest, its middle, its highest and its
//! newest, what the newest is of what it is held against, and what was marked.
//!
//! The names in it are the cluster's, so whoever hands it on masks it as everything else that
//! goes to an agent. It has an end, whatever the page is.

use overterm_chart::{Chart, Level, Point, Role, Series, Unit, Zone, percent};
use overterm_kube_prometheus::query::duration;

use crate::page::Page;
use crate::panel::Panel;

/// How long a text is at most, in bytes.
pub const LONGEST: usize = 4_096;
/// How many lines of a chart are said, and how many of its markers.
const LINES: usize = 6;
const MARKERS: usize = 5;
/// Nothing in a cluster has a longer name.
const NAME: usize = 253;

/// What there is to say of a line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Figures {
    pub min: Point,
    pub p50: f64,
    pub p95: f64,
    pub max: Point,
    pub last: Point,
    pub count: usize,
}

/// `points` in figures. A gap is none of them, for it isn't nought.
pub fn figures(points: &[Point]) -> Option<Figures> {
    let points: Vec<Point> =
        points.iter().filter(|(_, value)| value.is_finite()).copied().collect();
    let mut values: Vec<f64> = points.iter().map(|(_, value)| *value).collect();
    values.sort_by(f64::total_cmp);
    let rank = |percent: usize| values[(values.len() * percent).div_ceil(100).max(1) - 1];
    let (mut min, mut max) = (*points.first()?, *points.first()?);
    for point in &points {
        // The first time that it was so low, or so high.
        min = if point.1 < min.1 { *point } else { min };
        max = if point.1 > max.1 { *point } else { max };
    }
    let last = *points.last()?;
    Some(Figures { min, p50: rank(50), p95: rank(95), max, last, count: points.len() })
}

/// A name from the cluster, not longer than one may be.
fn name(text: &str) -> String {
    // A line of its own would be read as one of ours.
    let mut name: String =
        text.chars().take(NAME).map(|it| if it.is_control() { ' ' } else { it }).collect();
    if text.chars().nth(NAME).is_some() {
        name.pop();
        name.push('…');
    }
    name
}

/// How it says things: when now is, and where.
#[derive(Clone, Copy)]
struct Said {
    now: i64,
    zone: Zone,
}

impl Said {
    /// `14:32`, or `Nov 7 14:32` if that isn't today.
    fn time(self, at: i64) -> String {
        let (day, clock) = (self.zone.day(at), self.zone.clock(at));
        if day == self.zone.day(self.now) { clock } else { format!("{day} {clock}") }
    }

    /// `last 1h at 30s (13:32–14:32 GMT+3)`.
    fn window(self, chart: &Chart) -> String {
        let window = chart.window;
        let [length, step] = [window.length(), chart.step].map(|ms| duration(ms.max(0) / 1_000));
        let [start, end] = [window.start, window.end].map(|at| self.time(at));
        format!("{length} at {step} ({start}–{end} {})", self.zone.name(window.end))
    }

    fn line(self, figures: &Figures, unit: Unit, levels: &[&Series]) -> String {
        let at = |(at, value): Point| format!("{} at {}", unit.say(value), self.time(at));
        let share = |level: &&Series| {
            let value = level.last()?;
            let percent = percent(figures.last.1, value)?;
            Some(format!("{percent}% of {} {}", name(&level.name), unit.say(value)))
        };
        let shares: Vec<_> = levels.iter().filter_map(share).collect();
        let shares = match &shares[..] {
            [] => String::new(),
            shares => format!(" ({})", shares.join(", ")),
        };
        let last = format!("last {}{shares}", at(figures.last));
        if figures.count == 1 {
            return format!("{last}; only one point");
        }
        let (p50, p95) = (unit.say(figures.p50), unit.say(figures.p95));
        let (min, max) = (at(figures.min), at(figures.max));
        format!("{last}, min {min}, p50 {p50}, p95 {p95}, max {max}")
    }

    fn panel(self, panel: &Panel, label: &str) -> Vec<String> {
        let chart = &panel.chart;
        let is_whole =
            |series: &&Series| matches!(series.role, Role::Level(level) if level != Level::Guide);
        let levels: Vec<_> = chart.beside().filter(is_whole).collect();
        let shown = chart.lines().filter(|series| !series.is_off);
        let figures_of = |series: &Series| {
            let points: Vec<_> = series.points().copied().collect();
            Some((name(&series.name), figures(&points)?))
        };
        let mut lines: Vec<_> = shown.filter_map(figures_of).collect();
        let mut said = Vec::new();
        match &lines[..] {
            [] => {
                let why = panel.why.as_deref().map(name);
                let why = why.unwrap_or_else(|| "nothing in this time, which isn't nought".into());
                said.push(format!("{label}: {why}"));
            }
            [(_, only)] => said.push(format!("{label}: {}", self.line(only, chart.unit, &levels))),
            _ => {
                let total = figures(&chart.total()).filter(|_| chart.is_stacked);
                said.push(match total {
                    Some(total) => {
                        format!("{label}, total: {}", self.line(&total, chart.unit, &levels))
                    }
                    None => format!("{label}:"),
                });
                let levels = if chart.is_stacked { &[][..] } else { &levels };
                lines.sort_by(|(_, a), (_, b)| b.last.1.total_cmp(&a.last.1));
                let each = lines.iter().take(LINES);
                said.extend(each.map(|(name, figures)| {
                    format!("  {name}: {}", self.line(figures, chart.unit, levels))
                }));
                if lines.len() > LINES {
                    said.push(format!("  … {} more lines, smaller", lines.len() - LINES));
                }
            }
        }
        let markers = chart.markers.iter().rev().take(MARKERS).rev();
        let mut markers: Vec<_> = markers.map(|marker| name(&marker.title)).collect();
        let earlier = chart.earlier + chart.markers.len() - markers.len();
        if earlier > 0 {
            markers.insert(0, format!("{earlier} earlier"));
        }
        said.extend((!markers.is_empty()).then(|| format!("  marked: {}", markers.join("; "))));
        let chips: Vec<_> = panel.chips.iter().map(|chip| name(&chip.text)).collect();
        said.extend((!chips.is_empty()).then(|| format!("  shown: {}", chips.join(" · "))));
        said
    }
}

/// As many of `lines` as there is room for.
fn bounded(lines: &[String]) -> String {
    let mut text = String::new();
    for (at, line) in lines.iter().enumerate() {
        // Room for the line that says that there are more.
        if text.len() + line.len() + 1 > LONGEST - 80 {
            text += &format!("… {} more lines left out: ask for less.", lines.len() - at);
            return text;
        }
        text += line;
        text.push('\n');
    }
    text.pop();
    text
}

/// One chart in words. `whose`: `Pod shop/api-1 on kind-dev`. `container`: the one it is of.
pub fn panel(panel: &Panel, whose: &str, container: Option<&str>, now: i64, zone: Zone) -> String {
    let said = Said { now, zone };
    let mut lines =
        vec![format!("{}: {} · {}", name(whose), said.window(&panel.chart), panel.from)];
    lines.extend(said.panel(panel, &label(panel, container)));
    bounded(&lines)
}

/// All charts of a page in words.
pub fn page(page: &Page, whose: &str, now: i64, zone: Zone) -> String {
    let said = Said { now, zone };
    let mut lines = vec![name(whose)];
    let mut from = String::new();
    for group in &page.groups {
        for panel in &group.panels {
            let window = format!("{} · {}", said.window(&panel.chart), panel.from);
            if window != from {
                lines.push(format!("Over {window}"));
                from = window;
            }
            lines.extend(said.panel(panel, &label(panel, group.container.as_deref())));
        }
        lines.extend(group.notes.iter().map(|note| format!("Note: “{}”", name(note))));
    }
    if lines.len() == 1 {
        lines.push("Nothing was measured of it.".into());
    }
    bounded(&lines)
}

fn label(panel: &Panel, container: Option<&str>) -> String {
    let title = name(&panel.chart.title);
    container.map(|container| format!("{} · {title}", name(container))).unwrap_or(title)
}

#[cfg(test)]
mod tests;
