//! The computer as a whole.

use std::time::Duration;

use crate::column::MISSING;
use crate::text::{bytes, size};

/// The system's own counters at one moment, as every system can give them.
/// What one doesn't have is `None`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Counters {
    /// Each core's time so far, busy and all, in whatever unit. Empty if the
    /// system didn't say: [`Meters::cpu`] never says anything then.
    pub cores: Vec<Core>,
    /// How many of the cores are fast and how many are saving, where a
    /// computer has both.
    pub kinds: Option<(usize, usize)>,
    /// In bytes.
    pub memory: u64,
    /// What programs hold, less what they may lose.
    pub app: u64,
    /// What must stay in memory.
    pub wired: Option<u64>,
    pub compressed: Option<u64>,
    /// Files kept in memory because there is room.
    pub cached: u64,
    pub pressure: Option<Pressure>,
    pub swap_used: Option<u64>,
    pub swap: Option<u64>,
    /// The length of the queue over 1, 5 and 15 minutes.
    pub load: Option<[f64; 3]>,
    /// Since it was started.
    pub up: Option<Duration>,
    pub thermal: Option<Thermal>,
    pub low_power: Option<bool>,
    /// Every interface's but the one to itself, received and sent.
    pub network: Option<Transfer<u64>>,
    /// Every disk's, read and written.
    pub disk: Option<Transfer<u64>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Core {
    pub busy: u64,
    pub all: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Transfer<T> {
    pub into: T,
    pub out: T,
}

/// How short of memory the computer is, in its own words.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Pressure {
    Normal,
    Warning,
    Critical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Thermal {
    Nominal,
    Fair,
    Serious,
    Critical,
}

/// What a page shows: the counters, and the rates since the last reading.
#[derive(Debug, Clone, PartialEq)]
pub struct Meters {
    pub counters: Counters,
    /// Each core's busy share since the last reading, 0 to 1. Empty at first:
    /// never a 0 that wasn't measured.
    pub cores: Vec<f64>,
    /// Bytes a second.
    pub network: Option<Transfer<f64>>,
    pub disk: Option<Transfer<f64>>,
}

impl Meters {
    pub fn new(counters: Counters, before: Option<(&Counters, Duration)>) -> Self {
        let mut cores = Vec::new();
        let mut network = None;
        let mut disk = None;
        if let Some((before, time)) = before {
            if before.cores.len() == counters.cores.len() {
                cores = counters
                    .cores
                    .iter()
                    .zip(&before.cores)
                    .map(|(now, then)| {
                        let all = now.all.checked_sub(then.all).filter(|all| *all > 0)?;
                        let busy = now.busy.saturating_sub(then.busy);
                        Some((busy as f64 / all as f64).min(1.0))
                    })
                    .collect::<Option<Vec<f64>>>()
                    .unwrap_or_default();
            }
            network = rate(before.network, counters.network, time);
            disk = rate(before.disk, counters.disk, time);
        }
        Self { counters, cores, network, disk }
    }

    /// The whole processor's busy share.
    pub fn cpu(&self) -> Option<f64> {
        (!self.cores.is_empty()).then(|| self.cores.iter().sum::<f64>() / self.cores.len() as f64)
    }

    /// The memory in use, as the system's own tool adds it up.
    pub fn used(&self) -> u64 {
        let counters = &self.counters;
        let used = counters.app
            + counters.wired.unwrap_or_default()
            + counters.compressed.unwrap_or_default();
        used.min(counters.memory)
    }
}

/// One of the computer's figures in words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Figure {
    pub label: &'static str,
    pub value: String,
    /// What it counts.
    pub help: Option<String>,
    pub warns: bool,
}

