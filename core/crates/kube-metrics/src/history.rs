//! The numbers that objects say of themselves, for as long as somebody looks: an autoscaler's
//! replicas, a namespace's pods by phase. In memory only.
//!
//! Such a number holds until it is another, so only the changes are kept, and until when it
//! was seen to hold. Where nobody looked for a while there is a gap.

use std::collections::HashMap;
use std::time::Duration;

use overterm_kube_rows::wire::Now;

use crate::objects::Numbers;
use crate::ring::{MINUTES_SPAN, PodKey, WorkloadKey};

/// Whose numbers they are.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Of {
    /// An autoscaler, by its namespace and name.
    Scaler(PodKey),
    Replicas(WorkloadKey),
    /// What a node's pods ask for, and how many they are.
    Placed(Box<str>),
    /// A namespace's pods by phase.
    Phases(Box<str>),
}

/// How many objects, how many changes of one, and how long after somebody looked.
const OBJECTS: usize = 50;
const CHANGES: usize = 720;
const AFTER: Duration = Duration::from_secs(3_600);

/// All that is kept of one cluster.
#[derive(Debug, Default)]
pub struct History(HashMap<Of, Story>);

#[derive(Debug, Default)]
struct Story {
    /// What the numbers are of. One that isn't said any more keeps its place.
    names: Vec<String>,
    runs: Vec<Run>,
    fed: Duration,
}

/// A stretch in which somebody looked.
#[derive(Debug)]
struct Run {
    /// When the numbers became others, and which they are since; `None` for one that wasn't
    /// said.
    changes: Vec<(i64, Vec<Option<f64>>)>,
    /// When they were last read.
    until: i64,
}

impl History {
    /// Takes what was read at `now`. `apart`: how often it is.
    pub fn take(&mut self, of: &Of, numbers: &Numbers, apart: Duration, now: Now) {
        if numbers.is_empty() {
            return;
        }
        if !self.0.contains_key(of) && self.0.len() >= OBJECTS {
            let oldest = self.0.iter().min_by_key(|(_, story)| story.fed);
            let oldest = oldest.map(|(of, _)| of.clone());
            oldest.map(|of| self.0.remove(&of));
        }
        let story = self.0.entry(of.clone()).or_default();
        story.fed = now.since;
        story.take(numbers, apart, now.clock);
    }

    /// How `name` was from `from` on, in milliseconds since 1970: in runs with a gap between
    /// two, each number with when it began, and the last once more with when it was last seen.
    pub fn line(&self, of: &Of, name: &str, from: i64, now: Now) -> Vec<Vec<(i64, f64)>> {
        let Some(story) = self.0.get(of).filter(|story| story.is_kept(now)) else {
            return Vec::new();
        };
        let Some(at) = story.names.iter().position(|it| it == name) else { return Vec::new() };
        let runs = story.runs.iter().map(|run| run.line(at, from));
        runs.filter(|run| !run.is_empty()).collect()
    }

    /// What there is a line of.
    pub fn names(&self, of: &Of, now: Now) -> &[String] {
        self.0.get(of).filter(|story| story.is_kept(now)).map_or(&[], |story| &story.names)
    }

