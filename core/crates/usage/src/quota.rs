//! What is left, as an agent was last told and wrote down. It is as old as
//! that: an agent hears of its limits only while it works, and hours old is
//! usual. So a percentage can't be had without the time it is asked at, and of
//! a window that has begun anew since there is none.

use std::fmt;

use jiff::{SignedDuration, Timestamp};

use crate::plain::plain;

/// The limits of one account.
#[derive(Debug, Clone, PartialEq)]
pub struct Quota {
    /// What tells it from the agent's others: another account's folder, a limit
    /// that only some models have. `None`: the agent's own.
    pub name: Option<String>,
    /// "plus", "max": what the agent calls the plan, when it says.
    pub plan: Option<String>,
    pub taken: Taken,
    pub meters: Vec<Meter>,
}

impl Quota {
    /// All its windows have begun anew since: it says nothing of now, and only
    /// the agent can say more.
    pub fn is_stale(&self, now: Timestamp) -> bool {
        self.meters.iter().all(|meter| meter.state(now) == State::RolledOver)
    }

    /// The one for a glance: the window that one works in. When there is none
    /// the fullest of the others.
    pub fn gauge(&self, now: Timestamp) -> Option<&Meter> {
        let used = |meter: &&Meter| match meter.state(now) {
            State::Used { percent, .. } => Some(percent),
            State::RolledOver => None,
        };
        let live = || self.meters.iter().filter(|meter| used(meter).is_some());
        live().find(|meter| meter.is_session).or_else(|| {
            live().reduce(|one, other| if used(&other) > used(&one) { other } else { one })
        })
    }
}

/// When the figures were true.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Taken {
    pub at: Timestamp,
    /// The agent wrote no time beside them, or one that can't be: they are from
    /// `at` or from before it.
    pub or_before: bool,
}

/// A clock may be ahead of another by so much.
const AHEAD: SignedDuration = SignedDuration::from_secs(60);

impl Taken {
    /// `said` is what stands beside the figures, `written` when the disk says
    /// that their file was written to.
    pub(crate) fn of(said: Option<Timestamp>, written: Option<Timestamp>, now: Timestamp) -> Self {
        match said {
            Some(at) if at <= now.saturating_add(AHEAD).unwrap_or(now) => {
                Self { at, or_before: false }
            }
            _ => Self { at: written.map_or(now, |written| written.min(now)), or_before: true },
        }
    }

    /// How old they are; at least so old, when they are `or_before`.
    pub fn age(&self, now: Timestamp) -> SignedDuration {
        now.duration_since(self.at).max(SignedDuration::ZERO)
    }

    /// "just now", "20 min ago", "more than 8 h ago".
    pub fn words(&self, now: Timestamp) -> String {
        let seconds = self.age(now).as_secs();
        let ago = match seconds {
            ..90 if self.or_before => return "some time ago".to_owned(),
            ..90 => return "just now".to_owned(),
            90..5400 => format!("{} min ago", seconds / 60),
            5400..172_800 => format!("{} h ago", seconds / 3600),
            _ => format!("{} d ago", seconds / 86_400),
        };
        if self.or_before { format!("more than {ago}") } else { ago }
    }
}

/// One window of a quota.
#[derive(Debug, Clone, PartialEq)]
pub struct Meter {
    /// "5-hour", "Weekly", "Extra usage".
    pub name: String,
    /// The window that one is in right now, Claude's session or Codex's five
    /// hours: the one that is worth a glance.
    pub is_session: bool,
    used: f64,
    money: Option<Money>,
    resets: Option<Timestamp>,
    /// Then nothing here is true any more, at the latest.
    ends: Option<Timestamp>,
}

/// Where an agent gives money beside a percentage, in dollars.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Money {
    pub used: Option<f64>,
    pub limit: Option<f64>,
}

/// What a window says at a time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum State {
    Used {
        /// Of a hundred, as the agent was told. It may be more.
        percent: f64,
        resets: Option<Timestamp>,
        money: Option<Money>,
    },
    /// It has begun anew since the figures were taken. What was used then says
    /// nothing of the window that runs now.
    RolledOver,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Easy,
    Close,
    Spent,
}

