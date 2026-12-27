//! The time that is asked for, and how far apart its points are.

/// A stretch of time, in seconds since 1970, and the seconds between two points.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Span {
    pub start: i64,
    pub end: i64,
    pub step: i64,
}

/// How far back a page looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Range {
    /// The last quarter of an hour.
    Live,
    Hour,
    SixHours,
    Day,
    Week,
}

const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

impl Range {
    pub const ALL: [Self; 5] = [Self::Live, Self::Hour, Self::SixHours, Self::Day, Self::Week];

    /// In seconds.
    pub fn length(self) -> i64 {
        match self {
            Self::Live => 15 * MINUTE,
            Self::Hour => HOUR,
            Self::SixHours => 6 * HOUR,
            Self::Day => DAY,
            Self::Week => 7 * DAY,
        }
    }

    /// Between two points, no more than 336 of them. `scrape`: how often there is a new
    /// sample.
    pub fn step(self, scrape: i64) -> i64 {
        match self {
            Self::Live | Self::Hour if scrape >= MINUTE => MINUTE,
            Self::Live | Self::Hour => 30,
            Self::SixHours => 2 * MINUTE,
            Self::Day => 5 * MINUTE,
            Self::Week => 30 * MINUTE,
        }
    }

    /// How often the newest of it is asked for again while somebody looks.
    pub fn again(self, scrape: i64) -> i64 {
        match self {
            Self::Live => self.step(scrape),
            Self::Hour => MINUTE,
            Self::SixHours => 2 * MINUTE,
            Self::Day => 5 * MINUTE,
            Self::Week => 15 * MINUTE,
        }
    }

    /// Between two points of what a cluster shows as a whole. Each adds up all there is, so
    /// they are fewer than a page's.
    pub fn step_of_cluster(self) -> i64 {
        match self {
            Self::Live | Self::Hour => 30,
            Self::SixHours => 3 * MINUTE,
            Self::Day => 12 * MINUTE,
            Self::Week => HOUR,
        }
    }

    /// How often the newest of that is asked for again.
    pub fn again_of_cluster(self) -> i64 {
        self.step_of_cluster().max(MINUTE)
    }

    /// The span until `now` for what a cluster shows as a whole.
    pub fn span_of_cluster(self, now: i64) -> Span {
        self.until(now, self.step_of_cluster())
    }

    /// The span until `now`, in seconds since 1970. It ends on a step, so that asked for
    /// again within one it is the same.
    pub fn span(self, scrape: i64, now: i64) -> Span {
        self.until(now, self.step(scrape))
    }

    fn until(self, now: i64, step: i64) -> Span {
        let end = now - now.rem_euclid(step);
        Span { start: end - self.length(), end, step }
    }
}

/// `15 min`, `6h`.
impl std::fmt::Display for Range {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(match self {
            Self::Live => "Live",
            Self::Hour => "1h",
            Self::SixHours => "6h",
            Self::Day => "24h",
            Self::Week => "7d",
        })
    }
}

/// Steps that a person can count in.
const STEPS: [i64; 10] = [15, 30, MINUTE, 2 * MINUTE, 300, 600, 900, 1_800, HOUR, 3 * HOUR];
/// About how many points a picked stretch has, and how many a server gives at most.
const POINTS: i64 = 250;
const MOST_POINTS: i64 = 11_000;
/// Nothing shorter is worth a picture.
const SHORTEST: i64 = MINUTE;
/// How far back one may go where nobody knows how much is kept.
const FARTHEST: i64 = 30 * DAY;

impl Span {
    /// One that a person picked, or drew over a chart. `None` for one that is too short.
    pub fn picked(start: i64, end: i64, scrape: i64) -> Option<Self> {
        let length = end.checked_sub(start).filter(|length| *length >= SHORTEST)?;
        let nice = STEPS.into_iter().find(|step| step * POINTS >= length);
        let mut step = nice.unwrap_or(3 * HOUR).max(scrape);
        while length / step > MOST_POINTS {
            step *= 2;
        }
        Some(Self { start, end, step })
    }

    /// The same in sixty steps, for a row of cells.
    pub fn in_cells(self) -> Self {
        Self { step: (self.length() / 60).max(1), ..self }
    }

    pub fn length(&self) -> i64 {
        self.end - self.start
    }

    /// How many points a line of it has.
    pub fn points(&self) -> i64 {
        self.length() / self.step.max(1) + 1
    }

    /// What to ask for again where what was read ends at `end`: from a few steps before it.
    /// The last point was made before its last sample came, so it may be another now. `None`
    /// where nothing is new.
    pub fn newest(&self, end: i64, scrape: i64) -> Option<Self> {
        if end >= self.end {
            return None;
        }
        let steps = ((scrape + 30 + self.step - 1) / self.step).max(2);
        let start = (end - steps * self.step).max(self.start);
        // On the same points as before.
        let start = start - (start - self.start).rem_euclid(self.step);
        Some(Self { start, ..*self })
    }
}

