//! How many objects a cluster is asked for one by one: sixty in any minute, and
//! the same one once in fifteen seconds.
//!
//! The minute is the cluster's, whoever asks: every window that shows it shares
//! one, and one that is closed and opened again has the same. A place in it is
//! held from when a request goes out until a minute after its answer. So a
//! server that takes its time is asked for less: places that came free by the
//! clock alone would send it the next sixty while it is still at the last.

use std::collections::HashMap;
use std::hash::Hash;
use std::time::Duration;

use crate::app::MemberKey;

pub const PER_MINUTE: usize = 60;
const MINUTE: Duration = Duration::from_secs(60);
/// The same object, however often it changes.
const APART: Duration = Duration::from_secs(15);

/// What one cluster was asked for lately.
#[derive(Debug, Default)]
pub struct Minute {
    places: Vec<Held>,
    asked: HashMap<MemberKey, Duration>,
    last: u64,
}

#[derive(Debug)]
struct Held {
    number: u64,
    /// `None` until its answer came.
    until: Option<Duration>,
}

/// A place in the minute. It is held until [`Minute::answered`], however long.
#[derive(Debug, PartialEq, Eq)]
#[must_use = "a place that nobody gives back is never free again"]
pub struct Place(u64);

impl Minute {
    /// When there is room: `now`, or later.
    pub fn free(&self, now: Duration) -> Duration {
        let held = || self.places.iter().filter(|place| place.is_held(now));
        if held().count() < PER_MINUTE {
            return now;
        }
        // One without an answer isn't free sooner than a minute from now.
        held().map(|place| place.until.unwrap_or(now + MINUTE)).min().unwrap_or(now)
    }

    /// When `object` may be asked for again; long ago for one that wasn't.
    pub fn again(&self, object: &MemberKey) -> Duration {
        self.asked.get(object).map_or(Duration::ZERO, |asked| *asked + APART)
    }

    /// A place for a request for `object`, which goes out now; `None` where there
    /// is no room, or it was asked for a moment ago.
    pub fn take(&mut self, object: &MemberKey, now: Duration) -> Option<Place> {
        self.tidy(now);
        if self.places.len() >= PER_MINUTE || self.again(object) > now {
            return None;
        }
        self.last += 1;
        self.places.push(Held { number: self.last, until: None });
        self.asked.insert(object.clone(), now);
        Some(Place(self.last))
    }

    /// Its answer came, or nobody waits for one any more: the server may have
    /// seen it all the same.
    pub fn answered(&mut self, place: Place, now: Duration) {
        if let Some(held) = self.places.iter_mut().find(|held| held.number == place.0) {
            held.until = Some(now + MINUTE);
        }
    }

    fn tidy(&mut self, now: Duration) {
        self.places.retain(|place| place.is_held(now));
        self.asked.retain(|_, asked| *asked + APART > now);
    }
}

impl Held {
    fn is_held(&self, now: Duration) -> bool {
        self.until.is_none_or(|until| until > now)
    }
}

/// Every cluster's minute, each by what it is known by. It outlives the pages.
#[derive(Debug)]
pub struct Minutes<K>(HashMap<K, Minute>);

impl<K> Default for Minutes<K> {
    fn default() -> Self {
        Self(HashMap::new())
    }
}

impl<K: Eq + Hash> Minutes<K> {
    /// The minute of `cluster`. Those that are over are let go of.
    pub fn of(&mut self, cluster: K, now: Duration) -> &mut Minute {
        self.0.retain(|other, minute| {
            minute.tidy(now);
            *other == cluster || !minute.places.is_empty() || !minute.asked.is_empty()
        });
        self.0.entry(cluster).or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::health::Kind;

    const fn at(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    fn object(number: usize) -> MemberKey {
        let name = format!("acme-svc-{number}");
        MemberKey { kind: Kind::Deployment, namespace: Some("shop".into()), name }
    }

    fn take(minute: &mut Minute, numbers: std::ops::Range<usize>, now: Duration) -> Vec<Place> {
        numbers.filter_map(|number| minute.take(&object(number), now)).collect()
    }

    #[test]
    fn a_place_is_free_a_minute_after_its_answer() {
        let mut minute = Minute::default();
        let mut places = take(&mut minute, 0..100, at(0));
        assert_eq!(places.len(), PER_MINUTE);
        // However long that takes.
        assert_eq!(minute.free(at(3_600)), at(3_660));
        assert_eq!(minute.take(&object(200), at(3_600)), None);
        minute.answered(places.remove(0), at(3_600));
        minute.answered(places.remove(0), at(3_603));
        assert_eq!(minute.free(at(3_610)), at(3_660));
        assert_eq!(minute.take(&object(200), at(3_659)), None);
        assert_eq!(minute.free(at(3_660)), at(3_660));
        assert_eq!(take(&mut minute, 200..210, at(3_660)).len(), 1);
        assert_eq!(minute.free(at(3_661)), at(3_663));
        assert_eq!(take(&mut minute, 210..220, at(3_663)).len(), 1);
    }

    #[test]
    fn the_same_object_is_asked_for_once_in_fifteen_seconds() {
        let mut minute = Minute::default();
        assert_eq!(minute.again(&object(1)), at(0));
        let place = minute.take(&object(1), at(100)).unwrap();
        minute.answered(place, at(100));
        assert_eq!(minute.again(&object(1)), at(115));
        assert_eq!(minute.take(&object(1), at(114)), None);
        assert!(minute.take(&object(2), at(114)).is_some(), "another one may");
        assert!(minute.take(&object(1), at(115)).is_some());
    }

    #[test]
    fn a_minute_is_its_clusters_and_is_let_go_of_when_it_is_over() {
        let mut minutes = Minutes::default();
        let places = take(minutes.of("fake-prod", at(0)), 0..60, at(0));
        // Another cluster's is its own, and going there and back gives none again.
        assert_eq!(take(minutes.of("fake-dev", at(1)), 0..60, at(1)).len(), 60);
        assert_eq!(take(minutes.of("fake-prod", at(2)), 60..61, at(2)), []);
        for place in places {
            minutes.of("fake-prod", at(3)).answered(place, at(3));
        }
        assert_eq!(minutes.of("fake-dev", at(62)).free(at(62)), at(122));
        assert_eq!(minutes.0.len(), 2);
        assert_eq!(minutes.of("fake-dev", at(63)).places.len(), 60, "none of these has an answer");
        assert_eq!(minutes.0.len(), 1);
    }
}
