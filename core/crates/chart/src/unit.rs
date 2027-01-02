//! How numbers are said.

/// What a chart's numbers are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Unit {
    #[default]
    Count,
    /// CPU, said in thousandths of one: `750m`.
    Cores,
    /// Said as Kubernetes writes them: `410Mi`.
    Bytes,
    BytesPerSecond,
    /// The same bytes, said as a computer's own tools do: `410 MB`.
    Memory,
    MemoryPerSecond,
    /// A part of a whole, said in percent.
    Ratio,
    PerSecond,
    Seconds,
    Watts,
    Celsius,
}

/// `used` of `whole`, in whole percent. `None` where there is no whole.
pub fn percent(used: f64, whole: f64) -> Option<i64> {
    let is_one = used.is_finite() && whole.is_finite() && whole > 0.0;
    is_one.then(|| (used / whole * 100.0).round() as i64)
}

const BYTES: [(&str, i32); 6] = [("Ei", 6), ("Pi", 5), ("Ti", 4), ("Gi", 3), ("Mi", 2), ("Ki", 1)];

fn bytes(value: f64) -> String {
    let of = |(unit, power): (&str, i32)| (value / 1_024_f64.powi(power), unit.to_owned());
    match BYTES.into_iter().map(of).find(|(value, _)| *value >= 1.0) {
        // What would be `10.0` is `10`.
        Some((value, unit)) if value < 9.95 => format!("{value:.1}{unit}"),
        Some((value, unit)) => format!("{value:.0}{unit}"),
        None => format!("{value:.0}B"),
    }
}

/// With a digit after the point below 100: `64.0 MB`, `640 MB`, `1.2 GB`.
fn memory(value: f64) -> String {
    const UNITS: [&str; 7] = ["B", "KB", "MB", "GB", "TB", "PB", "EB"];
    if value >= 1e30 {
        return plain(value) + " B";
    }
    let (mut amount, mut unit) = (value, 0);
    while amount >= 1_024.0 && unit + 1 < UNITS.len() {
        (amount, unit) = (amount / 1_024.0, unit + 1);
    }
    let digits = usize::from(unit > 0 && amount < 100.0);
    format!("{amount:.digits$} {}", UNITS[unit])
}

/// A number of any size, in three digits.
fn plain(value: f64) -> String {
    format!("{value:.2e}")
}

impl Unit {
    /// `750m`, `1.2Gi`, `40%`.
    pub fn say(self, value: f64) -> String {
        if value.is_nan() {
            return "NaN".into();
        } else if value.is_infinite() {
            return if value > 0.0 { "+Inf" } else { "-Inf" }.into();
        }
        // No `-0`.
        let value = if value == 0.0 { 0.0 } else { value };
        let size = value.abs();
        // Bytes have larger units.
        let has_unit = self.is_bytes() && value > 0.0 && value < 1e33;
        if size >= 1e15 && !has_unit {
            return match self {
                Self::Count => plain(value),
                Self::Cores => plain(value) + " cores",
                Self::Bytes | Self::Memory => plain(value) + " B",
                Self::BytesPerSecond | Self::MemoryPerSecond => plain(value) + " B/s",
                Self::Ratio => plain(value * 100.0) + "%",
                Self::PerSecond => plain(value) + "/s",
                Self::Seconds => plain(value) + " s",
                Self::Watts => plain(value) + " W",
                Self::Celsius => plain(value) + " °C",
            };
        }
        let is_whole = value.fract() == 0.0;
        match self {
            Self::Count if is_whole => format!("{value:.0}"),
            Self::Count => format!("{value:.1}"),
            Self::Cores => format!("{:.0}m", value * 1_000.0),
            Self::Bytes => bytes(value),
            Self::BytesPerSecond => bytes(value) + "/s",
            Self::Memory => memory(value),
            Self::MemoryPerSecond => memory(value) + "/s",
            Self::Ratio => format!("{:.0}%", value * 100.0),
            Self::PerSecond if size >= 1_000.0 => format!("{:.1}k/s", value / 1_000.0),
            Self::PerSecond if size >= 10.0 || is_whole => format!("{value:.0}/s"),
            Self::PerSecond => format!("{value:.2}/s"),
            Self::Seconds if size >= 10.0 || is_whole => format!("{value:.0} s"),
            Self::Seconds if size >= 1.0 => format!("{value:.2} s"),
            Self::Seconds if size >= 0.001 => format!("{:.0} ms", value * 1e3),
            Self::Seconds => format!("{:.0} µs", value * 1e6),
            Self::Watts if size >= 100.0 => format!("{value:.0} W"),
            Self::Watts => format!("{value:.1} W"),
            Self::Celsius => format!("{value:.0} °C"),
        }
    }