/// Why a stretch that a person wrote down can't be shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotOne {
    /// It ends before it begins.
    Order,
    Future,
    TooShort,
    /// There is nothing from before this, in seconds since 1970. `is_known`: the server said
    /// so.
    TooOld {
        from: i64,
        is_known: bool,
    },
}

/// Checks a stretch that a person wrote down. `kept`: from when on the server has something,
/// if it says so.
pub fn check(start: i64, end: i64, now: i64, kept: Option<i64>) -> Result<(), NotOne> {
    let from = kept.unwrap_or(now - FARTHEST);
    if start >= end {
        Err(NotOne::Order)
    } else if end > now + MINUTE {
        Err(NotOne::Future)
    } else if end - start < SHORTEST {
        Err(NotOne::TooShort)
    } else if start < from {
        Err(NotOne::TooOld { from, is_known: kept.is_some() })
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_800_000_007;

    #[test]
    fn a_range_ends_on_a_step_and_has_not_too_many_points() {
        let hour = Range::Hour.span(30, NOW);
        let end = 1_800_000_000;
        assert_eq!(hour, Span { start: end - 3_600, end, step: 30 });
        assert_eq!(Range::Hour.span(30, NOW + 20), hour);
        assert_eq!(Range::Hour.span(60, NOW).step, 60);
        for range in Range::ALL {
            let span = range.span(30, NOW);
            assert!(span.points() <= 337 && span.points() >= 30, "{range}: {}", span.points());
            assert!(range.again(30) >= 30);
        }
    }

    #[test]
    fn a_picked_stretch_has_steps_a_person_can_count_in() {
        let step = |length: i64, scrape| Span::picked(NOW, NOW + length, scrape).map(|it| it.step);
        for (length, scrape, expected) in [
            (59, 15, None),
            (60, 15, Some(15)),
            (3_600, 15, Some(15)),
            (3_600, 60, Some(60)),
            (4 * 3_600, 15, Some(60)),
            (DAY, 15, Some(600)),
            (30 * DAY, 15, Some(10_800)),
            (4_000 * DAY, 15, Some(43_200)),
        ] {
            assert_eq!(step(length, scrape), expected, "{length}");
        }
        assert_eq!(Span::picked(i64::MIN, i64::MAX, 15), None);
        assert_eq!(Span::picked(NOW, NOW - 100, 15), None);
    }

    #[test]
    fn only_the_newest_is_asked_for_again() {
        let span = |now| Range::Hour.span(30, now);
        let read = span(NOW);
        assert_eq!(span(NOW + 10).newest(read.end, 30), None);
        let next = span(NOW + 60).newest(read.end, 30).unwrap();
        assert_eq!(next, Span { start: read.end - 60, end: read.end + 60, step: 30 });
        // A minute's scrape comes later than two points.
        assert_eq!(span(NOW + 60).newest(read.end, 60).unwrap().start, read.end - 90);
        // Of half an hour's points the last two are asked for again all the same.
        let week = Range::Week.span(30, NOW);
        let next = Range::Week.span(30, NOW + 1_800).newest(week.end, 30).unwrap();
        assert_eq!(next.start, week.end - 3_600);
        // Somebody looked long ago: all of it.
        let late = span(NOW + 9_000);
        assert_eq!(late.newest(read.end, 30).unwrap(), late);
        // It stays on the same points, whatever they were.
        let odd = Span { start: 7, end: 1_007, step: 30 };
        assert_eq!((odd.newest(500, 30).unwrap().start - 7) % 30, 0);
    }

    #[test]
    fn what_a_person_writes_down_is_checked() {
        let kept = Some(NOW - DAY);
        for (start, end, kept, expected) in [
            (NOW - 100, NOW, None, Ok(())),
            (NOW - 100, NOW + 60, None, Ok(())),
            (NOW, NOW, None, Err(NotOne::Order)),
            (NOW, NOW + 61, None, Err(NotOne::Future)),
            (NOW - 30, NOW, None, Err(NotOne::TooShort)),
            (NOW - 2 * DAY, NOW, None, Ok(())),
            (NOW - 2 * DAY, NOW, kept, Err(NotOne::TooOld { from: NOW - DAY, is_known: true })),
            (
                NOW - 31 * DAY,
                NOW,
                None,
                Err(NotOne::TooOld { from: NOW - 30 * DAY, is_known: false }),
            ),
        ] {
            assert_eq!(check(start, end, NOW, kept), expected);
        }
    }
}
