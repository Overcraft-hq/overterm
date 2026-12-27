//! The samples of what was looked at, for as long as they are of use. In memory only.
//!
//! Of each thing there are two tiers:
//!
//! - **samples** as they came, by the cluster's own clock: one that says no newer time than
//!   the last is the same one, however often it is asked for. The last fifteen minutes.
//! - **minutes**: the least, the mean and the most of each, for six hours.
//!
//! What a list shows and what a page shows are kept apart ([`Kept`]), so that a list of
//! five thousand pods never takes the place of the one somebody looks at. A list's rows have
//! only the first tier. What a page showed is kept for an hour after, so who comes back to a
//! pod sees what was seen before, and the time in between as a gap.

use std::collections::HashMap;
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hash};
use std::time::Duration;

use overterm_kube_rows::wire::Now;

use crate::usage::Usage;

/// What a series is of.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    /// All nodes together.
    Cluster,
    Node(Box<str>),
    Pod(PodKey),
    Container(PodKey, Box<str>),
    /// A workload's pods together.
    Workload(WorkloadKey),
    /// Those of them that run one of its templates.
    Revision(WorkloadKey, Box<str>),
    /// A namespace's pods together.
    Namespace(Box<str>),
    /// Those of them that belong to one workload: `Deployment/web`.
    Share {
        namespace: Box<str>,
        owner: Box<str>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PodKey {
    pub namespace: Box<str>,
    pub name: Box<str>,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WorkloadKey {
    pub namespace: Box<str>,
    pub kind: Box<str>,
    pub name: Box<str>,
}

impl PodKey {
    pub fn new(namespace: &str, name: &str) -> Self {
        Self { namespace: namespace.into(), name: name.into() }
    }
}

impl WorkloadKey {
    pub fn new(namespace: &str, kind: &str, name: &str) -> Self {
        Self { namespace: namespace.into(), kind: kind.into(), name: name.into() }
    }
}

impl Key {
    /// What its names take beside itself.
    fn size(&self) -> usize {
        match self {
            Self::Cluster => 0,
            Self::Node(name) | Self::Namespace(name) => name.len(),
            Self::Pod(pod) => pod.namespace.len() + pod.name.len(),
            Self::Container(pod, name) => pod.namespace.len() + pod.name.len() + name.len(),
            Self::Workload(of) => of.namespace.len() + of.kind.len() + of.name.len(),
            Self::Revision(of, hash) => {
                of.namespace.len() + of.kind.len() + of.name.len() + hash.len()
            }
            Self::Share { namespace, owner } => namespace.len() + owner.len(),
        }
    }
}

/// For whom something is kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kept {
    /// A list's row.
    List,
    /// A page of its own.
    Page,
}

/// Something at a time, in milliseconds since 1970.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub at: i64,
    pub usage: Usage,
}

/// What was used over a minute.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Minute {
    /// Its beginning.
    pub at: i64,
    pub least: Usage,
    pub mean: Usage,
    pub most: Usage,
    pub samples: u16,
}

/// How far back the samples go, and how many there are at most.
pub const SPAN: Duration = Duration::from_secs(15 * 60);
const SAMPLES: usize = 60;
/// Of a list's row there is room for a line of ten minutes. A node's has a strip of all
/// fifteen, and there are few of them.
const ROW: usize = 40;
/// How far back the minutes go.
pub const MINUTES_SPAN: Duration = Duration::from_secs(6 * 3_600);
const MINUTES: usize = 360;
/// How many things there are of which a page was open, and for how long after.
const PAGES: usize = 200;
const AFTER: Duration = Duration::from_secs(3_600);
/// The most that all of it takes.
const MOST: usize = 6 << 20;
/// A longer pause between two samples than so many of the usual ones is a gap.
const GAP: f64 = 2.5;

/// One sample. Seconds, and numbers of half the length: five thousand pods have forty each.
#[derive(Clone, Copy, Debug)]
struct Sample {
    at: u32,
    cpu: f32,
    memory: f32,
    /// Nothing was seen between the one before and this.
    is_after_a_gap: bool,
}

#[derive(Clone, Copy, Debug)]
struct Folded {
    at: u32,
    samples: u16,
    least: [f32; 2],
    mean: [f32; 2],
    most: [f32; 2],
}

#[derive(Clone, Debug)]
struct Series {
    samples: Vec<Sample>,
    minutes: Vec<Folded>,
    /// The time of the newest sample.
    last: Option<u32>,
    /// When it was last asked for.
    fed: Duration,
    /// Of several things together: which of them, and how old each one's sample was.
    members: u64,
}

