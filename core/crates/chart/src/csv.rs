//! A chart's values for a spreadsheet.

use std::collections::{BTreeMap, BTreeSet};

use crate::{Chart, Hidden, Point, Role, Unit, Zone};

impl Chart {
    /// The values that are shown, as CSV (RFC 4180): `time`, in UTC, then a column for each
    /// series, with its unit in the title. There is a row for each moment at which something
    /// was measured. What wasn't is empty there: a gap stays a gap. A level has what it was
    /// then.
    pub fn csv(&self, hidden: &Hidden) -> String {
        let shown: Vec<_> = self.series.iter().filter(|series| hidden.shows(series)).collect();
        let is_inside = |point: &&Point| self.window.has(point.0);
        let moments = |is_measured: bool| -> BTreeSet<i64> {
            let series = shown.iter().filter(|series| series.role.is_measured() == is_measured);
            series.flat_map(|series| series.points().filter(is_inside)).map(|(at, _)| *at).collect()
        };
        let mut rows = moments(true);
        if rows.is_empty() {
            rows = moments(false);
        }
        let columns: Vec<BTreeMap<i64, f64>> =
            shown.iter().map(|series| series.points().copied().collect()).collect();
        let unit = self.unit.name();
        let titles = shown.iter().map(|series| cell(&format!("{} ({unit})", series.name)));
        let mut lines = vec![std::iter::once("time".to_owned()).chain(titles).collect::<Vec<_>>()];
        for at in rows {
            let value = |(series, values): (&&crate::Series, &BTreeMap<i64, f64>)| {
                let value = match series.role {
                    Role::Level(_) => series.held(at),
                    _ => values.get(&at).copied(),
                };
                value.map(number).unwrap_or_default()
            };
            let values = shown.iter().zip(&columns).map(value);
            lines.push(std::iter::once(Zone::UTC.iso(at)).chain(values).collect());
        }
        lines.into_iter().map(|line| line.join(",") + "\n").collect()
    }
}

/// As a spreadsheet reads it, in the unit itself and in no larger one.
fn number(value: f64) -> String {
    match value {
        _ if value.is_infinite() => if value > 0.0 { "+Inf" } else { "-Inf" }.into(),
        // No `-0`.
        _ => format!("{}", value + 0.0),
    }
}

/// `text` as a cell of a CSV. It is what somebody likes to call something, and a spreadsheet runs a cell that begins like a
/// formula: with a `'` before it it is text.
pub fn cell(text: &str) -> String {
    let is_run = text.starts_with(['=', '+', '-', '@', '\t', '\r']);
    let text = if is_run { format!("'{text}") } else { text.to_owned() };
    match text.contains([',', '"', '\n', '\r']) {
        true => format!("\"{}\"", text.replace('"', "\"\"")),
        false => text,
    }
}

impl Unit {
    /// What a column's values are.
    fn name(self) -> &'static str {
        match self {
            Self::Count => "count",
            Self::Cores => "cores",
            Self::Bytes | Self::Memory => "bytes",
            Self::BytesPerSecond | Self::MemoryPerSecond => "bytes/s",
            Self::Ratio => "ratio",
            Self::PerSecond => "per second",
            Self::Seconds => "seconds",
            Self::Watts => "W",
            Self::Celsius => "°C",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Level, Series, Window};

    const START: i64 = 1_800_000_000_000;

    #[test]
    fn a_gap_is_an_empty_cell_and_a_level_holds() {
        let window = Window { start: START, end: START + 90_000 };
        let mut chart = Chart::new("CPU", Unit::Cores, window, 30_000);
        let at = |count: i64| START + count * 30_000;
        let level = Series {
            runs: vec![vec![(at(1), 1.0), (at(2), 2.0)]],
            ..Series::level(Level::Limit, "limit", "limit", 0.0)
        };
        chart.series = vec![
            Series::new("a", "a", vec![vec![(at(0), 0.25), (at(1), 1e16)], vec![(at(9), 9.0)]]),
            Series::new("b", "=b, \"c\"", vec![vec![(at(0), f64::NAN), (at(2), -0.0)]]),
            level,
            Series { role: Role::Projection, ..Series::new("to", "to", vec![vec![(at(2), 7.0)]]) },
        ];
        let all = "time,a (cores),\"'=b, \"\"c\"\" (cores)\",limit (cores),to (cores)\n\
                   2027-01-15T08:00:00Z,0.25,,1,\n\
                   2027-01-15T08:00:30Z,10000000000000000,,1,\n\
                   2027-01-15T08:01:00Z,,0,2,7\n";
        assert_eq!(chart.csv(&Hidden::default()), all);
        let hidden = Hidden { series: ["a".into(), "b".into()].into(), beside: false };
        let levels =
            "time,limit (cores),to (cores)\n2027-01-15T08:00:30Z,1,\n2027-01-15T08:01:00Z,2,7\n";
        assert_eq!(chart.csv(&hidden), levels);
        let hidden = Hidden { beside: true, ..hidden };
        assert_eq!(chart.csv(&hidden), "time\n");
    }

    #[test]
    fn a_number_is_written_so_that_it_can_be_read() {
        let values = [f64::INFINITY, f64::NEG_INFINITY, 0.1, -3.0];
        assert_eq!(values.map(number), ["+Inf", "-Inf", "0.1", "-3"]);
    }
}
