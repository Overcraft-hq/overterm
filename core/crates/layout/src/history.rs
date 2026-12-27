//! Where you have been, over tabs and panes, for Back and Forward: after a
//! jump to the tab that needs you, one key returns. As a browser's: going
//! somewhere new from the middle drops what was ahead.

use crate::ids::{PaneId, TabId};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub tab: TabId,
    /// The pane that had the keyboard.
    pub pane: PaneId,
}

/// Whether a place is still open is the caller's to say, when a step is taken:
/// nothing here has to be told that a tab or a pane closed.
#[derive(Clone, Debug, Default)]
pub struct History {
    places: Vec<Place>,
    /// Where in them you are; meaningless while there are none.
    at: usize,
}

impl History {
    /// Older places than this many are forgotten.
    pub const LIMIT: usize = 50;

    pub fn current(&self) -> Option<Place> {
        self.places.get(self.at).copied()
    }

    pub fn places(&self) -> &[Place] {
        &self.places
    }

    /// You are at `place`. Nothing when you were already: a step taken here
    /// arrives as a visit too.
    pub fn visit(&mut self, place: Place) {
        if self.current() == Some(place) {
            return;
        }
        self.places.truncate(self.at + 1);
        self.places.push(place);
        self.places.drain(..self.places.len().saturating_sub(Self::LIMIT));
        self.at = self.places.len() - 1;
    }

    /// The nearest place `by` (−1 back, 1 forward) that is somewhere else to
    /// go, and stands there. `open` gives a place as it is now: None when its
    /// tab closed, another pane of its tab when only the pane did. None, and
    /// nothing moves, when there is none.
    pub fn step(&mut self, by: isize, open: impl Fn(Place) -> Option<Place>) -> Option<Place> {
        let (at, place) = self.next(by, open)?;
        self.at = at;
        self.places[at] = place;
        Some(place)
    }

    pub fn can_step(&self, by: isize, open: impl Fn(Place) -> Option<Place>) -> bool {
        self.next(by, open).is_some()
    }

    fn next(&self, by: isize, open: impl Fn(Place) -> Option<Place>) -> Option<(usize, Place)> {
        let here = self.current();
        let mut at = self.at.checked_add_signed(by)?;
        while let Some(&place) = self.places.get(at) {
            if let Some(place) = open(place).filter(|it| Some(*it) != here) {
                return Some((at, place));
            }
            at = at.checked_add_signed(by)?;
        }
        None
    }
}
