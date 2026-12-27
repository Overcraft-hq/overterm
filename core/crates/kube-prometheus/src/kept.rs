//! The answers that were read, so that only their newest points are asked for again.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use crate::answer::Series;
use crate::span::Span;

/// How many answers are kept, and how many bytes of them.
const ANSWERS: usize = 96;
const BYTES: usize = 12 << 20;

/// What is kept of one server.
#[derive(Debug, Default)]
pub struct Kept {
    /// By the stretch and the query: two windows may show the same of an hour and of a day.
    answers: HashMap<Of, HashMap<String, Entry>>,
    uses: u64,
}

#[derive(Debug)]
struct Entry {
    series: Arc<Vec<Series>>,
    /// Up to when, in seconds since 1970.
    end: i64,
    bytes: usize,
    used: u64,
}

/// A stretch that goes on with the time, or one that was picked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Of {
    /// So long and with such steps, until now.
    Now {
        length: i64,
        step: i64,
    },
    Then(Span),
}

impl Of {
    fn new(span: Span, goes_on: bool) -> Self {
        match goes_on {
            true => Self::Now { length: span.length(), step: span.step },
            false => Self::Then(span),
        }
    }
}

impl Kept {
    /// What to ask `query` for so that all of `span` is there: all of it, its newest points, or
    /// nothing. `goes_on`: whether it ends now, and so will be another one soon.
    pub fn ask(&self, query: &str, span: Span, goes_on: bool, scrape: i64) -> Option<Span> {
        let entry = self.answers.get(&Of::new(span, goes_on)).and_then(|all| all.get(query));
        match entry {
            Some(entry) => span.newest(entry.end, scrape),
            None => Some(span),
        }
    }

    /// Takes the answer to `asked`, which was asked for `span`. From where it begins on it
    /// stands in place of what was there; a series that isn't in it keeps what it had before.
    /// All that there is now; `None` where the rest of it is gone since it was asked for.
    pub fn take(
        &mut self,
        query: &str,
        span: Span,
        goes_on: bool,
        asked: Span,
        answer: Vec<Series>,
    ) -> Option<Arc<Vec<Series>>> {
        let answers = self.answers.entry(Of::new(span, goes_on)).or_default();
        let before = answers.remove(query);
        // Who asked for the newest of something that is gone since has only that.
        if before.is_none() && asked.start > span.start {
            return None;
        }
        let mut series: BTreeMap<BTreeMap<String, String>, Vec<(i64, f64)>> = BTreeMap::new();
        let (first, from) = (span.start * 1_000, asked.start * 1_000);
        let before = before.map(|entry| Arc::unwrap_or_clone(entry.series)).unwrap_or_default();
        for Series { labels, mut points } in before {
            points.retain(|(at, _)| (first..from).contains(at));
            series.insert(labels, points);
        }
        for Series { labels, points } in answer {
            let new = points.into_iter().filter(|(at, _)| *at >= from);
            series.entry(labels).or_default().extend(new);
        }
        let series: Vec<_> = series
            .into_iter()
            .filter(|(_, points)| !points.is_empty())
            .map(|(labels, points)| Series { labels, points })
            .collect();
        self.uses += 1;
        let bytes = series.iter().map(size).sum();
        let series = Arc::new(series);
        let entry = Entry { series: series.clone(), end: asked.end, bytes, used: self.uses };
        answers.insert(query.into(), entry);
        self.make_room();
        Some(series)
    }

    /// What there is of `query` over `span`, if anything.
    pub fn series(&mut self, query: &str, span: Span, goes_on: bool) -> Option<Arc<Vec<Series>>> {
        self.uses += 1;
        let entry = self.answers.get_mut(&Of::new(span, goes_on))?.get_mut(query)?;
        entry.used = self.uses;
        Some(entry.series.clone())
    }

    pub fn clear(&mut self) {
        self.answers.clear();
    }

    /// The ones that were looked at longest ago go.
    fn make_room(&mut self) {
        let mut entries: Vec<_> = self.answers.values().flat_map(HashMap::values).collect();
        entries.sort_unstable_by_key(|entry| std::cmp::Reverse(entry.used));
        let mut bytes = 0;
        let stays = entries.iter().take(ANSWERS).take_while(|entry| {
            bytes += entry.bytes;
            bytes <= BYTES
        });
        let oldest = stays.last().map(|entry| entry.used);
        self.answers.retain(|_, answers| {
            answers.retain(|_, entry| oldest.is_some_and(|oldest| entry.used >= oldest));
            !answers.is_empty()
        });
    }
}