impl Meter {
    /// `length` is how long the window is: when the agent didn't write down
    /// when it ends, it ends no later than that after the figures were taken.
    pub(crate) fn new(
        name: String,
        used: f64,
        resets: Option<Timestamp>,
        length: Option<SignedDuration>,
        taken: Taken,
    ) -> Self {
        let ends = resets.or_else(|| taken.at.checked_add(length?).ok());
        // It comes from a service, by way of a file, and goes on a screen.
        let name = plain(&name).into_owned();
        Self { name, is_session: false, used, money: None, resets, ends }
    }

    pub(crate) fn with_money(mut self, used: Option<f64>, limit: Option<f64>) -> Self {
        self.money = (used.is_some() || limit.is_some()).then_some(Money { used, limit });
        self
    }

    pub(crate) fn of_session(mut self, is_session: bool) -> Self {
        self.is_session = is_session;
        self
    }

    pub fn state(&self, now: Timestamp) -> State {
        if self.ends.is_some_and(|ends| ends <= now) {
            return State::RolledOver;
        }
        State::Used { percent: self.used, resets: self.resets, money: self.money }
    }

    /// How much of the bar is full, from 0 to 1.
    pub fn fraction(&self, now: Timestamp) -> f64 {
        match self.state(now) {
            State::Used { percent, .. } => (percent / 100.0).clamp(0.0, 1.0),
            State::RolledOver => 0.0,
        }
    }

    pub fn level(&self, now: Timestamp) -> Level {
        match self.state(now) {
            State::Used { percent, .. } if percent >= 95.0 => Level::Spent,
            State::Used { percent, .. } if percent >= 80.0 => Level::Close,
            _ => Level::Easy,
        }
    }

    /// "90%", and "—" of a window that has begun anew.
    pub fn reading(&self, now: Timestamp) -> String {
        match self.state(now) {
            State::Used { percent, .. } => format!("{}%", Whole(percent)),
            State::RolledOver => "—".to_owned(),
        }
    }

    /// "resets in 2 h 14 m", "rolled over", and nothing when nobody knows.
    pub fn resets(&self, now: Timestamp) -> String {
        let State::Used { resets, .. } = self.state(now) else { return "rolled over".to_owned() };
        let Some(resets) = resets else { return String::new() };
        let minutes = resets.duration_since(now).as_secs() / 60;
        let (hours, days) = (minutes / 60, minutes / 60 / 24);
        let and =
            |rest: i64, of: &str| if rest > 0 { format!(" {rest} {of}") } else { String::new() };
        match minutes {
            ..1 => "resets in a moment".to_owned(),
            1..60 => format!("resets in {minutes} m"),
            60..1440 => format!("resets in {hours} h{}", and(minutes % 60, "m")),
            _ => format!("resets in {days} d{}", and(hours % 24, "h")),
        }
    }

    /// What the bar's length and its colour say, for who hears it.
    pub fn spoken(&self, now: Timestamp) -> String {
        let State::Used { percent, .. } = self.state(now) else {
            return "rolled over — no reading yet for the window running now".to_owned();
        };
        let mut words = vec![format!("{}% used", Whole(percent))];
        match self.level(now) {
            Level::Spent => words.push("at the limit".to_owned()),
            Level::Close => words.push("near the limit".to_owned()),
            Level::Easy => {}
        }
        words.extend(Some(self.resets(now)).filter(|resets| !resets.is_empty()));
        words.join(", ")
    }
}

/// A percentage as it is written, to a whole number. What isn't used up isn't
/// said to be.
struct Whole(f64);

impl fmt::Display for Whole {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let whole = if self.0 < 100.0 { self.0.round().min(99.0) } else { self.0.round() };
        write!(f, "{}", whole.max(0.0) as u64)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn now() -> Timestamp {
        Timestamp::from_second(1_792_000_000).unwrap()
    }

    fn after(seconds: i64) -> Timestamp {
        Timestamp::from_second(1_792_000_000 + seconds).unwrap()
    }

    fn just() -> Taken {
        Taken { at: now(), or_before: false }
    }

    fn meter(used: f64, resets: i64) -> Meter {
        Meter::new("x".to_owned(), used, Some(after(resets)), None, just())
    }

    #[test]
    fn a_reading_and_its_bar() {
        let meter = meter(90.0, 3600);
        assert_eq!(meter.reading(now()), "90%");
        assert_eq!(meter.fraction(now()), 0.9);
        assert_eq!(meter.resets(now()), "resets in 1 h");
        assert_eq!(meter.level(now()), Level::Close);
        assert_eq!(meter.spoken(now()), "90% used, near the limit, resets in 1 h");
    }