impl Meters {
    /// Those that this system tells of. A rate that isn't there yet, with the
    /// first reading, is [`MISSING`](crate::column::MISSING); what the system
    /// never says is left out.
    pub fn figures(&self) -> Vec<Figure> {
        let it = &self.counters;
        let figure = |label, value| Figure { label, value, help: None, warns: false };
        let parts = [("wired", it.wired), ("compressed", it.compressed)];
        let parts = parts.iter().filter_map(|(name, part)| Some((*name, (*part)?)));
        let parts: String = [("Programs", it.app)]
            .into_iter()
            .chain(parts)
            .map(|(name, part)| format!("{name} {}, ", bytes(part)))
            .collect();
        let mut figures = vec![Figure {
            help: Some(format!("{parts}files kept because there is room {}", bytes(it.cached))),
            ..figure("Memory", format!("{} of {}", bytes(self.used()), bytes(it.memory)))
        }];
        figures.extend(it.pressure.map(|pressure| {
            Figure {
                warns: pressure != Pressure::Normal,
                ..figure(
                    "Pressure",
                    match pressure {
                        Pressure::Normal => "normal",
                        Pressure::Warning => "warning",
                        Pressure::Critical => "critical",
                    }
                    .to_owned(),
                )
            }
        }));
        figures.extend(it.swap.map(|swap| {
            let used = it.swap_used.map(bytes).unwrap_or_else(|| MISSING.to_owned());
            let said = if swap == 0 { "none".into() } else { format!("{used} of {}", bytes(swap)) };
            figure("Swap", said)
        }));
        figures.extend(it.load.map(|load| Figure {
            help: Some("What waits for a core or has one, over 1, 5 and 15 minutes".into()),
            ..figure("Load", load.map(|it| format!("{it:.2}")).join(" "))
        }));
        let rate = |rate: Option<Transfer<f64>>, into, out| match rate {
            Some(rate) => {
                let each = |rate: f64| size(rate.max(0.0) as u64);
                format!("{into} {}/s {out} {}/s", each(rate.into), each(rate.out))
            }
            None => MISSING.to_owned(),
        };
        figures.extend(it.network.map(|_| Figure {
            help: Some("Received ↓ and sent ↑ by every interface but the one to itself".into()),
            ..figure("Network", rate(self.network, "↓", "↑"))
        }));
        figures.extend(it.disk.map(|_| Figure {
            help: Some("Read and written on every disk".into()),
            ..figure("Disk", rate(self.disk, "R", "W"))
        }));
        figures.extend(it.up.map(|up| figure("Up", long(up))));
        figures.extend(it.thermal.map(|thermal| {
            Figure {
                warns: thermal != Thermal::Nominal,
                ..figure(
                    "Thermal",
                    match thermal {
                        Thermal::Nominal => "nominal",
                        Thermal::Fair => "fair",
                        Thermal::Serious => "serious",
                        Thermal::Critical => "critical",
                    }
                    .to_owned(),
                )
            }
        }));
        let saves = it.low_power.filter(|is_on| *is_on);
        figures.extend(saves.map(|_| figure("Low power", "on".into())));
        figures
    }
}

/// `3 d 4 h`, `4 h 12 min`, `12 min`.
fn long(time: Duration) -> String {
    let minutes = time.as_secs() / 60;
    match (minutes / 1_440, minutes / 60 % 24, minutes % 60) {
        (0, 0, minutes) => format!("{minutes} min"),
        (0, hours, minutes) => format!("{hours} h {minutes} min"),
        (days, hours, _) => format!("{days} d {hours} h"),
    }
}

/// `None` where a counter went back: an interface or a disk has gone.
fn rate(
    before: Option<Transfer<u64>>,
    now: Option<Transfer<u64>>,
    time: Duration,
) -> Option<Transfer<f64>> {
    let (before, now) = (before?, now?);
    let seconds = Some(time.as_secs_f64()).filter(|seconds| *seconds > 0.0)?;
    let per_second = |before: u64, now: u64| Some(now.checked_sub(before)? as f64 / seconds);
    Some(Transfer {
        into: per_second(before.into, now.into)?,
        out: per_second(before.out, now.out)?,
    })
}