fn size(series: &Series) -> usize {
    let labels = series.labels.iter().map(|(name, value)| name.len() + value.len() + 48);
    series.points.len() * size_of::<(i64, f64)>() + labels.sum::<usize>() + size_of::<Series>()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPAN: Span = Span { start: 0, end: 300, step: 30 };

    fn series(name: &str, points: impl IntoIterator<Item = (i64, f64)>) -> Series {
        let points = points.into_iter().map(|(at, value)| (at * 1_000, value)).collect();
        Series { labels: [("pod".into(), name.into())].into(), points }
    }

    fn line(span: Span, value: f64) -> Vec<(i64, f64)> {
        (0..span.points()).map(|at| (span.start + at * span.step, value)).collect()
    }

    fn later(by: i64) -> Span {
        Span { start: SPAN.start + by, end: SPAN.end + by, ..SPAN }
    }

    #[test]
    fn what_is_new_takes_the_place_of_what_was_there() {
        let mut kept = Kept::default();
        assert_eq!(kept.ask("up", SPAN, true, 30), Some(SPAN));
        let old = [("a", 1.0), ("gone", 1.0)].map(|(name, value)| series(name, line(SPAN, value)));
        kept.take("up", SPAN, true, SPAN, old.into());
        assert_eq!(kept.ask("up", SPAN, true, 30), None, "it is all there");
        let span = later(60);
        let asked = kept.ask("up", span, true, 30).unwrap();
        assert_eq!(asked, Span { start: 240, end: 360, step: 30 });
        let new = [("a", 2.0), ("new", 3.0)].map(|(name, value)| series(name, line(asked, value)));
        kept.take("up", span, true, asked, new.into());
        let of = |series: &Series| {
            let points: Vec<_> = series.points.iter().map(|(at, it)| (at / 1_000, *it)).collect();
            (series.label("pod").to_owned(), points)
        };
        let read: Vec<_> = kept.series("up", span, true).unwrap().iter().map(of).collect();
        let [a, gone, new] = &read[..] else { panic!("{read:?}") };
        assert_eq!(a.1.len(), 11);
        assert_eq!((a.1[0], a.1[5], a.1[6]), ((60, 1.0), (210, 1.0), (240, 2.0)));
        assert_eq!((gone.1.last(), new.1[0]), (Some(&(210, 1.0)), (240, 3.0)));
        // Long after, nothing of it is left.
        let late = later(9_000);
        assert_eq!(kept.ask("up", late, true, 30), Some(late));
        kept.take("up", late, true, late, vec![series("b", line(late, 1.0))]);
        assert_eq!(kept.series("up", late, true).unwrap().len(), 1);
    }

    #[test]
    fn another_stretch_is_another_answer() {
        let mut kept = Kept::default();
        kept.take("up", SPAN, true, SPAN, vec![series("a", line(SPAN, 1.0))]);
        let longer = Span { end: 600, ..SPAN };
        assert_eq!(kept.ask("up", longer, true, 30), Some(longer));
        assert_eq!(kept.ask("up", SPAN, false, 30), Some(SPAN));
        assert_eq!(kept.series("up", SPAN, false), None);
        kept.take("up", longer, true, longer, vec![series("b", line(longer, 1.0))]);
        assert!(kept.series("up", SPAN, true).unwrap()[0].label("pod") == "a");
        assert!(kept.series("up", longer, true).unwrap()[0].label("pod") == "b");
        // The newest of one comes when nobody has the rest any more.
        kept.clear();
        let asked = Span { start: 240, end: 360, step: 30 };
        kept.take("up", later(60), true, asked, vec![series("a", line(asked, 1.0))]);
        assert_eq!(kept.series("up", later(60), true), None);
        assert_eq!(kept.ask("up", later(60), true, 30), Some(later(60)));
    }

    #[test]
    fn what_was_looked_at_longest_ago_makes_room() {
        let mut kept = Kept::default();
        for at in 0..ANSWERS {
            kept.take(&at.to_string(), SPAN, true, SPAN, vec![series("a", line(SPAN, 1.0))]);
        }
        assert!(kept.series("0", SPAN, true).is_some());
        kept.take("new", SPAN, true, SPAN, vec![]);
        assert!(kept.series("0", SPAN, true).is_some() && kept.series("1", SPAN, true).is_none());
        // One that is too large on its own isn't kept at all.
        let long = Span { start: 0, end: 30 * 1_000_000, step: 30 };
        kept.take("long", long, true, long, vec![series("a", line(long, 1.0))]);
        assert!(kept.series("long", long, true).is_none());
        kept.clear();
        assert_eq!(kept.ask("new", SPAN, true, 30), Some(SPAN));
    }
}
