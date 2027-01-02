//! What is in a volume, and when it is full.

use std::collections::BTreeMap;

use overterm_chart::{Level, Point, Role, Series, Unit, Zone, percent};
use overterm_kube_prometheus::reads::Reading;

use crate::panel::{Chip, From, Panel, chart_of, level, line, part, series, within};

/// A volume that is larger has no size at all: EFS says 8 EiB, and so do others that grow
/// with what is in them.
const NO_SIZE: f64 = (1_u64 << 60) as f64;
const DAY: f64 = 86_400.0;
/// What is full after more than this isn't filling.
const FARTHEST: f64 = 365.0 * DAY;

/// How much is in a volume.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Volume {
    pub used: f64,
    /// `None` where nobody says it, or it has none.
    pub size: Option<f64>,
    /// It grows with what is in it.
    pub has_no_size: bool,
}

impl Volume {
    pub fn new(used: f64, size: Option<f64>) -> Self {
        let has_no_size = size.is_some_and(|size| size > NO_SIZE);
        Self { used, size: size.filter(|_| !has_no_size), has_no_size }
    }

    pub fn percent(&self) -> Option<i64> {
        percent(self.used, self.size?)
    }

    /// `3.2Gi of 10Gi · 32%`.
    pub fn said(&self) -> String {
        let mut said = Unit::Bytes.say(self.used);
        if self.has_no_size {
            return said + " (no fixed size)";
        }
        said.extend(self.size.map(|size| format!(" of {}", Unit::Bytes.say(size))));
        said.extend(self.percent().map(|percent| format!(" · {percent}%")));
        said
    }
}

/// When a volume is full that has `free` bytes and fills by `fills` a second. `None` where
/// nobody measured how fast it fills.
pub fn forecast(free: Option<f64>, fills: Option<f64>) -> Option<Chip> {
    let fills = fills.filter(|fills| !fills.is_nan())?;
    let left = free.filter(|_| fills > 0.0).map(|free| free.max(0.0) / fills);
    let Some(left) = left.filter(|left| *left < FARTHEST) else {
        return Some(Chip::new("not filling"));
    };
    Some(Chip { text: format!("full in ~{}", about(left)), is_alert: left < DAY })
}

/// `40 min`, `5 h`, `3 d`.
fn about(seconds: f64) -> String {
    match seconds {
        ..3_600.0 => format!("{:.0} min", (seconds / 60.0).round().max(1.0)),
        ..172_800.0 => format!("{:.0} h", (seconds / 3_600.0).round()),
        _ => format!("{:.0} d", (seconds / DAY).round()),
    }
}

/// Where a line goes from `last` if it goes on by `fills` a second: until it is full or until
/// `end`, whichever is first. `None` where it doesn't get there.
pub fn projection(last: Point, fills: f64, size: f64, end: i64) -> Option<Point> {
    let (at, used) = last;
    if !(fills > 0.0 && end > at && size > used) {
        return None;
    }
    // A number that is too large for it is the largest there is.
    let full = at.saturating_add(((size - used) / fills * 1_000.0) as i64);
    let stop = end.min(full);
    let more = fills * stop.saturating_sub(at) as f64 / 1_000.0;
    let value = if stop == full { size } else { size.min(used + more) };
    Some((stop, value))
}

/// What is in a claim's volume, against its size, and where that goes. `kept_from`: from when
/// on Prometheus has something, if it says so, in seconds since 1970.
pub fn filled(reading: &Reading, id: &str, kept_from: Option<i64>, zone: Zone) -> Panel {
    let mut chart = chart_of(reading, "Used", Unit::Bytes, kept_from, zone);
    let used = line(reading, "filled", "used", &chart);
    let sizes = line(reading, "filled", "capacity", &chart);
    chart.series.push(series("used", "Used", &used, &chart));
    let newest = used.last().copied();
    let size = sizes.last().map(|(_, size)| *size);
    let volume = newest.map(|(_, used)| Volume::new(used, size));
    let mut chip = None;
    let mut why = None;
    if let Some(size) = size {
        if size > NO_SIZE {
            why = Some(format!(
                "The volume says that it has {}, as EFS does: it has no fixed size, so there is \
                 no share of it and no forecast.",
                Unit::Bytes.say(size)
            ));
        } else {
            let now = |name| part(reading, "fills", name).next().and_then(|line| line.last());
            let (free, fills) = (now("free"), now("fills"));
            chip = forecast(free, fills);
            chart.series.extend(level(Level::Whole, "capacity", sizes));
            let end = chart.window.end.saturating_add(chart.window.length() / 4);
            let to = newest.zip(fills);
            let to = to.and_then(|(last, fills)| Some((last, projection(last, fills, size, end)?)));
            if let Some((last, to)) = to {
                let line = Series::new("forecast", "forecast", vec![vec![last, to]]);
                chart.series.push(Series { role: Role::Projection, ..line });
                chart.window.end = end;
            }
        }
    }
    let mut panel = Panel::new(format!("volume/{id}/used"), chart, From::Kubelet);
    panel.headline = volume.map(|volume| volume.said());
    panel.chips.extend(chip);
    panel.why = why;
    panel
}

/// Which part of a volume's places for files is taken.
pub fn inodes(reading: &Reading, id: &str, kept_from: Option<i64>, zone: Zone) -> Panel {
    let mut chart = chart_of(reading, "Inodes used", Unit::Ratio, kept_from, zone);
    let lines = reading.series("inodes");
    let used = lines.first().map(|line| within(line, &chart)).unwrap_or_default();
    chart.series.push(series("inodes", "Inodes used", &used, &chart));
    let mut panel = Panel::new(format!("volume/{id}/inodes"), chart, From::Kubelet);
    panel.now(used.last().map(|(_, value)| *value));
    panel
}

/// What is in every volume that was asked for, by namespace and claim.
pub fn volumes(reading: &Reading) -> BTreeMap<(String, String), Volume> {
    let of = |name| {
        part(reading, "volumes", name).filter_map(|line| {
            let label = |name| Some(line.label(name).to_owned()).filter(|it| !it.is_empty());
            Some(((label("namespace")?, label("persistentvolumeclaim")?), line.last()?))
        })
    };
    let sizes: BTreeMap<_, _> = of("capacity").collect();
    of("used").map(|(id, used)| (id.clone(), Volume::new(used, sizes.get(&id).copied()))).collect()
}
