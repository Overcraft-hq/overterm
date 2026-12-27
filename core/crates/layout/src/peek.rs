//! Every tab of the strip as a card, all at once: where each lies, and how a key
//! goes from one to the next.

use crate::ids::TabId;
use crate::splits::{Focus, Rect};

/// One tab's card: a bar with its name, and under it what the tab shows, as
/// large as that is times `part`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PeekCard {
    pub tab: TabId,
    pub frame: Rect,
    /// Under the bar.
    pub content: Rect,
}

/// The cards in their grid.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Peek {
    pub cards: Vec<PeekCard>,
    /// How large everything in them is, of what it is in the tab itself.
    pub part: f32,
}

impl Peek {
    /// A card's bar.
    pub const BAR: f32 = 24.0;
    pub const GAP: f32 = 14.0;
    const MARGIN: f32 = 16.0;
    /// Above the grid: whose tabs they are, and what was typed.
    const TITLE: f32 = 26.0;

    /// The tabs in rows that fill `area`, each in the shape of `whole`, which is
    /// what a tab has for itself. The last row, if it is short, in the middle.
    pub fn new(tabs: &[TabId], area: Rect, whole: (f32, f32)) -> Self {
        let inside = Rect::new(
            area.x + Self::MARGIN,
            area.y + Self::MARGIN + Self::TITLE,
            area.width - Self::MARGIN * 2.0,
            area.height - Self::MARGIN * 2.0 - Self::TITLE,
        );
        let (columns, part) = columns(tabs.len(), (inside.width, inside.height), whole);
        if part <= 0.0 {
            return Self::default();
        }
        let (wide, high) = ((whole.0 * part).floor(), (whole.1 * part).floor() + Self::BAR);
        let across = |count: usize, one: f32| count as f32 * (one + Self::GAP) - Self::GAP;
        let rows = tabs.len().div_ceil(columns);
        let top = inside.y + ((inside.height - across(rows, high)) / 2.0).max(0.0).floor();
        let card = |(at, tab): (usize, &TabId)| {
            let (row, column) = (at / columns, at % columns);
            let count = columns.min(tabs.len() - row * columns);
            let left = inside.x + ((inside.width - across(count, wide)) / 2.0).floor();
            let x = left + column as f32 * (wide + Self::GAP);
            let y = top + row as f32 * (high + Self::GAP);
            PeekCard {
                tab: *tab,
                frame: Rect::new(x, y, wide, high),
                content: Rect::new(x, y + Self::BAR, wide, high - Self::BAR),
            }
        };
        Self { cards: tabs.iter().enumerate().map(card).collect(), part }
    }

    /// Where an arrow, or Tab, goes from a card, among those that `found` says
    /// are found: the nearest that way, one in the same row or column before
    /// any other. At the edge it stays; Tab goes round. From one that isn't
    /// found, to the first that is.
    pub fn step(&self, from: TabId, to: Focus, found: impl Fn(TabId) -> bool) -> Option<TabId> {
        let cards: Vec<&PeekCard> = self.cards.iter().filter(|it| found(it.tab)).collect();
        let Some(at) = cards.iter().position(|it| it.tab == from) else {
            return cards.first().map(|it| it.tab);
        };
        let next = |by: usize| Some(cards[(at + by) % cards.len()].tab);
        let middle =
            |it: &PeekCard| (it.frame.x + it.frame.width / 2.0, it.frame.y + it.frame.height / 2.0);
        let here = middle(cards[at]);
        let cost = |it: &&PeekCard| {
            let (x, y) = middle(it);
            let (x, y) = (x - here.0, y - here.1);
            let (along, across) = match to {
                Focus::Left => (-x, y),
                Focus::Right => (x, y),
                Focus::Up => (-y, x),
                _ => (y, x),
            };
            (along > 0.5).then_some((along + across.abs() * 3.0, it.tab))
        };
        match to {
            Focus::Next => next(1),
            Focus::Previous => next(cards.len() - 1),
            _ => {
                let nearest = cards.iter().filter_map(cost);
                let nearest = nearest.min_by(|a, b| a.0.total_cmp(&b.0));
                Some(nearest.map_or(from, |it| it.1))
            }
        }
    }
}

