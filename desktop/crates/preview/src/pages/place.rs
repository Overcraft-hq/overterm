//! Where the pages are: one below the other, each in the middle, as large as
//! somebody wants them. In the interface's pixels, counted in 64 bits: a
//! thousand pages at their largest are higher than 32 can say.

use std::ops::Range;
use std::sync::Arc;

use overterm_pages::Page;

/// Between two pages, and around them all.
pub(crate) const GAP: f64 = 12.0;

/// Pixels a point at 100 %: 96 to the inch, as everywhere but on paper.
pub(crate) const ACTUAL: f64 = 96.0 / 72.0;
const LEAST: f64 = ACTUAL * 0.1;
const MOST: f64 = ACTUAL * 64.0;
/// A small page isn't made larger than this only to fill the view.
const FITTED: f64 = ACTUAL * 3.0;

/// As high as it all is for its scroll bar, whose pixels have 32 bits.
const BAR: f64 = 4_000_000.0;

/// What of a page stays seen when the view goes on by a page.
const KEPT: f64 = 40.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fit {
    Width,
    /// All of a page.
    Page,
    /// As it was set.
    No,
}

/// A point of a page, in points from its upper left corner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Spot {
    pub page: usize,
    pub x: f64,
    pub y: f64,
    /// So far above or below the page, in pixels: what is between two pages
    /// doesn't grow with them.
    off: f64,
}

/// Left, top, width and height.
pub(crate) type Area = [f64; 4];

#[derive(Debug, Clone)]
pub(crate) struct Place {
    pages: Arc<[Page]>,
    /// The heights of all pages before each, and of all.
    above: Arc<[f64]>,
    /// The widest and the highest page.
    most: [f64; 2],
    fit: Fit,
    scale: f64,
    left: f64,
    top: f64,
    view: [f64; 2],
}

impl Place {
    pub fn new(pages: Arc<[Page]>) -> Self {
        let mut place = Self {
            pages: Arc::new([]),
            above: Arc::new([]),
            most: [1.0; 2],
            fit: Fit::Width,
            scale: ACTUAL,
            left: 0.0,
            top: 0.0,
            view: [0.0; 2],
        };
        place.set_pages(pages);
        place
    }

    /// Other ones: what is seen stays where it is, as far as there is as much.
    pub fn set_pages(&mut self, pages: Arc<[Page]>) {
        let mut above = vec![0.0];
        let mut most = [1.0_f64; 2];
        for page in pages.iter() {
            let [width, height] = [page.width, page.height].map(f64::from);
            above.push(above.last().copied().unwrap_or_default() + height);
            most = [most[0].max(width), most[1].max(height)];
        }
        (self.pages, self.above, self.most) = (pages, above.into(), most);
        self.fitted();
        self.hold();
    }

    /// Whether that is another size than it was.
    pub fn set_view(&mut self, view: [f64; 2]) -> bool {
        let is_new = self.view != view;
        if is_new {
            let spot = self.spot([view[0] / 2.0, 0.0]);
            let was_empty = self.view[1] == 0.0;
            self.view = view;
            self.fitted();
            if !was_empty {
                self.put(spot, [view[0] / 2.0, 0.0]);
            }
            self.hold();
        }
        is_new
    }

    pub fn view(&self) -> [f64; 2] {
        self.view
    }

    pub fn scale(&self) -> f64 {
        self.scale
    }

    pub fn fit(&self) -> Fit {
        self.fit
    }

    /// "125 %".
    pub fn words(&self) -> String {
        format!("{} %", (self.scale / ACTUAL * 100.0).round())
    }

    fn fitted(&mut self) {
        let room = self.view.map(|side| (side - 2.0 * GAP).max(1.0));
        let width = room[0] / self.most[0];
        let scale = match self.fit {
            Fit::No => return,
            Fit::Width => width,
            Fit::Page => width.min(room[1] / self.most[1]),
        };
        self.scale = scale.clamp(LEAST, FITTED);
    }

    pub fn set_fit(&mut self, fit: Fit) {
        let spot = self.spot([self.view[0] / 2.0, 0.0]);
        self.fit = fit;
        self.fitted();
        self.put(spot, [self.view[0] / 2.0, 0.0]);
        self.hold();
    }

    /// What is `at` stays there.
    pub fn set_scale(&mut self, scale: f64, at: [f64; 2]) {
        let spot = self.spot(at);
        (self.fit, self.scale) = (Fit::No, scale.clamp(LEAST, MOST));
        self.put(spot, at);
        self.hold();
    }

    pub fn zoom(&mut self, factor: f64, at: [f64; 2]) {
        self.set_scale(self.scale * factor, at);
    }

    fn width(&self) -> f64 {
        self.most[0] * self.scale + 2.0 * GAP
    }

    fn height(&self) -> f64 {
        let all = self.above.last().copied().unwrap_or_default();
        all * self.scale + GAP * (self.pages.len() + 1) as f64
    }

    /// Of a page, below all of its beginning.
    fn start(&self, page: usize) -> f64 {
        self.above[page] * self.scale + GAP * (page + 1) as f64
    }

