//! A list's order held while the person works it. Sorted by what each uses, the
//! rows move with every reading, and a press meant for one would hit the one that
//! came into its place. What the rows say goes on changing.

use std::collections::HashMap;
use std::hash::Hash;
use std::time::{Duration, Instant};

/// What the person does with the list.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Hold {
    /// When the pointer moved over the list last; `None` while it is elsewhere.
    moved: Option<Instant>,
    is_pressing: bool,
    /// A menu or a question is about one of the rows.
    is_asking: bool,
}

impl Hold {
    /// People leave the pointer on a list and read: resting so long, it holds
    /// nothing any more.
    pub const REST: Duration = Duration::from_secs(5);

    pub fn moved(&mut self, now: Instant) {
        self.moved = Some(now);
    }

    pub fn left(&mut self) {
        self.moved = None;
    }

    pub fn press(&mut self, is_down: bool, now: Instant) {
        self.is_pressing = is_down;
        self.moved = Some(now);
    }

    pub fn ask(&mut self, is_open: bool) {
        self.is_asking = is_open;
    }

    pub fn holds(&self, now: Instant) -> bool {
        self.is_pressing
            || self.is_asking
            || self.moved.is_some_and(|moved| now.saturating_duration_since(moved) < Self::REST)
    }

    /// When it lets go if nothing more is done; `None` while something is, and
    /// when nothing holds.
    pub fn ends(&self) -> Option<Instant> {
        let is_pointer_alone = !self.is_pressing && !self.is_asking;
        self.moved.filter(|_| is_pointer_alone).map(|moved| moved + Self::REST)
    }
}

/// Each of `shown` as `next` has it, in its place still. One that is gone says
/// what it said last, one that came isn't there yet.
pub fn held<T: Clone, K: Eq + Hash>(shown: &[T], next: &[T], name: impl Fn(&T) -> K) -> Vec<T> {
    let next: HashMap<K, &T> = next.iter().map(|it| (name(it), it)).collect();
    shown.iter().map(|it| (*next.get(&name(it)).unwrap_or(&it)).clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_is_held_while_it_is_worked() {
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let mut hold = Hold::default();
        assert!(!hold.holds(start) && hold.ends().is_none());
        hold.moved(start);
        assert!(hold.holds(at(4)) && !hold.holds(at(5)));
        assert_eq!(hold.ends(), Some(at(5)));
        // As long as a button is down, and from when it is let go of.
        hold.press(true, at(6));
        assert!(hold.holds(at(60)) && hold.ends().is_none());
        hold.press(false, at(60));
        assert!(hold.holds(at(64)) && !hold.holds(at(65)));
        hold.ask(true);
        hold.left();
        assert!(hold.holds(at(600)) && hold.ends().is_none());
        hold.ask(false);
        assert!(!hold.holds(at(600)));
    }

    #[test]
    fn what_is_held_says_the_new_in_the_old_order() {
        let shown = [(1, "a"), (2, "b"), (3, "c")];
        let next = [(3, "C"), (4, "D"), (1, "A")];
        assert_eq!(held(&shown, &next, |it| it.0), [(1, "A"), (2, "b"), (3, "C")]);
    }
}
