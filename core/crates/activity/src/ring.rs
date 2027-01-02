//! What was used over the last minutes, in memory alone.
//!
//! Times are nanoseconds of a clock that goes on while the computer sleeps
//! ([`Now::continuous`](crate::snapshot::Now)): a sleep is a gap, not minutes
//! moved up to now.
//!
//! - **A strip** for everything that was measured: 60 cells of 15 seconds,
//!   each with the most and the least processor use in it and the last memory
//!   use. A cell in which nothing was measured is a gap, never a zero. All
//!   cells are one block, so that a copy is one copy.
//! - **The detail** for at most 50 things: every sample of 15 minutes, and
//!   each minute's least, mean and most for an hour.
//!
//! A process's history is kept for 15 minutes after it ends, so that a server
//! that was stopped still shows its last ones.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use crate::context::TabId;
use crate::process::Id;
use crate::snapshot::{Facts, Snapshot};
use crate::usage::Rates;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Key {
    Process(Id),
    /// An agent with everything below it.
    Agent(Id),
    Tab(TabId),
    /// The computer: 100 is all of its cores.
    System,
}

impl Key {
    fn process(self) -> Option<Id> {
        match self {
            Self::Process(id) | Self::Agent(id) => Some(id),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Sample {
    /// 100 is one core.
    pub cpu: f64,
    pub memory: Option<f64>,
    pub energy: Option<f64>,
    pub idle_wakeups: Option<f64>,
    pub disk_read: Option<f64>,
    pub disk_written: Option<f64>,
}

impl Sample {
    fn of(facts: &Facts) -> Option<Self> {
        let rates = facts.rates.as_ref()?;
        Some(Self {
            cpu: rates.cpu,
            memory: facts.usage.map(|usage| usage.memory as f64),
            energy: rates.energy,
            idle_wakeups: rates.idle_wakeups,
            disk_read: rates.disk_read,
            disk_written: rates.disk_written,
        })
    }

    /// What one of the two lacks is left out of the sum.
    fn plus(self, other: Self) -> Self {
        let add = |one: Option<f64>, two: Option<f64>| match (one, two) {
            (Some(one), Some(two)) => Some(one + two),
            (one, two) => one.or(two),
        };
        Self {
            cpu: self.cpu + other.cpu,
            memory: add(self.memory, other.memory),
            energy: add(self.energy, other.energy),
            idle_wakeups: add(self.idle_wakeups, other.idle_wakeups),
            disk_read: add(self.disk_read, other.disk_read),
            disk_written: add(self.disk_written, other.disk_written),
        }
    }
}

const SECOND: u64 = 1_000_000_000;
pub const CELL: u64 = 15 * SECOND;
pub const CELLS: usize = 60;
const SPAN: u64 = 15 * 60 * SECOND;
const POINTS: usize = 900;
const MINUTE: u64 = 60 * SECOND;
const MINUTES: u64 = 60;
pub const DETAILS: usize = 50;
const KEEP_ENDED: u64 = SPAN;
const BREAK: u64 = Rates::MOST.as_nanos() as u64;
/// What the history may hold, the copy that the last reading has counted.
pub const CAP: usize = 4 << 20;

/// Fifteen seconds, in eight bytes: processor use in tenths of a percent,
/// memory in KiB.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Cell {
    high: u16,
    low: u16,
    memory: u32,
}

impl Cell {
    const EMPTY: Self = Self { high: u16::MAX, low: u16::MAX, memory: u32::MAX };

    fn is_empty(self) -> bool {
        self.high == u16::MAX
    }

    fn tenths(cpu: f64) -> u16 {
        // A cast from a float ends at the type's bounds.
        ((cpu * 10.0).round() as u16).min(u16::MAX - 1)
    }

    fn cpu(tenths: u16) -> f64 {
        f64::from(tenths) / 10.0
    }

    fn bytes(self) -> Option<f64> {
        (!self.is_empty() && self.memory != u32::MAX).then(|| f64::from(self.memory) * 1024.0)
    }
}

/// One sample of a detail. What wasn't measured isn't a number.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub time: u64,
    pub cpu: f32,
    pub memory: f32,
    pub energy: f32,
    pub idle_wakeups: f32,
    pub disk_read: f32,
    pub disk_written: f32,
}

impl Point {
    fn new(time: u64, sample: &Sample) -> Self {
        let float = |value: Option<f64>| value.map_or(f32::NAN, |value| value as f32);
        Self {
            time,
            cpu: sample.cpu as f32,
            memory: float(sample.memory),
            energy: float(sample.energy),
            idle_wakeups: float(sample.idle_wakeups),
            disk_read: float(sample.disk_read),
            disk_written: float(sample.disk_written),
        }
    }

