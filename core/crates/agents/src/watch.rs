//! Agents that say nothing: which panes are read to see whether one asks something,
//! and which have gone quiet.
//!
//! Nothing is read for this that isn't read anyway.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::{Duration, Instant};

use crate::attention::Attention;
use crate::question::{NEAR, is_hint};
use crate::screen::Screen;

/// So often the screens of [`is_read`] are read, and so long it is believed which
/// agent runs in a pane.
pub const EVERY: Duration = Duration::from_secs(3);
pub const AGENT_FOR: Duration = Duration::from_secs(10);

/// Whether a pane's screen is read now: something runs there that gives no sign itself,
/// and nobody looks. Where a question was read it is read until that is gone.
pub fn is_read(is_running: bool, gives_signs: bool, is_visible: bool, has_asked: bool) -> bool {
    has_asked || is_running && !gives_signs && !is_visible
}

/// An agent of which nothing was heard for long.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Quiet {
    /// It waits for the person all this time. Else it works, by what it says, and
    /// nothing comes of it.
    pub waits: bool,
    /// The last that was heard, or when it began to wait.
    pub since: Instant,
}

impl Quiet {
    /// `works`: its screen says so ([`Screen::says_it_works`]), where its tab doesn't.
    /// `last`: when something was new in one of its panes or in its log. `after` so
    /// long it is quiet, and never after none.
    pub fn of(
        tab: &Attention,
        works: bool,
        last: Option<Instant>,
        after: Duration,
        now: Instant,
    ) -> Option<Self> {
        let waits = tab.waiting_since();
        let since = match waits {
            Some(since) => since,
            None if tab.is_working() || works => tab.working_since().max(last)?,
            None => return None,
        };
        let is_long = !after.is_zero() && now.saturating_duration_since(since) >= after;
        is_long.then_some(Self { waits: waits.is_some(), since })
    }

    /// `agent`: `Codex`, where it is known.
    pub fn words(&self, agent: Option<&str>, now: Instant) -> String {
        let minutes = (now.saturating_duration_since(self.since).as_secs() / 60).max(1);
        let long = match (minutes / 60, minutes % 60) {
            (0, _) => format!("{minutes} min"),
            (hours, 0) => format!("{hours} h"),
            (hours, rest) => format!("{hours} h {rest} min"),
        };
        match self.waits {
            true => format!("Waiting for you for {long}"),
            false => {
                let agent = agent.unwrap_or("The agent");
                format!("{agent} seems to be working, but nothing new for {long}")
            }
        }
    }
}

impl Screen {
    /// Whether an agent says on it that it works, by the key that stops it.
    pub fn says_it_works(&self) -> bool {
        self.near().any(|row| {
            let text = row.to_lowercase();
            // A dialog says that Esc closes it, and nothing before that.
            text.contains("esc to interrupt")
                || text.contains("esc interrupt")
                || text.contains("esc to cancel") && !is_hint(row)
        })
    }

    /// A number that is another when something else is written there. A clock that
    /// goes on and a mark that turns are nothing new.
    pub fn digest(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        for row in self.near() {
            row.chars().filter(|it| it.is_alphabetic()).for_each(|it| it.hash(&mut hasher));
            '\n'.hash(&mut hasher);
        }
        hasher.finish()
    }

    fn near(&self) -> impl Iterator<Item = &str> {
        self.rows[self.rows.len().saturating_sub(NEAR)..].iter().map(|it| it.text.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::attention::{Event, Listening, Mark, Source};

    const TEN: Duration = Duration::from_secs(600);

    fn minutes(count: u64) -> Duration {
        Duration::from_secs(count * 60)
    }

    #[test]
    fn who_is_read() {
        assert!(is_read(true, false, false, false));
        assert!(!is_read(true, false, true, false), "he is there");
        assert!(!is_read(true, true, false, false), "it says so itself");
        assert!(!is_read(false, false, false, false), "a shell at its prompt");
        assert!(is_read(false, true, true, true), "to see the question go");
    }

    #[test]
    fn an_agent_that_works_and_brings_nothing_is_quiet() {
        let start = Instant::now();
        let mut tab = Attention::default();
        let quiet = |tab: &Attention, works, last: Option<u64>, now| {
            let last = last.map(|it| start + minutes(it));
            Quiet::of(tab, works, last, TEN, start + minutes(now)).map(|it| (it.waits, it.since))
        };
        assert_eq!(quiet(&tab, false, Some(0), 90), None, "it rests");
        assert_eq!(quiet(&tab, true, Some(3), 13), Some((false, start + minutes(3))));
        assert_eq!(quiet(&tab, true, None, 90), None, "since when nobody knows");

        tab.hear(Event::Working(None), Listening::new(false), start + minutes(20));
        tab.hear(Event::Working(Some(5)), Listening::new(false), start + minutes(29));
        assert_eq!(quiet(&tab, false, Some(1), 29), None, "it began a while after that");
        assert_eq!(quiet(&tab, false, Some(1), 30), Some((false, start + minutes(20))));
        assert_eq!(quiet(&tab, false, Some(25), 34), None);
        assert_eq!(Quiet::of(&tab, true, None, Duration::ZERO, start + minutes(99)), None);

        tab.tell(Source::Tool, Mark::Waiting, "scale api", false, start + minutes(40));
        assert_eq!(quiet(&tab, true, Some(49), 50), Some((true, start + minutes(40))));
        tab.over(Source::Tool);
        tab.hear(Event::Stopped, Listening::new(true), start + minutes(51));
        assert_eq!(quiet(&tab, false, None, 99), None);
    }

    #[test]
    fn how_long_in_words() {
        let start = Instant::now();
        let words = |waits, agent, seconds| {
            let quiet = Quiet { waits, since: start };
            quiet.words(agent, start + Duration::from_secs(seconds))
        };
        assert_eq!(
            words(false, Some("Codex"), 12 * 60),
            "Codex seems to be working, but nothing new for 12 min"
        );
        assert_eq!(words(true, None, 65 * 60), "Waiting for you for 1 h 5 min");
        assert_eq!(words(true, None, 7200), "Waiting for you for 2 h");
        assert_eq!(words(true, None, 5), "Waiting for you for 1 min");
    }

    #[test]
    fn a_clock_that_goes_on_is_nothing_new() {
        let digest = |text| Screen::new(text, 80).digest();
        let works = "Running tests\n⠋ Working (12s • esc to interrupt)";
        assert_eq!(digest(works), digest("Running tests\n⠙ Working (47s • esc to interrupt)"));
        assert_ne!(digest(works), digest("Running tests\nok\n⠙ Working (47s • esc to interrupt)"));
    }

    #[test]
    fn it_works_by_the_key_that_stops_it() {
        let works = |text| Screen::new(text, 80).says_it_works();
        for text in [
            "• Working (3s • esc to interrupt)",
            "⠏ Thinking (esc to cancel, 4s)",
            "  esc interrupt",
            "⏵⏵ accept edits on (shift+tab to cycle) · Esc to interrupt",
        ] {
            assert!(works(text), "{text}");
        }
        assert!(!works("> type a message\n? for shortcuts"));
        assert!(!works(
            "Do you want to proceed?\n❯ 1. Yes\n  2. No\n\nEsc to cancel · Tab to amend"
        ));
    }
}
