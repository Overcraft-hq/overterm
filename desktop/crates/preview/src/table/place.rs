//! Which part of a table is seen. A table may be higher than 32 bits can say
//! exactly, so it is counted in 64, and only what is on the screen becomes the
//! interface's pixels.

use std::ops::Range;

/// The height of a row.
pub(crate) const ROW: f32 = 22.0;

/// As high as a table is for its scroll bar, whose pixels have 32 bits.
const BAR: f64 = 4_000_000.0;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Place {
    top: f64,
    left: f32,
    rows: u64,
    width: f32,
    view: [f32; 2],
}

impl Place {
    /// How many rows there are, and how wide all the columns are together.
    pub fn set_table(&mut self, rows: u64, width: f32) {
        (self.rows, self.width) = (rows, width);
        self.hold();
    }

    /// Whether that is another size than it was.
    pub fn set_view(&mut self, view: [f32; 2]) -> bool {
        let is_new = self.view != view;
        self.view = view;
        self.hold();
        is_new
    }

    pub fn view(&self) -> [f32; 2] {
        self.view
    }

    pub fn left(&self) -> f32 {
        self.left
    }

    fn height(&self) -> f64 {
        self.rows as f64 * f64::from(ROW)
    }

    fn furthest(&self) -> (f64, f32) {
        let [width, height] = self.view;
        ((self.height() - f64::from(height)).max(0.0), (self.width - width).max(0.0))
    }

    fn hold(&mut self) {
        // Before it is laid out there is nothing to be held to.
        if self.view[1] > 0.0 {
            let (top, left) = self.furthest();
            (self.top, self.left) = (self.top.clamp(0.0, top), self.left.clamp(0.0, left));
        }
    }

    /// The rows any of which is seen.
    pub fn seen(&self) -> Range<u64> {
        let first = (self.top / f64::from(ROW)).floor();
        let last = ((self.top + f64::from(self.view[1])) / f64::from(ROW)).ceil();
        (first as u64).min(self.rows)..(last as u64).min(self.rows)
    }

    /// Where a row's top is in the view.
    pub fn y(&self, row: u64) -> f32 {
        (row as f64 * f64::from(ROW) - self.top) as f32
    }

    /// The row at so much below the view's top; past the last, the last.
    pub fn row_at(&self, y: f32) -> Option<u64> {
        let row = ((self.top + f64::from(y)).max(0.0) / f64::from(ROW)) as u64;
        self.rows.checked_sub(1).map(|last| row.min(last))
    }

    /// How many rows a page is.
    pub fn page(&self) -> u64 {
        ((self.view[1] / ROW) as u64).saturating_sub(1).max(1)
    }

    pub fn move_by(&mut self, x: f32, y: f32) {
        self.top += f64::from(y);
        self.left += x;
        self.hold();
    }

    pub fn show_row(&mut self, row: u64) {
        let (top, view) = (row as f64 * f64::from(ROW), f64::from(self.view[1]));
        self.top = self.top.min(top).max(top + f64::from(ROW) - view);
        self.hold();
    }

    pub fn show_columns(&mut self, range: Range<f32>) {
        // One wider than the view by its beginning.
        self.left = self.left.max(range.end - self.view[0]).min(range.start);
        self.hold();
    }

    /// As its scroll bar has it: how large it all is, and how far it is moved,
    /// which is never more than nothing.
    pub fn bar(&self) -> ([f32; 2], [f32; 2]) {
        let height = self.height().min(BAR);
        let (top, _) = self.furthest();
        let share = if top > 0.0 { self.top / top } else { 0.0 };
        let moved = share * (height - f64::from(self.view[1])).max(0.0);
        ([self.width, height as f32], [-self.left, -(moved as f32)])
    }

    pub fn set_bar(&mut self, [x, y]: [f32; 2]) {
        let ([_, height], [was_x, was_y]) = self.bar();
        // A bar that is moved sideways says the other way too, less exactly.
        if y != was_y || x == was_x {
            let way = f64::from(height - self.view[1]);
            let share = if way > 0.0 { -f64::from(y) / way } else { 0.0 };
            self.top = share * self.furthest().0;
        }
        self.left = -x;
        self.hold();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(rows: u64) -> Place {
        let mut place = Place::default();
        place.set_table(rows, 1000.0);
        assert!(place.set_view([400.0, 110.0]));
        place
    }

    #[test]
    fn what_is_seen_and_how_it_moves() {
        let mut place = place(100);
        assert_eq!((place.seen(), place.page()), (0..5, 4));
        place.move_by(50.0, 11.0);
        assert_eq!((place.seen(), place.y(0), place.left()), (0..6, -11.0, 50.0));
        assert_eq!([0.0, 11.0, 200.0].map(|y| place.row_at(y)), [Some(0), Some(1), Some(9)]);
        place.move_by(9e9, 9e9);
        assert_eq!((place.seen(), place.left()), (95..100, 600.0));
        assert_eq!(place.row_at(1e9), Some(99));
        place.show_row(50);
        assert_eq!(place.seen(), 50..55);
        place.show_row(57);
        assert_eq!(place.seen(), 53..58);
        place.show_row(55);
        assert_eq!(place.seen(), 53..58);
        place.show_columns(100.0..200.0);
        assert_eq!(place.left(), 100.0);
        place.show_columns(480.0..520.0);
        assert_eq!(place.left(), 120.0);
        place.show_columns(0.0..5000.0);
        assert_eq!(place.left(), 0.0);
        // Fewer rows: no further than they go.
        place.set_table(3, 100.0);
        assert_eq!((place.seen(), place.y(0)), (0..3, 0.0));
        place.set_table(0, 0.0);
        assert_eq!((place.seen(), place.row_at(5.0)), (0..0, None));
    }

    #[test]
    fn a_billion_rows_stand_still_and_are_reached() {
        let mut place = place(1_000_000_000);
        place.move_by(0.0, 1e12);
        assert_eq!(place.seen(), 999_999_995..1_000_000_000);
        place.move_by(0.0, -22.0);
        assert_eq!((place.seen(), place.y(999_999_994)), (999_999_994..999_999_999, 0.0));
        place.move_by(0.0, -0.5);
        assert_eq!(place.y(999_999_994), 0.5);
        // Moved sideways by the bar, it stays at the row.
        let (_, [_, y]) = place.bar();
        let before = place.seen();
        place.set_bar([-30.0, y]);
        assert_eq!((place.seen(), place.left()), (before, 30.0));
        let ([_, height], _) = place.bar();
        place.set_bar([-30.0, -(height - 110.0)]);
        assert_eq!(place.seen(), 999_999_995..1_000_000_000);
        place.set_bar([0.0, 0.0]);
        assert_eq!(place.seen(), 0..5);
        place.set_bar([0.0, -(height - 110.0) / 2.0]);
        assert_eq!(place.seen().start / 1_000_000, 499);
    }

    #[test]
    fn a_small_table_is_its_bars_own_size() {
        let mut place = place(100);
        place.move_by(10.0, 44.0);
        assert_eq!(place.bar(), ([1000.0, 2200.0], [-10.0, -44.0]));
        place.set_bar([-20.0, -66.0]);
        assert_eq!((place.seen(), place.left()), (3..8, 20.0));
    }
}
