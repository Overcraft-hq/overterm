//! The computer as a whole.

use std::time::Duration;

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
}