/// What a process keeps from sleeping. What it says of why is its own text,
/// and isn't kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct SleepHold {
    pub system: bool,
    pub display: bool,
}

impl SleepHold {
    pub fn is_empty(self) -> bool {
        !self.system && !self.display
    }

    /// `System, Display`.
    pub fn words(self) -> &'static str {
        match (self.system, self.display) {
            (true, true) => "System, Display",
            (true, false) => "System",
            (false, true) => "Display",
            (false, false) => "",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_first_reading_has_no_rates() {
        let cores = |busy, all| vec![Core { busy, all }, Core { busy: 0, all }];
        let first = Counters {
            cores: cores(50, 100),
            network: Some(Transfer { into: 1_000, out: 0 }),
            disk: Some(Transfer { into: 9, out: 9 }),
            memory: 100,
            app: 90,
            wired: Some(20),
            ..Counters::default()
        };
        let meters = Meters::new(first.clone(), None);
        assert_eq!((meters.cpu(), meters.network), (None, None));
        assert_eq!(meters.used(), 100, "never more than there is");
        let now = Counters {
            cores: cores(150, 300),
            network: Some(Transfer { into: 5_000, out: 200 }),
            disk: Some(Transfer { into: 3, out: 10 }),
            ..first.clone()
        };
        let meters = Meters::new(now, Some((&first, Duration::from_secs(2))));
        assert_eq!(meters.cores, [0.5, 0.0]);
        assert_eq!(meters.cpu(), Some(0.25));
        assert_eq!(meters.network, Some(Transfer { into: 2_000.0, out: 100.0 }));
        assert_eq!(meters.disk, None, "a disk was taken out");
        let same = Meters::new(first.clone(), Some((&first, Duration::from_secs(2))));
        assert_eq!(same.cpu(), None, "nothing was counted");
    }

    #[test]
    fn a_figure_is_said_or_left_out() {
        let said = |meters: &Meters| {
            let line = |it: Figure| format!("{}: {}", it.label, it.value);
            meters.figures().into_iter().map(line).collect::<Vec<_>>()
        };
        // As Windows tells: no pressure, no load, no thermal state.
        let first = Counters {
            memory: 16 << 30,
            app: 4 << 30,
            swap: Some(0),
            network: Some(Transfer { into: 0, out: 0 }),
            up: Some(Duration::from_secs(4 * 3_600 + 720)),
            low_power: Some(false),
            ..Counters::default()
        };
        assert_eq!(
            said(&Meters::new(first.clone(), None)),
            ["Memory: 4.0 GB of 16.0 GB", "Swap: none", "Network: —", "Up: 4 h 12 min"]
        );
        let now = Counters {
            pressure: Some(Pressure::Warning),
            swap: Some(2 << 30),
            swap_used: Some(1 << 30),
            load: Some([1.0, 2.5, 3.25]),
            network: Some(Transfer { into: 4 << 20, out: 0 }),
            up: Some(Duration::from_secs(3 * 86_400 + 60)),
            thermal: Some(Thermal::Fair),
            low_power: Some(true),
            ..first.clone()
        };
        let meters = Meters::new(now, Some((&first, Duration::from_secs(2))));
        assert_eq!(
            said(&meters),
            [
                "Memory: 4.0 GB of 16.0 GB",
                "Pressure: warning",
                "Swap: 1.0 GB of 2.0 GB",
                "Load: 1.00 2.50 3.25",
                "Network: ↓ 2.0 MB/s ↑ 0 B/s",
                "Up: 3 d 0 h",
                "Thermal: fair",
                "Low power: on",
            ]
        );
        let warns: Vec<_> = meters.figures().into_iter().filter(|it| it.warns).collect();
        assert_eq!(warns.iter().map(|it| it.label).collect::<Vec<_>>(), ["Pressure", "Thermal"]);
    }
}