    fn gap(time: u64) -> Self {
        Self { cpu: f32::NAN, ..Self::new(time, &Sample::default()) }
    }

    /// The line is broken here: nothing was measured for a while.
    pub fn is_gap(&self) -> bool {
        self.cpu.is_nan()
    }
}

/// A minute of a detail.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Minute {
    /// Its number on the history's clock.
    pub number: u64,
    pub samples: u32,
    pub cpu: Range,
    /// `None` where it wasn't measured.
    pub memory: Option<Range>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Range {
    pub low: f32,
    pub mean: f32,
    pub high: f32,
}

impl Range {
    fn at(value: f32) -> Self {
        Self { low: value, mean: value, high: value }
    }

    fn with(self, value: f32, samples: u32) -> Self {
        let samples = samples as f32;
        Self {
            low: self.low.min(value),
            mean: (self.mean * samples + value) / (samples + 1.0),
            high: self.high.max(value),
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Strip {
    /// Which 60 cells of the block are its own.
    slot: usize,
    /// The numbers of the newest cell and of the first ever.
    newest: u64,
    first: u64,
    ended: Option<u64>,
    last: Option<f32>,
}

#[derive(Debug, Clone, Default)]
struct Detail {
    points: Vec<Point>,
    minutes: Vec<Minute>,
    fed: u64,
}

#[derive(Debug, Clone)]
pub struct Ring {
    cap: usize,
    strips: HashMap<Key, Strip>,
    details: HashMap<Key, Detail>,
    cells: Vec<Cell>,
    free: Vec<usize>,
}

impl Default for Ring {
    fn default() -> Self {
        Self::with_cap(CAP)
    }
}

/// Copies there are at once: the sampler's, and the last reading's.
const COPIES: usize = 2;
/// A map's entry and its byte of bookkeeping, at the map's usual fullness.
const PER_STRIP: usize = (size_of::<(Key, Strip)>() + 1) * 8 / 7 + CELLS * size_of::<Cell>();

impl Ring {
    pub fn with_cap(cap: usize) -> Self {
        Self {
            cap,
            strips: HashMap::new(),
            details: HashMap::new(),
            cells: Vec::new(),
            free: Vec::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.strips.len()
    }

    pub fn is_empty(&self) -> bool {
        self.strips.is_empty()
    }

    pub fn has_detail(&self, key: Key) -> bool {
        self.details.contains_key(&key)
    }

    /// What one copy takes.
    pub fn bytes(&self) -> usize {
        self.cells.capacity() * size_of::<Cell>()
            + self.strips.capacity() * (size_of::<(Key, Strip)>() + 1)
            + self.free.capacity() * size_of::<usize>()
            + self.details.values().map(Detail::bytes).sum::<usize>()
    }

    // Writing.

    fn record(&mut self, key: Key, sample: &Sample, time: u64, in_detail: bool) {
        let number = time / CELL;
        let strip = match self.strips.get_mut(&key) {
            Some(strip) => strip,
            None => {
                let slot = self.free.pop().unwrap_or(self.cells.len() / CELLS);
                if slot * CELLS == self.cells.len() {
                    self.cells.resize(self.cells.len() + CELLS, Cell::EMPTY);
                } else {
                    self.cells[slot * CELLS..][..CELLS].fill(Cell::EMPTY);
                }
                let strip = Strip { slot, newest: number, first: number, ended: None, last: None };
                self.strips.entry(key).or_insert(strip)
            }
        };
        let cells = &mut self.cells[strip.slot * CELLS..][..CELLS];
        if number > strip.newest {
            for step in 1..=(number - strip.newest).min(CELLS as u64) {
                cells[((strip.newest + step) % CELLS as u64) as usize] = Cell::EMPTY;
            }
            strip.newest = number;
            strip.last = None;
        }
        if number + CELLS as u64 > strip.newest {
            let cell = &mut cells[(number % CELLS as u64) as usize];
            let cpu = Cell::tenths(sample.cpu);
            let was_empty = cell.is_empty();
            cell.high = if was_empty { cpu } else { cell.high.max(cpu) };
            cell.low = if was_empty { cpu } else { cell.low.min(cpu) };
            if let Some(memory) = sample.memory {
                cell.memory = ((memory / 1024.0).round() as u32).min(u32::MAX - 1);
            }
            if number == strip.newest {
                strip.last = Some(sample.cpu as f32);
            }
            strip.first = strip.first.min(number);
        }
        strip.ended = None;
        if in_detail {
            self.details.entry(key).or_default().record(sample, time);
        }
    }

    fn forget(&mut self, key: Key) {
        if let Some(strip) = self.strips.remove(&key) {
            self.free.push(strip.slot);
        }
        self.details.remove(&key);
    }

    /// Takes one reading: this user's processes, each pane's agent with
    /// everything below it, each tab, the computer. `focus` is what somebody
    /// looks at closely: it has a detail before anything else.
    pub fn merge(&mut self, snapshot: &Snapshot) {
        let time = snapshot.now.continuous;
        let sample = |id: Id| Sample::of(snapshot.facts.get(&id)?);
        let sum = |ids: &mut dyn Iterator<Item = Id>| ids.filter_map(sample).reduce(Sample::plus);

        let mut sums: Vec<(Key, Sample)> = Vec::new();
        let mut tabs: HashMap<TabId, HashSet<Id>> = HashMap::new();
        for pane in &snapshot.panes {
            tabs.entry(pane.tab).or_default().extend(pane.everything(snapshot));
            let Some((agent, _)) = pane.agent else { continue };
            let below = snapshot.table.descendants(agent, 2_000);
            let mut all = std::iter::once(agent).chain(below.iter().map(|process| process.id));
            if sample(agent).is_some() {
                sums.extend(sum(&mut all).map(|sum| (Key::Agent(agent), sum)));
            }
        }
        for (tab, ids) in tabs {
            sums.extend(sum(&mut ids.into_iter()).map(|sum| (Key::Tab(tab), sum)));
        }
        // The agents before the tabs, the busiest of each first.
        sums.sort_by(|(one, a), (two, b)| {
            let is_tab = |key: &Key| matches!(key, Key::Tab(_));
            is_tab(one).cmp(&is_tab(two)).then(b.cpu.total_cmp(&a.cpu)).then(one.cmp(two))
        });
        let system = snapshot.meters.as_ref().and_then(|meters| {
            let memory = Some(meters.used() as f64);
            Some((Key::System, Sample { cpu: meters.cpu()? * 100.0, memory, ..Sample::default() }))
        });

        let mut focus: Vec<Id> = snapshot.demand.focus.iter().copied().collect();
        focus.sort_unstable();
        let chosen: HashSet<Key> = focus
            .into_iter()
            .filter(|id| sample(*id).is_some())
            .map(Key::Process)
            .chain(system.map(|(key, _)| key))
            .chain(sums.iter().map(|(key, _)| *key))
            .take(DETAILS)
            .collect();
        self.make_room(&chosen);
        for (id, facts) in &snapshot.facts {
            if let Some(sample) = Sample::of(facts) {
                let key = Key::Process(*id);
                self.record(key, &sample, time, chosen.contains(&key));
            }
        }
        for (key, sample) in sums.into_iter().chain(system) {
            self.record(key, &sample, time, chosen.contains(&key));
        }
        self.forget_ended(time, |id| snapshot.table.get(id).is_some());
        self.keep_under_cap();
    }

    /// Picked at once: one that this reading feeds never pushes out another
    /// that it feeds too.
    fn make_room(&mut self, chosen: &HashSet<Key>) {
        let new = chosen.iter().filter(|key| !self.details.contains_key(key)).count();
        let over = (self.details.len() + new).saturating_sub(DETAILS);
        let mut spare: Vec<(u64, Key)> = self
            .details
            .iter()
            .filter(|(key, _)| !chosen.contains(key) && **key != Key::System)
            .map(|(key, detail)| (detail.fed, *key))
            .collect();
        spare.sort_unstable();
        for (_, key) in spare.into_iter().take(over) {
            self.details.remove(&key);
        }
    }

    fn forget_ended(&mut self, time: u64, is_there: impl Fn(Id) -> bool) {
        let mut gone = Vec::new();
        for (key, strip) in &mut self.strips {
            let since = match key.process() {
                Some(id) if is_there(id) => {
                    strip.ended = None;
                    continue;
                }
                Some(_) => *strip.ended.get_or_insert(time),
                None if *key == Key::System => continue,
                None => strip.newest * CELL,
            };
            if time.saturating_sub(since) >= KEEP_ENDED {
                gone.push(*key);
            }
        }
        for key in gone {
            self.forget(key);
        }
        if self.free.len() > (self.strips.len() / 8).max(16) {
            self.pack();
        }
    }

    /// Ended ones go first, then the quietest, then the details fed longest
    /// ago.
    fn keep_under_cap(&mut self) {
        let cap = self.cap / COPIES;
        if self.bytes() <= cap {
            return;
        }
        let mut order: Vec<(bool, u64, u16, Key)> = Vec::new();
        let mut total = 0;
        for (key, strip) in &self.strips {
            total += PER_STRIP;
            if let Some(detail) = self.details.get(key) {
                total += detail.bytes();
                if *key != Key::System {
                    // After every strip that has none.
                    order.push((true, detail.fed, 0, *key));
                }
                continue;
            }
            let cells = &self.cells[strip.slot * CELLS..][..CELLS];
            let peak = cells.iter().filter(|cell| !cell.is_empty()).map(|cell| cell.high).max();
            order.push(match strip.ended {
                Some(ended) => (false, ended, 0, *key),
                None => (false, u64::MAX, peak.unwrap_or(0), *key),
            });
        }
        order.sort_unstable();
        for (_, _, _, key) in order {
            if total <= cap {
                break;
            }
            total -= PER_STRIP + self.details.get(&key).map_or(0, Detail::bytes);
            self.forget(key);
        }
        self.pack();
    }

    /// The block again with nothing in it but what is used.
    fn pack(&mut self) {
        let mut cells = Vec::with_capacity(self.strips.len() * CELLS);
        for strip in self.strips.values_mut() {
            let slot = cells.len() / CELLS;
            cells.extend_from_slice(&self.cells[strip.slot * CELLS..][..CELLS]);
            strip.slot = slot;
        }
        self.cells = cells;
        self.free = Vec::new();
        self.strips.shrink_to_fit();
    }

    // Reading.

    /// The strip's cells as they are shown at `now`, oldest first, each with
    /// its number.
    fn window(&self, key: Key, now: u64) -> Option<impl Iterator<Item = (u64, Option<Cell>)>> {
        let strip = *self.strips.get(&key)?;
        let current = now / CELL;
        Some((0..CELLS as u64).rev().map(move |back| {
            let number = current.saturating_sub(back);
            let is_kept =
                back <= current && number <= strip.newest && number + CELLS as u64 > strip.newest;
            let cell = self.cells[strip.slot * CELLS + (number % CELLS as u64) as usize];
            (number, Some(cell).filter(|cell| is_kept && !cell.is_empty()))
        }))
    }

    /// The most processor use of each 15 seconds, oldest first, the last the
    /// ones that `now` is in.
    pub fn cpu(&self, key: Key, now: u64) -> Option<Vec<Option<f64>>> {
        Some(self.window(key, now)?.map(|(_, cell)| Some(Cell::cpu(cell?.high))).collect())
    }

    /// The last memory use of each, in bytes.
    pub fn memory(&self, key: Key, now: u64) -> Option<Vec<Option<f64>>> {
        Some(self.window(key, now)?.map(|(_, cell)| cell?.bytes()).collect())
    }

    /// When its history begins, if that is inside the 15 minutes shown.
    pub fn since(&self, key: Key, now: u64) -> Option<u64> {
        let strip = self.strips.get(&key)?;
        (strip.first + CELLS as u64 > now / CELL + 1).then_some(strip.first * CELL)
    }

    /// Since when its processor use has stayed at `least` or above up to now,
    /// with no gap. A level has to last before it means something: whoever
    /// asks says how long.
    pub fn sustained(&self, key: Key, least: f64, now: u64) -> Option<u64> {
        let strip = self.strips.get(&key)?;
        if strip.ended.is_some() || strip.newest + 1 < now / CELL {
            return None;
        }
        let since = self
            .window(key, strip.newest * CELL)?
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .take_while(|(_, cell)| cell.is_some_and(|cell| Cell::cpu(cell.low) >= least))
            .last();
        since.map(|(number, _)| number * CELL)
    }

    /// Its last processor use, measured in its newest cell.
    pub fn last_cpu(&self, key: Key) -> Option<f64> {
        self.strips.get(&key)?.last.map(f64::from)
    }

    /// The last 15 minutes. Of what has no detail yet, a point for each cell.
    pub fn points(&self, key: Key, now: u64) -> Vec<Point> {
        if let Some(detail) = self.details.get(&key) {
            return detail.points.clone();
        }
        let mut points: Vec<Point> = Vec::new();
        let mut before = None;
        for (number, cell) in self.window(key, now).into_iter().flatten() {
            let Some(cell) = cell else { continue };
            let time = number * CELL + CELL / 2;
            if before.is_some_and(|before| number > before + 1) {
                points.push(Point::gap(time - 1));
            }
            before = Some(number);
            let sample =
                Sample { cpu: Cell::cpu(cell.high), memory: cell.bytes(), ..Sample::default() };
            points.push(Point::new(time, &sample));
        }
        points
    }

    /// The minutes of the last hour. Only what has a detail has them.
    pub fn minutes(&self, key: Key) -> &[Minute] {
        self.details.get(&key).map_or(&[], |detail| &detail.minutes)
    }

    /// The least, the mean and the most over the last hour, and how many
    /// minutes of it there are.
    pub fn hour_cpu(&self, key: Key) -> Option<(Range, usize)> {
        let minutes = self.minutes(key);
        let first = minutes.first()?;
        let samples: u32 = minutes.iter().map(|minute| minute.samples).sum();
        let sum: f64 = minutes
            .iter()
            .map(|minute| f64::from(minute.cpu.mean) * f64::from(minute.samples))
            .sum();
        let range = minutes.iter().fold(first.cpu, |range, minute| Range {
            low: range.low.min(minute.cpu.low),
            high: range.high.max(minute.cpu.high),
            mean: (sum / f64::from(samples.max(1))) as f32,
        });
        Some((range, minutes.len()))
    }

    /// Where the memory use of the last hour began and ended, and its most:
    /// whether it grows. In bytes, a minute's mean each.
    pub fn hour_memory(&self, key: Key) -> Option<Trend> {
        let read: Vec<Range> =
            self.minutes(key).iter().filter_map(|minute| minute.memory).collect();
        let [first, .., last] = read.as_slice() else { return None };
        let high = read.iter().fold(0.0, |high: f32, range| high.max(range.high));
        Some(Trend { first: first.mean, last: last.mean, high, minutes: read.len() })
    }

    /// The same as [`hour_cpu`](Self::hour_cpu) over the last 15 minutes,
    /// with the number of samples.
    pub fn span_cpu(&self, key: Key) -> Option<(Range, usize)> {
        let points = &self.details.get(&key)?.points;
        let read = points.iter().filter(|point| !point.is_gap()).map(|point| point.cpu);
        read.fold(None, |found, cpu| match found {
            None => Some((Range::at(cpu), 1)),
            Some((range, samples)) => Some((range.with(cpu, samples as u32), samples + 1)),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Trend {
    pub first: f32,
    pub last: f32,
    pub high: f32,
    pub minutes: usize,
}

impl Detail {
    fn bytes(&self) -> usize {
        size_of::<(Key, Self)>()
            + self.points.capacity() * size_of::<Point>()
            + self.minutes.capacity() * size_of::<Minute>()
    }

    fn record(&mut self, sample: &Sample, time: u64) {
        self.fed = self.fed.max(time);
        if let Some(last) = self.points.last() {
            if time < last.time + SECOND / 2 {
                return;
            }
            if time - last.time > BREAK {
                self.points.push(Point::gap(last.time + 1));
            }
        }
        self.points.push(Point::new(time, sample));
        let oldest = time.saturating_sub(SPAN);
        let mut drop = self.points.partition_point(|point| point.time < oldest);
        drop = drop.max(self.points.len().saturating_sub(POINTS));
        while self.points.get(drop).is_some_and(Point::is_gap) {
            drop += 1;
        }
        self.points.drain(..drop);

        let number = time / MINUTE;
        let (cpu, memory) = (sample.cpu as f32, sample.memory.map(|memory| memory as f32));
        match self.minutes.last_mut().filter(|minute| minute.number == number) {
            Some(minute) => {
                minute.cpu = minute.cpu.with(cpu, minute.samples);
                minute.memory = match (minute.memory, memory) {
                    (Some(range), Some(memory)) => Some(range.with(memory, minute.samples)),
                    (range, memory) => range.or(memory.map(Range::at)),
                };
                minute.samples += 1;
            }
            None => {
                self.minutes.push(Minute {
                    number,
                    samples: 1,
                    cpu: Range::at(cpu),
                    memory: memory.map(Range::at),
                });
                self.minutes.retain(|minute| minute.number + MINUTES > number);
            }
        }
    }
}

/// How long ago something was, in the history.
pub fn ago(now: u64, time: u64) -> Duration {
    Duration::from_nanos(now.saturating_sub(time))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Far from 0, and where a cell begins.
    const BASE: u64 = 1_000 * CELL;
    const KEY: Key = Key::Process(Id { start: 1_000, pid: 4242 });

    fn key(pid: u32) -> Key {
        Key::Process(Id::new(pid, 1))
    }

    fn cpu(cpu: f64) -> Sample {
        Sample { cpu, ..Sample::default() }
    }

    fn with_memory(cpu: f64, memory: f64) -> Sample {
        Sample { cpu, memory: Some(memory), ..Sample::default() }
    }

    #[test]
    fn a_cell_keeps_its_most_and_a_gap_is_no_zero() {
        let mut ring = Ring::default();
        for (seconds, sample) in [
            (0, with_memory(20.0, 1024.0)),
            (2, with_memory(80.0, 2048.0)),
            (4, with_memory(50.0, 3072.0)),
            (30, cpu(10.0)),
        ] {
            ring.record(KEY, &sample, BASE + seconds * SECOND, false);
        }
        let now = BASE + 2 * CELL;
        let strip = ring.cpu(KEY, now).unwrap();
        assert_eq!(strip.len(), CELLS);
        assert_eq!(strip[57..], [Some(80.0), None, Some(10.0)]);
        assert_eq!(strip[0], None);
        assert_eq!(ring.memory(KEY, now).unwrap()[57..], [Some(3072.0), None, None]);
        assert_eq!(ring.last_cpu(KEY), Some(10.0));
        assert_eq!(ring.since(KEY, now), Some(BASE));
        let later = BASE + 70 * CELL;
        assert!(ring.cpu(KEY, later).unwrap().iter().all(Option::is_none));
        assert_eq!(ring.since(KEY, later), None);
        assert_eq!(ring.cpu(key(1), now), None, "no history is no strip of gaps");
    }

    #[test]
    fn a_strip_comes_round_and_keeps_nothing_old() {
        let mut ring = Ring::default();
        for cell in 0..130 {
            ring.record(KEY, &cpu(cell as f64), BASE + cell * CELL, false);
        }
        let now = BASE + 129 * CELL;
        let strip = ring.cpu(KEY, now).unwrap();
        assert_eq!((strip[0], strip[59]), (Some(70.0), Some(129.0)));
        ring.record(KEY, &cpu(999.0), BASE, false);
        assert_eq!(ring.cpu(KEY, now).unwrap(), strip);
    }

    #[test]
    fn a_level_ends_at_a_gap_or_a_low_sample() {
        let mut ring = Ring::default();
        let mut now = BASE;
        for _ in 0..200 {
            ring.record(KEY, &cpu(99.0), now, false);
            now += 2 * SECOND;
        }
        assert_eq!(ring.sustained(KEY, 90.0, now), Some(BASE));
        ring.record(KEY, &cpu(40.0), now, false);
        assert_eq!(ring.sustained(KEY, 90.0, now), None);
        now += CELL;
        ring.record(KEY, &cpu(99.0), now, false);
        assert_eq!(ring.sustained(KEY, 90.0, now), Some(now / CELL * CELL));
        assert_eq!(ring.sustained(KEY, 90.0, now + 3 * CELL), None, "nothing was read since");
    }

    #[test]
    fn a_detail_has_its_samples_its_gaps_and_its_hour() {
        let mut ring = Ring::default();
        let mut time = BASE;
        for sample in 0..30 {
            ring.record(KEY, &with_memory(f64::from(sample), 1_000.0), time, true);
            time += 2 * SECOND;
        }
        // Read twice at once.
        ring.record(KEY, &cpu(500.0), time - 2 * SECOND + 100, true);
        assert_eq!(ring.points(KEY, time).len(), 30);
        assert_eq!(ring.span_cpu(KEY).unwrap(), (Range { low: 0.0, mean: 14.5, high: 29.0 }, 30));
        time += 40 * SECOND;
        ring.record(KEY, &cpu(5.0), time, true);
        let points = ring.points(KEY, time);
        assert_eq!(points.len(), 32);
        assert!(points[30].is_gap() && !points[31].is_gap());
        assert!(points[31].memory.is_nan(), "what wasn't read is no zero");
        let (hour, minutes) = ring.hour_cpu(KEY).unwrap();
        assert_eq!((hour.low, hour.high, minutes), (0.0, 29.0, 2));
        assert_eq!(ring.hour_memory(KEY), None, "one minute shows no trend");
        for _ in 0..500 {
            time += 2 * SECOND;
            ring.record(KEY, &with_memory(1.0, 2_000.0), time, true);
        }
        let kept = ring.points(KEY, time);
        assert!(kept.iter().all(|point| point.time + SPAN >= time) && !kept[0].is_gap());
        assert_eq!(ring.hour_cpu(KEY).unwrap().0.high, 29.0, "the hour has its peak still");
        let trend = ring.hour_memory(KEY).unwrap();
        assert_eq!((trend.first, trend.last), (1_000.0, 2_000.0));
        for _ in 0..3_000 {
            time += 2 * SECOND;
            ring.record(KEY, &cpu(1.0), time, true);
        }
        assert_eq!(ring.minutes(KEY).len(), 60);
        assert!(ring.points(KEY, time).len() <= POINTS);
    }

    #[test]
    fn history_stays_a_while_after_the_end() {
        let (gone, live, tab) = (key(7), key(8), Key::Tab(TabId(1)));
        let mut ring = Ring::default();
        for key in [gone, live, tab] {
            ring.record(key, &cpu(50.0), BASE, key == gone);
        }
        let is_live = |id: Id| id.pid == 8;
        ring.forget_ended(BASE + SECOND, is_live);
        assert!(ring.cpu(gone, BASE).is_some());
        assert_eq!(ring.sustained(gone, 0.0, BASE + SECOND), None);
        ring.forget_ended(BASE + SECOND + KEEP_ENDED, is_live);
        assert!(ring.cpu(gone, BASE).is_none() && !ring.has_detail(gone));
        assert!(ring.cpu(live, BASE).is_some());
        assert!(ring.cpu(tab, BASE).is_none(), "nothing was measured of it for as long");
        ring.record(key(9), &cpu(5.0), BASE + SECOND, false);
        let strip = ring.cpu(key(9), BASE + SECOND).unwrap();
        assert_eq!(strip.into_iter().flatten().collect::<Vec<_>>(), [5.0], "a used place is empty");
    }

    #[test]
    fn the_quietest_go_first_when_it_is_full() {
        let mut ring = Ring::with_cap(60_000);
        for at in 0..30 {
            ring.record(key(1), &cpu(1.0), BASE + at * SECOND, true);
        }
        for pid in 0..500 {
            ring.record(key(1_000 + pid), &cpu(f64::from(pid)), BASE, false);
        }
        assert!(ring.bytes() * COPIES > 60_000);
        ring.keep_under_cap();
        let held = ring.bytes() * COPIES;
        assert!(held <= 60_000 && held > 30_000, "{held}");
        assert!(ring.has_detail(key(1)));
        assert!(ring.cpu(key(1_499), BASE).is_some() && ring.cpu(key(1_000), BASE).is_none());
    }

    #[test]
    fn a_busy_computers_history_fits() {
        let mut ring = Ring::default();
        for at in 0..450 {
            for pid in 0..50 {
                let sample = Sample { energy: Some(1.0), ..with_memory(10.0, 1e8) };
                ring.record(key(pid), &sample, BASE + at * 2 * SECOND, true);
            }
        }
        for pid in 50..1_000 {
            for cell in 0..60 {
                ring.record(key(pid), &cpu(1.0), BASE + cell * CELL, false);
            }
        }
        ring.keep_under_cap();
        assert_eq!(ring.len(), 1_000);
        assert!(ring.bytes() * COPIES <= CAP, "{}", ring.bytes());
    }
}