/// Everything that is kept of one cluster.
#[derive(Debug, Default)]
pub struct Ring {
    lists: HashMap<Key, Series>,
    pages: HashMap<Key, Series>,
    hasher: RandomState,
}

impl Ring {
    /// Takes a sample of `key` from `at`. `apart`: how far apart they come. Whether it was
    /// new.
    pub fn take(&mut self, key: &Key, kept: Kept, point: Point, apart: Duration, now: Now) -> bool {
        self.series(key, kept, now).take(point, apart, kept, most_samples(key, kept))
    }

    /// Takes the sum of several things that were sampled at once, each of its own time.
    ///
    /// It is the sum of what was sampled, so one that is missing in it isn't guessed.
    pub fn take_sum<'a>(
        &mut self,
        key: &Key,
        kept: Kept,
        members: impl IntoIterator<Item = (&'a str, Point)>,
        apart: Duration,
        now: Now,
    ) -> bool {
        let (mut sum, mut newest, mut seen) = (Usage::default(), None, 0_u64);
        for (name, point) in members {
            sum += point.usage;
            newest = newest.max(Some(point.at));
            // In any order: a cluster lists them in another each time.
            seen = seen.wrapping_add(self.hasher.hash_one((name, seconds(point.at))));
        }
        let Some(newest) = newest else { return false };
        let most = most_samples(key, kept);
        let series = self.series(key, kept, now);
        if std::mem::replace(&mut series.members, seen) == seen && series.last.is_some() {
            return false;
        }
        // One that joined with an older sample makes it another sum all the same.
        let after = series.last.map_or(0, |last| i64::from(last) + 1);
        let at = newest.max(after.saturating_mul(1_000));
        series.take(Point { at, usage: sum }, apart, kept, most)
    }

    fn series(&mut self, key: &Key, kept: Kept, now: Now) -> &mut Series {
        let all = match kept {
            Kept::List => &mut self.lists,
            Kept::Page => &mut self.pages,
        };
        if !all.contains_key(key) {
            if kept == Kept::Page && all.len() >= PAGES {
                forget_oldest(all);
            }
            all.insert(key.clone(), Series::new());
        }
        let series = all.get_mut(key).expect("it was put there");
        series.fed = now.since;
        series
    }

    /// Forgets what was looked at too long ago, and what there is no room for: first the rows
    /// with the shortest story, then the pages that were left first.
    pub fn tidy(&mut self, now: Now) {
        self.pages.retain(|_, series| is_kept(series, now));
        // Of what is in no list any more there would be nothing to draw.
        self.lists.retain(|_, series| now.since.saturating_sub(series.fed) <= SPAN);
        let mut size = self.size();
        if size > MOST {
            let order = |(key, series): (&Key, &Series)| {
                (*key == Key::Cluster, series.samples.len(), key.clone())
            };
            let mut rows: Vec<_> = self.lists.iter().map(order).collect();
            rows.sort_unstable_by_key(|(is_cluster, samples, _)| (*is_cluster, *samples));
            for (.., key) in rows {
                if size <= MOST {
                    break;
                }
                size -= self.lists.remove(&key).map_or(0, |series| size_of_one(&key, &series));
            }
            while size > MOST
                && let Some((key, series)) = forget_oldest(&mut self.pages)
            {
                size -= size_of_one(&key, &series);
            }
        }
        for all in [&mut self.lists, &mut self.pages] {
            if all.capacity() > 4 * all.len() {
                all.shrink_to_fit();
            }
        }
    }

    /// Everything goes: another cluster, or somebody else who signs in.
    pub fn clear(&mut self) {
        (self.lists, self.pages) = (HashMap::new(), HashMap::new());
    }

    pub fn is_empty(&self) -> bool {
        self.lists.is_empty() && self.pages.is_empty()
    }

    /// How many bytes it takes, or somewhat less.
    pub fn size(&self) -> usize {
        self.lists.iter().chain(&self.pages).map(|(key, series)| size_of_one(key, series)).sum()
    }

    /// The samples of `key`, the oldest first, in runs with a gap between two of them. Where
    /// both a list and a page have some, the page's: they go back further.
    pub fn runs(&self, key: &Key, now: Now) -> Vec<Vec<Point>> {
        let page = self.pages.get(key).filter(|series| is_kept(series, now));
        page.or_else(|| self.lists.get(key)).map(Series::runs).unwrap_or_default()
    }

    /// Those of the list's row alone: what a page that was left has is older.
    pub fn row(&self, key: &Key) -> Vec<Vec<Point>> {
        self.lists.get(key).map(Series::runs).unwrap_or_default()
    }

    /// What a page has of `key` by the minute, the oldest first.
    pub fn minutes(&self, key: &Key, now: Now) -> Vec<Minute> {
        let page = self.pages.get(key).filter(|series| is_kept(series, now));
        page.map(|series| series.minutes.iter().map(Folded::minute).collect()).unwrap_or_default()
    }

