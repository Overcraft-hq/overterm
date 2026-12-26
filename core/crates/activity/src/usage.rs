//! What a process uses: counters as they are read, and what two readings say
//! of the time between them.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use crate::process::Id;

/// One reading of a process's counters. What a system doesn't count, or won't
/// say, is `None`, never 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Usage {
    /// When it was read, in nanoseconds of a clock that only goes on
    /// ([`System::uptime`](crate::system::System::uptime)).
    pub time: u64,
    /// Processor time so far, the program's and the system's for it, in
    /// nanoseconds.
    pub cpu: u64,
    /// What it costs the computer, as the system's own tool counts it:
    /// Activity Monitor's Memory (macOS), what it shares with nobody (Linux),
    /// Task Manager's private working set (Windows).
    pub memory: u64,
    /// What of it is in memory now, shared pages counted.
    pub resident: u64,
    pub threads: u32,
    pub running_threads: Option<u32>,
    pub priority: Option<i32>,
    /// In nanojoules, an estimate.
    pub energy: Option<u64>,
    pub idle_wakeups: Option<u64>,
    pub interrupt_wakeups: Option<u64>,
    pub disk_read: Option<u64>,
    pub disk_written: Option<u64>,
}

/// What a process used between two readings, a second.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rates {
    /// Nanoseconds between the two.
    pub interval: u64,
    /// 100 is one core.
    pub cpu: f64,
    /// Watts, an estimate.
    pub energy: Option<f64>,
    pub idle_wakeups: Option<f64>,
    pub interrupt_wakeups: Option<f64>,
    pub disk_read: Option<f64>,
    pub disk_written: Option<f64>,
}

impl Rates {
    /// Less between two readings is noise.
    pub const LEAST: Duration = Duration::from_millis(250);
    /// More would be an average over a gap, shown as if it were now: three
    /// times the slowest pace that is sampled at.
    pub const MOST: Duration = Duration::from_secs(15);

    /// `None` when there is too little between them, or a counter went back:
    /// then they aren't the same process's.
    pub fn between(before: &Usage, now: &Usage) -> Option<Self> {
        let interval = now.time.checked_sub(before.time)?;
        if u128::from(interval) < Self::LEAST.as_nanos() {
            return None;
        }
        let nanos = interval as f64;
        let seconds = nanos / 1e9;
        // A counter that one of the two readings lacks has no rate; one that
        // went back spoils them all.
        let per_second = |before: Option<u64>, now: Option<u64>| match (before, now) {
            (Some(before), Some(now)) => {
                now.checked_sub(before).map(|more| Some(more as f64 / seconds))
            }
            _ => Some(None),
        };
        let energy = match (before.energy, now.energy) {
            // Nanojoules over nanoseconds.
            (Some(before), Some(now)) => now.checked_sub(before).map(|more| more as f64 / nanos),
            _ => None,
        };
        Some(Self {
            interval,
            cpu: now.cpu.checked_sub(before.cpu)? as f64 / nanos * 100.0,
            energy,
            idle_wakeups: per_second(before.idle_wakeups, now.idle_wakeups)?,
            interrupt_wakeups: per_second(before.interrupt_wakeups, now.interrupt_wakeups)?,
            disk_read: per_second(before.disk_read, now.disk_read)?,
            disk_written: per_second(before.disk_written, now.disk_written)?,
        })
    }
}

/// Each process's last reading, and the rates last given for it.
///
/// A reading is kept for as long as its process runs, whoever asked about it
/// last: were it kept only for what the latest reader asked, two readers that
/// take turns would each find the other's gone, and show 0 % for ever.
#[derive(Debug, Default)]
pub struct Baselines(HashMap<Id, Baseline>);

#[derive(Debug)]
struct Baseline {
    usage: Usage,
    rates: Option<Rates>,
}