    #[test]
    fn a_name_hides_nothing() {
        let meter = Meter::new("Week\u{202e}ly\u{200b}".to_owned(), 1.0, None, None, just());
        assert_eq!(meter.name, "Weekly");
    }

    #[test]
    fn a_window_that_has_begun_anew_has_no_percentage() {
        for resets in [-100_000, -60, -1, 0] {
            let meter = meter(90.0, resets).with_money(Some(30.0), Some(250.0));
            assert_eq!(meter.state(now()), State::RolledOver);
            assert_eq!(meter.reading(now()), "—");
            assert_eq!(meter.fraction(now()), 0.0);
            assert_eq!(meter.resets(now()), "rolled over");
            assert_eq!(meter.level(now()), Level::Easy);
            assert!(!meter.spoken(now()).contains('%'));
        }
    }

    /// Figures of a five-hour window, taken six hours ago, with no word on when
    /// it ends.
    #[test]
    fn one_that_must_have_ended_since_has_begun_anew() {
        let hours = SignedDuration::from_hours;
        let meter = Meter::new("x".to_owned(), 90.0, None, Some(hours(5)), just());
        assert_eq!(meter.reading(after(4 * 3600)), "90%");
        assert_eq!(meter.resets(after(4 * 3600)), "", "when it does is not known");
        assert_eq!(meter.reading(after(5 * 3600)), "—");
        let unknown = Meter::new("x".to_owned(), 90.0, None, None, just());
        assert_eq!(unknown.reading(after(900 * 3600)), "90%");
    }

    #[test]
    fn how_long_it_still_runs() {
        assert_eq!(meter(1.0, 30).resets(now()), "resets in a moment");
        assert_eq!(meter(1.0, 1800).resets(now()), "resets in 30 m");
        assert_eq!(meter(1.0, 8100).resets(now()), "resets in 2 h 15 m");
        assert_eq!(meter(1.0, 200_000).resets(now()), "resets in 2 d 7 h");
        assert_eq!(meter(1.0, 172_800).resets(now()), "resets in 2 d");
    }

    #[test]
    fn what_is_not_used_up_is_not_said_to_be() {
        let reading = |used| meter(used, 60).reading(now());
        assert_eq!([reading(99.6), reading(100.0), reading(130.2)], ["99%", "100%", "130%"]);
        assert_eq!([reading(0.4), reading(4.5), reading(-1.0)], ["0%", "5%", "0%"]);
        assert_eq!(meter(130.2, 60).fraction(now()), 1.0);
    }

    #[test]
    fn the_gauge_shows_the_session_and_else_the_fullest() {
        let session = |used, resets| Meter { is_session: true, ..meter(used, resets) };
        let named = |name: &str, used| Meter { name: name.to_owned(), ..meter(used, 86_400) };
        let quota = |meters| Quota { name: None, plan: None, taken: just(), meters };
        let shown = |quota: &Quota| quota.gauge(now()).map(|meter| meter.reading(now()));
        let working = quota(vec![named("all", 34.0), session(9.0, 3600)]);
        assert_eq!(shown(&working).as_deref(), Some("9%"));
        let over = quota(vec![session(99.0, -1), named("all", 28.0), named("one", 64.0)]);
        assert_eq!(shown(&over).as_deref(), Some("64%"));
        assert!(!over.is_stale(now()));
        assert!(over.is_stale(after(86_400)));
        assert_eq!(over.gauge(after(86_400)), None);
    }

    #[test]
    fn how_old_the_figures_are_is_always_known() {
        let words = |said: Option<i64>, written: Option<i64>| {
            Taken::of(said.map(after), written.map(after), now()).words(now())
        };
        assert_eq!(words(Some(-30), None), "just now");
        assert_eq!(words(Some(-1200), Some(0)), "20 min ago");
        assert_eq!(words(Some(-31_500), None), "8 h ago");
        assert_eq!(words(Some(-200_000), None), "2 d ago");
        assert_eq!(words(Some(30), None), "just now", "a clock that is a little ahead");
        assert_eq!(words(None, Some(-1200)), "more than 20 min ago");
        // A time that can't be is none, or it would be the newest for a day.
        assert_eq!(words(Some(86_400), Some(-7200)), "more than 2 h ago");
        assert_eq!(words(None, Some(86_400)), "some time ago");
        assert_eq!(words(None, None), "some time ago");
    }
}