    pub(crate) fn is_bytes(self) -> bool {
        matches!(self, Self::Bytes | Self::BytesPerSecond | Self::Memory | Self::MemoryPerSecond)
    }

    /// The top of a chart on which everything is nought.
    pub(crate) fn least_top(self) -> f64 {
        match self {
            Self::Cores => 0.1,
            Self::Bytes | Self::Memory => 1_048_576.0,
            Self::BytesPerSecond | Self::MemoryPerSecond => 1_024.0,
            Self::Watts | Self::Celsius => 100.0,
            Self::Count | Self::Ratio | Self::PerSecond | Self::Seconds => 1.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_is_said_in_its_unit() {
        use Unit::*;
        for (unit, value, said) in [
            (Count, 3.0, "3"),
            (Count, 2.5, "2.5"),
            (Cores, 0.75, "750m"),
            (Cores, 12.0, "12000m"),
            (Bytes, 0.0, "0B"),
            (Bytes, 1_023.0, "1023B"),
            (Bytes, 1_536.0, "1.5Ki"),
            (Bytes, 9.97 * 1_024.0, "10Ki"),
            (Bytes, 268_435_456.0, "256Mi"),
            (Bytes, 9_223_372_036_854_775_808.0, "8.0Ei"),
            (BytesPerSecond, 2_048.0, "2.0Ki/s"),
            (Memory, 0.0, "0 B"),
            (Memory, 1_023.0, "1023 B"),
            (Memory, 429_916_160.0, "410 MB"),
            (Memory, 67_108_864.0, "64.0 MB"),
            (Memory, 1_288_490_188.8, "1.2 GB"),
            (MemoryPerSecond, 1_288_490_188.8, "1.2 GB/s"),
            (Ratio, 0.404, "40%"),
            (PerSecond, 1_500.0, "1.5k/s"),
            (PerSecond, 12.4, "12/s"),
            (PerSecond, 0.25, "0.25/s"),
            (Seconds, 0.0, "0 s"),
            (Seconds, 90.0, "90 s"),
            (Seconds, 1.25, "1.25 s"),
            (Seconds, 0.25, "250 ms"),
            (Seconds, 0.000_25, "250 µs"),
            (Watts, 61.44, "61.4 W"),
            (Watts, 251.4, "251 W"),
            (Celsius, 71.0, "71 °C"),
            (Count, -0.0, "0"),
        ] {
            assert_eq!(unit.say(value), said, "{unit:?} {value}");
        }
    }

    #[test]
    fn a_number_of_any_size_is_said() {
        use Unit::*;
        const ALL: [Unit; 11] = [
            Count,
            Cores,
            Bytes,
            BytesPerSecond,
            Memory,
            MemoryPerSecond,
            Ratio,
            PerSecond,
            Seconds,
            Watts,
            Celsius,
        ];
        assert_eq!(Count.say(f64::NAN), "NaN");
        assert_eq!([f64::INFINITY, f64::NEG_INFINITY].map(|it| Bytes.say(it)), ["+Inf", "-Inf"]);
        assert_eq!((Count.say(1.5e18), Bytes.say(-1e15)), ("1.50e18".into(), "-1.00e15 B".into()));
        for unit in ALL {
            for value in [f64::MAX, f64::MIN, f64::MIN_POSITIVE, 1e15, -1e15, 1e33] {
                let said = unit.say(value);
                assert!(said.chars().count() < 20, "{unit:?}: {said}");
            }
        }
    }

    #[test]
    fn a_part_of_nothing_is_none() {
        assert_eq!(percent(1.0, 3.0), Some(33));
        assert_eq!([percent(1.0, 0.0), percent(1.0, f64::NAN), percent(f64::NAN, 1.0)], [None; 3]);
        assert_eq!(percent(f64::MAX, f64::MIN_POSITIVE), Some(i64::MAX));
    }
}