    /// Where a page is in the view.
    pub fn area(&self, page: usize) -> Area {
        let Page { width, height } = self.pages[page];
        let [width, height] = [width, height].map(|side| f64::from(side) * self.scale);
        let left = (self.width().max(self.view[0]) - width) / 2.0;
        [left - self.left, self.start(page) - self.top, width, height]
    }

    /// The pages any of which is seen.
    pub fn seen(&self) -> Range<usize> {
        self.within(self.top..self.top + self.view[1])
    }

    fn within(&self, range: Range<f64>) -> Range<usize> {
        let numbers = 0..self.pages.len();
        // Both rise with the pages.
        let count = |is_before: &dyn Fn(usize) -> bool| {
            let (mut low, mut high) = (numbers.start, numbers.end);
            while low < high {
                let middle = usize::midpoint(low, high);
                if is_before(middle) { low = middle + 1 } else { high = middle }
            }
            low
        };
        let end = |page: usize| self.start(page) + f64::from(self.pages[page].height) * self.scale;
        let first = count(&|page| end(page) <= range.start);
        let last = count(&|page| self.start(page) < range.end);
        first..last.max(first)
    }

    /// The page somebody reads: the one a little above the middle.
    pub fn current(&self) -> usize {
        let at = self.top + self.view[1] * 0.4;
        let below = self.within(at..f64::INFINITY).start;
        below.min(self.pages.len().saturating_sub(1))
    }

    /// The point of the nearest page there; beside a page it is out of it.
    pub fn spot(&self, [x, y]: [f64; 2]) -> Spot {
        let below = self.top + y;
        let page = self.within(below..f64::INFINITY).start.min(self.pages.len().saturating_sub(1));
        // Between two of them the nearer one.
        let page = match page.checked_sub(1) {
            Some(before) if self.start(page) - below > GAP / 2.0 => before,
            _ => page,
        };
        let [left, top, _, height] = self.area(page);
        let on = (y - top).clamp(0.0, height);
        Spot { page, x: (x - left) / self.scale, y: on / self.scale, off: y - top - on }
    }

    /// Moves it all so that the spot is there.
    fn put(&mut self, spot: Spot, [x, y]: [f64; 2]) {
        let [left, top, ..] = self.area(spot.page);
        self.left += left + spot.x * self.scale - x;
        self.top += top + spot.y * self.scale + spot.off - y;
    }

    fn furthest(&self) -> [f64; 2] {
        [self.width() - self.view[0], self.height() - self.view[1]].map(|side| side.max(0.0))
    }

    fn hold(&mut self) {
        // Before it is laid out there is nothing to be held to.
        if self.view[1] > 0.0 {
            let [left, top] = self.furthest();
            (self.left, self.top) = (self.left.clamp(0.0, left), self.top.clamp(0.0, top));
        }
    }

    pub fn move_by(&mut self, x: f64, y: f64) {
        self.left += x;
        self.top += y;
        self.hold();
    }

    /// By what is seen, less a little to go on from.
    pub fn turn(&mut self, by: f64) {
        self.move_by(0.0, by * (self.view[1] - KEPT).max(self.view[1] / 2.0));
    }

    /// The beginning of this page is the view's.
    pub fn go(&mut self, page: usize) {
        self.top = self.start(page.min(self.pages.len().saturating_sub(1))) - GAP;
        self.hold();
    }

    /// Moves it if this part of a page isn't seen: left, top, right and bottom
    /// in points.
    pub fn show(&mut self, page: usize, part: [f32; 4]) {
        let [left, top, ..] = self.area(page);
        let [x0, y0, x1, y1] = part.map(|side| f64::from(side) * self.scale);
        let [width, height] = self.view;
        if top + y0 < 0.0 || top + y1 > height {
            // Not at the edge: what is around it belongs to it.
            self.top += top + y0 - height / 3.0;
        }
        if left + x0 < 0.0 || left + x1 > width {
            self.left += left + (x0 - GAP).min((x0 + x1 - width) / 2.0);
        }
        self.hold();
    }

    /// As its scroll bar has it: how large it all is, and how far it is moved,
    /// which is never more than nothing.
    pub fn bar(&self) -> ([f32; 2], [f32; 2]) {
        let height = self.height().min(BAR);
        let [_, top] = self.furthest();
        let share = if top > 0.0 { self.top / top } else { 0.0 };
        let moved = share * (height - self.view[1]).max(0.0);
        ([self.width() as f32, height as f32], [-self.left as f32, -moved as f32])
    }

