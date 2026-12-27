//! A tab dragged out of the strip and onto a pane of the one in front: it joins
//! that tab, all its panes with it. The one way to have two things that run
//! already side by side.

use crate::ids::{PaneId, TabId};
use crate::splits::{Direction, Rect};
use crate::tabs::Tabs;

/// Where in a pane it is let go of. An edge says which way the pane is split;
/// the middle, the large and easy target, does it to the right.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone {
    Up,
    Down,
    Left,
    Right,
    Into,
}

/// How much of each side is that side's: enough to hit without aiming, and
/// little enough for the middle to be the middle.
const EDGE: f32 = 0.25;

impl Zone {
    pub const ALL: [Self; 5] = [Self::Up, Self::Down, Self::Left, Self::Right, Self::Into];

    pub fn name(self) -> &'static str {
        match self {
            Self::Up => "Split Up",
            Self::Down => "Split Down",
            Self::Left => "Split Left",
            Self::Right => "Split Right",
            Self::Into => "Add to this tab",
        }
    }

    pub fn direction(self) -> Direction {
        match self {
            Self::Up => Direction::Up,
            Self::Down => Direction::Down,
            Self::Left => Direction::Left,
            Self::Right | Self::Into => Direction::Right,
        }
    }

    /// The one a point of a pane is in; none outside of it. The corners are the
    /// top's and the foot's: a pane is wider than it is high, so theirs are the
    /// ones that are hit unmeant.
    pub fn at(x: f32, y: f32, pane: Rect) -> Option<Self> {
        let (x, y) = ((x - pane.x) / pane.width, (y - pane.y) / pane.height);
        // What a pane without any room gives is no number, and in no range.
        if !(0.0..1.0).contains(&x) || !(0.0..1.0).contains(&y) {
            return None;
        }
        Some(match (x, y) {
            (_, y) if y < EDGE => Self::Up,
            (_, y) if y > 1.0 - EDGE => Self::Down,
            (x, _) if x < EDGE => Self::Left,
            (x, _) if x > 1.0 - EDGE => Self::Right,
            _ => Self::Into,
        })
    }

    /// The part of the pane that it is.
    pub fn frame(self, pane: Rect) -> Rect {
        let Rect { x, y, width, height } = pane;
        let (wide, high) = (width * EDGE, height * EDGE);
        let between = height - 2.0 * high;
        match self {
            Self::Up => Rect::new(x, y, width, high),
            Self::Down => Rect::new(x, y + height - high, width, high),
            Self::Left => Rect::new(x, y + high, wide, between),
            Self::Right => Rect::new(x + width - wide, y + high, wide, between),
            Self::Into => Rect::new(x + wide, y + high, width - 2.0 * wide, between),
        }
    }
}

impl Tabs {
    /// Puts a tab's panes beside one of another's, as they stand among each
    /// other. That tab is in front then, and the keyboard is where the first
    /// one had it. False when there is nothing to do it to.
    pub fn drop_onto(&mut self, tab: TabId, onto: PaneId, to: Direction) -> bool {
        let target = self.of_pane(onto).map(|it| it.id).filter(|it| self.index(*it).is_some());
        let Some(target) = target.filter(|it| *it != tab) else { return false };
        let Some(dropped) = self.remove(tab) else { return false };
        if let Some(target) = self.get_mut(target) {
            target.panes = target.panes.clone().grafting(dropped.panes, onto, to);
            target.zoomed = None;
            target.go_to(dropped.focused);
        }
        self.reveal(target);
        true
    }
}