    /// The keys of what pages have.
    pub fn pages(&self, now: Now) -> impl Iterator<Item = &Key> {
        self.pages.iter().filter(move |(_, series)| is_kept(series, now)).map(|(key, _)| key)
    }

    pub(crate) fn forget_page(&mut self, key: &Key) {
        self.pages.remove(key);
    }
}

fn size_of_one(key: &Key, series: &Series) -> usize {
    // A table is half empty at the worst.
    2 * size_of::<(Key, Series)>() + key.size() + series.size()
}

fn most_samples(key: &Key, kept: Kept) -> usize {
    match (kept, key) {
        (Kept::Page, _) | (_, Key::Node(_)) => SAMPLES,
        _ => ROW,
    }
}

fn is_kept(series: &Series, now: Now) -> bool {
    now.since.saturating_sub(series.fed) <= AFTER
}

fn forget_oldest(all: &mut HashMap<Key, Series>) -> Option<(Key, Series)> {
    let oldest = all.iter().min_by_key(|(_, series)| series.fed)?.0.clone();
    all.remove_entry(&oldest)
}

fn seconds(at: i64) -> u32 {
    (at / 1_000).clamp(0, u32::MAX.into()) as u32
}

impl Series {
    fn new() -> Self {
        Self {
            samples: Vec::new(),
            minutes: Vec::new(),
            last: None,
            fed: Duration::ZERO,
            members: 0,
        }
    }

    fn size(&self) -> usize {
        self.samples.capacity() * size_of::<Sample>()
            + self.minutes.capacity() * size_of::<Folded>()
    }

    fn take(&mut self, point: Point, apart: Duration, kept: Kept, most: usize) -> bool {
        let at = seconds(point.at);
        if self.last.is_some_and(|last| at <= last) {
            return false;
        }
        let pause = self.last.map(|last| at - last);
        let is_after_a_gap =
            pause.is_some_and(|pause| f64::from(pause) > apart.as_secs_f64() * GAP);
        self.last = Some(at);
        let usage = [point.usage.cpu as f32, point.usage.memory as f32];

        let oldest = at.saturating_sub(SPAN.as_secs() as u32);
        push(
            &mut self.samples,
            Sample { at, cpu: usage[0], memory: usage[1], is_after_a_gap },
            most,
            |sample| sample.at < oldest,
        );
        if kept == Kept::Page {
            let start = at - at % 60;
            match self.minutes.last_mut().filter(|minute| minute.at == start) {
                Some(minute) => minute.add(usage),
                None => {
                    let oldest = at.saturating_sub(MINUTES_SPAN.as_secs() as u32);
                    let minute =
                        Folded { at: start, samples: 1, least: usage, mean: usage, most: usage };
                    push(&mut self.minutes, minute, MINUTES, |minute| minute.at < oldest);
                }
            }
        }
        true
    }

    fn runs(&self) -> Vec<Vec<Point>> {
        let runs = self.samples.chunk_by(|_, sample| !sample.is_after_a_gap);
        let point = |sample: &Sample| Point {
            at: i64::from(sample.at) * 1_000,
            usage: Usage { cpu: sample.cpu.into(), memory: sample.memory.into() },
        };
        runs.map(|run| run.iter().map(point).collect()).collect()
    }
}

/// Puts `new` at the end, for which the old and the first go. It grows to `most` and never
/// past it: there are thousands of these.
fn push<T>(all: &mut Vec<T>, new: T, most: usize, is_old: impl Fn(&T) -> bool) {
    let old = all.iter().take_while(|one| is_old(one)).count();
    all.drain(..old.max((all.len() + 1).saturating_sub(most)));
    if all.len() == all.capacity() {
        all.reserve_exact((all.len().max(2)).min(most - all.len()));
    }
    all.push(new);
}

impl Folded {
    fn add(&mut self, usage: [f32; 2]) {
        self.samples = self.samples.saturating_add(1);
        for (at, used) in usage.into_iter().enumerate() {
            self.least[at] = self.least[at].min(used);
            self.most[at] = self.most[at].max(used);
            self.mean[at] += (used - self.mean[at]) / f32::from(self.samples);
        }
    }

    fn minute(&self) -> Minute {
        let usage = |[cpu, memory]: [f32; 2]| Usage { cpu: cpu.into(), memory: memory.into() };
        Minute {
            at: i64::from(self.at) * 1_000,
            least: usage(self.least),
            mean: usage(self.mean),
            most: usage(self.most),
            samples: self.samples,
        }
    }
}

#[cfg(test)]
mod tests;