    pub fn set_bar(&mut self, [x, y]: [f32; 2]) {
        let ([_, height], [was_x, was_y]) = self.bar();
        // A bar that is moved sideways says the other way too, less exactly.
        if y != was_y || x == was_x {
            let way = f64::from(height) - self.view[1];
            let share = if way > 0.0 { -f64::from(y) / way } else { 0.0 };
            self.top = share * self.furthest()[1];
        }
        if x != was_x {
            self.left = -f64::from(x);
        }
        self.hold();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ten pages of 600 × 800 points.
    fn place() -> Place {
        let mut place = Place::new(vec![Page { width: 600.0, height: 800.0 }; 10].into());
        assert!(place.set_view([624.0, 400.0]) && !place.set_view([624.0, 400.0]));
        place
    }

    #[test]
    fn a_page_is_as_wide_as_the_view_and_stands_in_its_middle() {
        let mut place = place();
        assert_eq!((place.scale(), place.words()), (1.0, "75 %".into()));
        assert_eq!(
            (place.area(0), place.area(1)),
            ([12., 12., 600., 800.], [12., 824., 600., 800.])
        );
        assert_eq!((place.seen(), place.current()), (0..1, 0));
        place.set_view([1224.0, 400.0]);
        assert_eq!(place.area(0), [12., 12., 1200., 1600.]);
        place.set_fit(Fit::Page);
        assert_eq!((place.scale(), place.area(0)), (0.47, [471., 12., 282., 376.]));
        place.set_scale(ACTUAL, [0.0; 2]);
        assert_eq!((place.words(), place.fit()), ("100 %".into(), Fit::No));
        // Another width leaves it as large.
        place.set_view([624.0, 400.0]);
        assert_eq!(place.words(), "100 %");
        // Small ones aren't blown up.
        let mut small = Place::new(vec![Page { width: 16.0, height: 16.0 }].into());
        small.set_view([1000.0, 1000.0]);
        assert_eq!(small.words(), "300 %");
    }

    #[test]
    fn what_is_under_the_pointer_stays_there() {
        let mut place = place();
        place.go(5);
        place.move_by(0.0, 100.0);
        let at = [300.0, 200.0];
        let spot = place.spot(at);
        assert_eq!(spot, Spot { page: 5, x: 288.0, y: 288.0, off: 0.0 });
        for factor in [1.7, 2.0, 0.6, 1.1] {
            place.zoom(factor, at);
            let now = place.spot(at);
            assert!(now.page == 5 && (now.x - 288.0).abs() < 1e-6 && (now.y - 288.0).abs() < 1e-6);
        }
        // Fitted to another width the first line stays the first.
        place.set_fit(Fit::Width);
        let first = place.spot([312.0, 0.0]);
        place.set_view([300.0, 500.0]);
        let now = place.spot([150.0, 0.0]);
        assert!(now.page == first.page && (now.y - first.y).abs() < 1e-6, "{first:?} {now:?}");
    }

    #[test]
    fn pages_go_by() {
        let mut place = place();
        place.turn(1.0);
        assert_eq!(place.area(0)[1], 12.0 - 360.0);
        place.turn(1.0);
        assert_eq!((place.seen(), place.current()), (0..2, 1));
        place.go(7);
        assert_eq!((place.area(7)[1], place.current()), (12.0, 7));
        place.go(99);
        assert_eq!((place.seen(), place.current()), (9..10, 9));
        place.move_by(1e9, 1e9);
        assert_eq!(place.area(9), [12.0, -412.0, 600.0, 800.0]);
        place.move_by(-1e9, -1e9);
        assert_eq!(place.area(0), [12.0, 12.0, 600.0, 800.0]);
        // Between two pages.
        assert_eq!([813.0, 823.0].map(|y| place.spot([0.0, y]).page), [0, 1]);
    }

    #[test]
    fn a_part_of_a_page_is_brought_into_view() {
        let mut place = place();
        place.show(3, [100.0, 700.0, 200.0, 712.0]);
        assert_eq!(place.seen(), 3..5);
        let [left, top, ..] = place.area(3);
        assert!((top + 700.0 - 400.0 / 3.0).abs() < 1e-6 && left == 12.0);
        // It is seen, so nothing moves.
        let before = place.area(3);
        place.show(3, [100.0, 720.0, 200.0, 732.0]);
        assert_eq!(place.area(3), before);
        place.set_scale(10.0, [0.0; 2]);
        place.show(3, [500.0, 700.0, 510.0, 712.0]);
        let [left, ..] = place.area(3);
        assert!((0.0..624.0).contains(&(left + 5000.0)) && left + 5100.0 < 624.0);
    }

    #[test]
    fn a_long_document_is_scrolled_by_its_bar_to_its_ends() {
        let mut place = Place::new(vec![Page { width: 600.0, height: 800.0 }; 100_000].into());
        place.set_view([624.0, 400.0]);
        place.set_scale(80.0, [0.0; 2]);
        let ([_, height], _) = place.bar();
        place.set_bar([0.0, -(height - 400.0)]);
        assert_eq!(place.seen(), 99_999..100_000);
        let before = place.seen();
        let (_, [_, y]) = place.bar();
        place.set_bar([-100.0, y]);
        assert_eq!((place.seen(), place.bar().1[0]), (before, -100.0));
        place.set_bar([0.0, 0.0]);
        assert_eq!(place.seen(), 0..1);
    }

    #[test]
    fn other_pages_leave_the_place() {
        let mut place = place();
        place.go(8);
        place.set_pages(vec![Page { width: 600.0, height: 800.0 }; 12].into());
        assert_eq!(place.current(), 8);
        place.set_pages(vec![Page { width: 600.0, height: 800.0 }; 2].into());
        assert_eq!(place.current(), 1);
    }
}