    /// Forgets what was looked at too long ago.
    pub fn tidy(&mut self, now: Now) {
        self.0.retain(|_, story| story.is_kept(now));
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl Story {
    fn is_kept(&self, now: Now) -> bool {
        now.since.saturating_sub(self.fed) <= AFTER
    }

    fn take(&mut self, numbers: &Numbers, apart: Duration, at: i64) {
        for (name, _) in numbers {
            if !self.names.contains(name) && self.names.len() < 100 {
                self.names.push(name.clone());
            }
        }
        let number = |name| numbers.iter().find(|(of, _)| of == name).map(|(_, number)| *number);
        let values: Vec<Option<f64>> = self.names.iter().map(number).collect();
        let pause = (apart * 5 / 2).as_millis() as i64;
        match self.runs.last_mut().filter(|run| at.saturating_sub(run.until) <= pause) {
            Some(run) if at <= run.until => {}
            Some(run) => {
                run.until = at;
                let is_same = |last: &Vec<Option<f64>>| {
                    let longest = last.len().max(values.len());
                    (0..longest).all(|at| last.get(at).copied().flatten() == values[at])
                };
                if !run.changes.last().is_some_and(|(_, last)| is_same(last)) {
                    run.changes.push((at, values));
                }
            }
            None => self.runs.push(Run { changes: vec![(at, values)], until: at }),
        }
        let oldest = at.saturating_sub(MINUTES_SPAN.as_millis() as i64);
        self.runs.retain(|run| run.until >= oldest);
        let count = self.runs.iter().map(|run| run.changes.len()).sum::<usize>();
        if let Some(first) = self.runs.first_mut() {
            // The one that still holds where the time begins stays.
            let old = first.changes.iter().filter(|(at, _)| *at < oldest).count();
            let old = old.saturating_sub(1).max(count.saturating_sub(CHANGES));
            first.changes.drain(..old.min(first.changes.len() - 1));
        }
        if count > CHANGES && self.runs.len() > 1 && self.runs[0].changes.len() == 1 {
            self.runs.remove(0);
        }
    }
}

impl Run {
    fn line(&self, name: usize, from: i64) -> Vec<(i64, f64)> {
        let mut line: Vec<(i64, f64)> = Vec::new();
        if self.until < from {
            return line;
        }
        for (at, values) in &self.changes {
            let Some(value) = values.get(name).copied().flatten() else { continue };
            // What held before counts from the beginning on.
            let at = (*at).max(from);
            match line.last_mut() {
                Some((_, last)) if *last == value => {}
                Some(last) if last.0 == at => last.1 = value,
                _ => line.push((at, value)),
            }
        }
        if let Some(&(at, value)) = line.last()
            && at < self.until
        {
            line.push((self.until, value));
        }
        line
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: i64 = 1_800_000_000_000;
    const APART: Duration = Duration::from_secs(15);

    fn now(seconds: u64) -> Now {
        Now { since: Duration::from_secs(1_000 + seconds), clock: START + seconds as i64 * 1_000 }
    }

    fn api() -> Of {
        Of::Scaler(PodKey::new("shop", "api"))
    }

    fn take(history: &mut History, seconds: u64, numbers: &[(&str, f64)]) {
        let numbers = numbers.iter().map(|(name, number)| ((*name).to_owned(), *number)).collect();
        history.take(&api(), &numbers, APART, now(seconds));
    }

    fn line(history: &History, name: &str, from: u64, at: u64) -> Vec<Vec<(i64, f64)>> {
        let mut line = history.line(&api(), name, now(from).clock, now(at));
        line.iter_mut().flatten().for_each(|(at, _)| *at = (*at - START) / 1_000);
        line
    }

    #[test]
    fn a_number_holds_until_it_is_another() {
        let mut history = History::default();
        for (at, count) in [(0, 2.0), (15, 2.0), (30, 3.0), (30, 9.0), (45, 3.0)] {
            take(&mut history, at, &[("current", count), ("most", 5.0)]);
        }
        assert_eq!(line(&history, "current", 0, 45), [[(0, 2.0), (30, 3.0), (45, 3.0)]]);
        assert_eq!(line(&history, "most", 0, 45), [[(0, 5.0), (45, 5.0)]]);
        // It held already when the time that is shown begins.
        assert_eq!(line(&history, "current", 20, 45), [[(20, 2.0), (30, 3.0), (45, 3.0)]]);
        // Nobody looked: a gap, and no line through it.
        take(&mut history, 100, &[("current", 3.0)]);
        let runs = line(&history, "current", 0, 100);
        assert_eq!((runs.len(), &runs[1]), (2, &vec![(100, 3.0)]));
        assert_eq!(line(&history, "current", 60, 100), [[(100, 3.0)]]);
        assert_eq!(line(&history, "odd", 0, 100), [[(0, 0.0); 0]; 0]);
    }

    #[test]
    fn what_is_said_only_at_times_has_its_own_line() {
        let mut history = History::default();
        take(&mut history, 0, &[("current", 2.0)]);
        take(&mut history, 15, &[("cpu is", 0.5), ("current", 2.0)]);
        take(&mut history, 30, &[("current", 2.0)]);
        assert_eq!(line(&history, "cpu is", 0, 30), [[(15, 0.5), (30, 0.5)]]);
        assert_eq!(line(&history, "current", 0, 30), [[(0, 2.0), (30, 2.0)]]);
        assert_eq!(history.names(&api(), now(30)), ["current", "cpu is"]);
    }

    #[test]
    fn all_of_it_has_an_end() {
        let mut history = History::default();
        for at in 0..5_000 {
            take(&mut history, at * 15, &[("current", at as f64)]);
        }
        let count = |history: &History| {
            history.0[&api()].runs.iter().map(|run| run.changes.len()).sum::<usize>()
        };
        assert_eq!(count(&history), CHANGES);
        // Six hours, whoever looked at them.
        let end = 4_999 * 15;
        let mut slow = History::default();
        for at in 0..200 {
            take(&mut slow, at * 200, &[("current", at as f64)]);
        }
        assert_eq!(slow.0[&api()].runs.len(), 6 * 3_600 / 200 + 1);
        // One that hardly changes still says what held.
        let mut still = History::default();
        for at in 0..3_000 {
            take(&mut still, at * 15, &[("current", f64::from(u8::from(at > 5)))]);
        }
        assert_eq!(line(&still, "current", 0, 45_000)[0][0].1, 1.0);
        assert_eq!(count(&still), 1);

        for at in 0..=OBJECTS as u64 {
            let of = Of::Phases(at.to_string().into());
            history.take(&of, &vec![("Running".into(), 1.0)], APART, now(end + at));
        }
        assert_eq!(history.0.len(), OBJECTS);
        assert_eq!(history.names(&api(), now(end)), [""; 0], "it was left first");
        assert_eq!(history.names(&Of::Phases("1".into()), now(end + 3_600)), ["Running"]);
        assert_eq!(history.names(&Of::Phases("1".into()), now(end + 3_602)), [""; 0]);
        history.tidy(now(end + 10_000));
        assert!(history.is_empty());
    }
}