impl Baselines {
    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The rates to show for `id` after this reading. A first reading has
    /// none, nor has one after a long gap; a reading too soon after the last
    /// is answered with the rates given then, and doesn't shorten the next
    /// interval.
    pub fn record(&mut self, id: Id, usage: Usage) -> Option<Rates> {
        let Some(known) = self.0.get_mut(&id) else {
            self.0.insert(id, Baseline { usage, rates: None });
            return None;
        };
        let passed = Duration::from_nanos(usage.time.saturating_sub(known.usage.time));
        if usage.time >= known.usage.time && passed < Rates::LEAST {
            return known.rates;
        }
        let rates = if passed > Rates::MOST { None } else { Rates::between(&known.usage, &usage) };
        *known = Baseline { usage, rates };
        rates
    }

    /// The rates last given, with no new reading.
    pub fn rates(&self, id: Id) -> Option<Rates> {
        self.0.get(&id)?.rates
    }

    /// Forgets what no longer runs, and nothing else.
    pub fn keep(&mut self, live: &HashSet<Id>) {
        self.0.retain(|id, _| live.contains(id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: u64 = 1_000_000_000;

    fn at(time: u64, cpu: u64) -> Usage {
        Usage { time, cpu, idle_wakeups: Some(cpu / 1_000_000), ..Usage::default() }
    }

    #[test]
    fn rates_are_over_the_time_that_passed() {
        let before = Usage { energy: Some(1_000), disk_read: Some(100), ..at(SECOND, 0) };
        let now = Usage {
            energy: Some(1_000 + 4 * SECOND),
            disk_read: Some(4_196),
            ..at(3 * SECOND, 3 * SECOND)
        };
        let rates = Rates::between(&before, &now).unwrap();
        assert_eq!((rates.interval, rates.cpu), (2 * SECOND, 150.0));
        assert_eq!((rates.energy, rates.disk_read), (Some(2.0), Some(2_048.0)));
        assert_eq!(rates.idle_wakeups, Some(1_500.0));
        assert_eq!(rates.disk_written, None, "not counted isn't 0");
    }

    #[test]
    fn a_first_reading_has_no_rate_and_two_close_ones_neither() {
        let id = Id::new(10, 1);
        let mut baselines = Baselines::default();
        assert_eq!(baselines.record(id, at(SECOND, 0)), None);
        let rates = baselines.record(id, at(2 * SECOND, SECOND)).unwrap();
        assert_eq!(rates.cpu, 100.0);
        // 10 ms later: the same again, and the next is measured from before.
        let soon = at(2 * SECOND + 10_000_000, SECOND + 10_000_000);
        assert_eq!(baselines.record(id, soon), Some(rates));
        let next = baselines.record(id, at(4 * SECOND, SECOND)).unwrap();
        assert_eq!((next.cpu, next.interval), (0.0, 2 * SECOND));
    }

    #[test]
    fn a_long_gap_and_a_counter_that_went_back_begin_again() {
        let id = Id::new(10, 1);
        let mut baselines = Baselines::default();
        baselines.record(id, at(SECOND, SECOND));
        assert_eq!(baselines.record(id, at(60 * SECOND, 30 * SECOND)), None);
        assert_eq!(baselines.record(id, at(61 * SECOND, 30 * SECOND)).unwrap().cpu, 0.0);
        assert_eq!(baselines.record(id, at(62 * SECOND, 0)), None);
        assert_eq!(baselines.rates(id), None);
    }

    #[test]
    fn two_readers_taking_turns_keep_each_others_readings() {
        let (one, two) = (Id::new(10, 1), Id::new(11, 1));
        let mut baselines = Baselines::default();
        baselines.record(one, at(SECOND, 0));
        baselines.record(two, at(2 * SECOND, 0));
        baselines.keep(&HashSet::from([one, two]));
        assert_eq!(baselines.record(one, at(3 * SECOND, SECOND)).unwrap().cpu, 50.0);
        baselines.keep(&HashSet::from([two]));
        assert_eq!(baselines.len(), 1);
    }
}