/// In how many columns so many cards are largest, and how large that is.
fn columns(count: usize, area: (f32, f32), whole: (f32, f32)) -> (usize, f32) {
    let mut best = (1, 0.0);
    if whole.0 <= 0.0 || whole.1 <= 0.0 {
        return best;
    }
    for columns in 1..=count {
        let rows = count.div_ceil(columns);
        let room = |area: f32, count: usize| (area - Peek::GAP * (count - 1) as f32) / count as f32;
        let (wide, high) = (room(area.0, columns), room(area.1, rows) - Peek::BAR);
        let part = (wide / whole.0).min(high / whole.1);
        if part > best.1 {
            best = (columns, part);
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect { x: 40.0, y: 60.0, width: 1200.0, height: 800.0 };

    fn grid(count: usize) -> (Vec<TabId>, Peek) {
        let tabs: Vec<TabId> = (0..count).map(|_| TabId::new()).collect();
        let peek = Peek::new(&tabs, AREA, (AREA.width, AREA.height));
        (tabs, peek)
    }

    #[test]
    fn every_tab_has_a_card_and_none_lies_on_another() {
        for count in 1..=30 {
            let (tabs, peek) = grid(count);
            assert_eq!(peek.cards.iter().map(|it| it.tab).collect::<Vec<_>>(), tabs);
            for (at, one) in peek.cards.iter().enumerate() {
                let Rect { x, y, width, height } = one.frame;
                assert!(x >= AREA.x && x + width <= AREA.x + AREA.width, "{count}: {one:?}");
                assert!(y >= AREA.y && y + height <= AREA.y + AREA.height, "{count}: {one:?}");
                assert_eq!(
                    (width, height),
                    (peek.cards[0].frame.width, peek.cards[0].frame.height)
                );
                // The shape of what it shows, to the pixel.
                let shape = one.content.width / one.content.height;
                assert!((shape - 1.5).abs() < 0.02, "{count}: {shape}");
                for other in &peek.cards[at + 1..] {
                    let other = other.frame;
                    let beside = x + width <= other.x || other.x + width <= x;
                    assert!(beside || y + height <= other.y || other.y + height <= y, "{count}");
                }
            }
        }
    }

    #[test]
    fn they_are_as_large_as_there_is_room_for() {
        let area = (1000.0, 700.0);
        assert_eq!((columns(1, area, area).0, columns(4, area, area).0), (1, 2));
        for count in 1..=12 {
            let (_, part) = columns(count, area, area);
            for other in 1..=count {
                let rows = count.div_ceil(other);
                let wide = (area.0 - Peek::GAP * (other - 1) as f32) / other as f32;
                let high = (area.1 - Peek::GAP * (rows - 1) as f32) / rows as f32 - Peek::BAR;
                assert!((wide / area.0).min(high / area.1) <= part + 0.0001, "{count} in {other}");
            }
        }
        // Nowhere to put them, or nothing to show.
        let none = Rect::new(0.0, 0.0, 0.0, 0.0);
        assert_eq!(Peek::new(&[TabId::new()], none, area), Peek::default());
        assert_eq!(Peek::new(&[TabId::new()], AREA, (0.0, 0.0)), Peek::default());
        assert_eq!(Peek::new(&[], AREA, area), Peek::default());
    }

    /// Two rows of two.
    #[test]
    fn a_key_goes_to_the_next_card() {
        let (tabs, peek) = grid(4);
        let to = |from: usize, to| {
            let to = peek.step(tabs[from], to, |_| true).unwrap();
            tabs.iter().position(|it| *it == to).unwrap()
        };
        assert_eq!((to(0, Focus::Right), to(0, Focus::Down)), (1, 2));
        assert_eq!((to(3, Focus::Left), to(3, Focus::Up)), (2, 1));
        // At an edge it stays.
        assert_eq!((to(0, Focus::Left), to(0, Focus::Up)), (0, 0));
        assert_eq!((to(3, Focus::Right), to(3, Focus::Down)), (3, 3));
        // Tab goes on to the next row, and round.
        assert_eq!((to(1, Focus::Next), to(3, Focus::Next), to(0, Focus::Previous)), (2, 0, 3));
        assert_eq!(peek.step(TabId::new(), Focus::Right, |_| true), Some(tabs[0]));
        // Past those that what was typed doesn't find.
        let found = |it: TabId| it != tabs[1];
        assert_eq!(peek.step(tabs[0], Focus::Next, found), Some(tabs[2]));
        assert_eq!(peek.step(tabs[1], Focus::Next, found), Some(tabs[0]));
        assert_eq!(peek.step(tabs[0], Focus::Next, |_| false), None);
        let (one, alone) = grid(1);
        assert_eq!(alone.step(one[0], Focus::Next, |_| true), Some(one[0]));
    }
}
