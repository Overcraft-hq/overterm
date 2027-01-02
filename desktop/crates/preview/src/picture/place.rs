//! Where a picture lies in its view: whole at first, and never larger than it
//! is; then as somebody moves and zooms it.

/// Left free around a fitted one, in the interface's pixels.
const MARGIN: f64 = 12.0;

/// A pixel of the picture is at most so many of the interface's.
const LARGEST: f64 = 64.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    /// The picture's, in its own pixels.
    size: [f64; 2],
    /// The view's.
    view: [f64; 2],
    /// Pixels of the interface for each of the picture's; none while it is
    /// fitted, whatever the view's size.
    scale: Option<f64>,
    /// What of the picture is in the middle of the view.
    center: [f64; 2],
}

impl Place {
    pub fn new(size: (u32, u32)) -> Self {
        let size = [f64::from(size.0.max(1)), f64::from(size.1.max(1))];
        Self { size, view: [1.0; 2], scale: None, center: size.map(|side| side / 2.0) }
    }

    /// The file was written again. One of the same size stays where it is.
    pub fn set_size(&mut self, size: (u32, u32)) {
        let new = Self::new(size);
        if new.size != self.size {
            *self = Self { view: self.view, ..new };
        }
    }

    pub fn set_view(&mut self, view: [f64; 2]) {
        self.view = view.map(|side| side.max(1.0));
        self.settle();
    }

    fn fitted(&self) -> f64 {
        let side = |axis: usize| (self.view[axis] - 2.0 * MARGIN).max(1.0) / self.size[axis];
        side(0).min(side(1)).min(1.0)
    }

    pub fn scale(&self) -> f64 {
        self.scale.unwrap_or_else(|| self.fitted())
    }

    pub fn is_fitted(&self) -> bool {
        self.scale.is_none()
    }

    pub fn fit(&mut self) {
        self.scale = None;
        self.settle();
    }

    /// A pixel of the picture is one of the interface's.
    pub fn actual_size(&mut self) {
        self.scale = Some(1.0);
        self.settle();
    }

    /// What is at `at`, from the view's upper left corner, stays there.
    pub fn zoom(&mut self, factor: f64, at: [f64; 2]) {
        if !(factor.is_finite() && factor > 0.0) {
            return;
        }
        let before = self.scale();
        let least = (self.fitted() * 0.1).min(0.1);
        let scale = (before * factor).clamp(least, LARGEST);
        for axis in 0..2 {
            let off = at[axis] - self.view[axis] / 2.0;
            self.center[axis] += off / before - off / scale;
        }
        self.scale = Some(scale);
        self.settle();
    }

    pub fn pan(&mut self, by: [f64; 2]) {
        let scale = self.scale();
        for axis in 0..2 {
            if by[axis].is_finite() {
                self.center[axis] -= by[axis] / scale;
            }
        }
        self.settle();
    }

    /// In the middle where all of it shows, and no emptiness beside it where
    /// it doesn't.
    fn settle(&mut self) {
        let scale = self.scale();
        for axis in 0..2 {
            let half = self.view[axis] / 2.0 / scale;
            let size = self.size[axis];
            self.center[axis] = if size <= half * 2.0 {
                size / 2.0
            } else {
                self.center[axis].clamp(half, size - half)
            };
        }
    }

    /// Its upper left corner, from the view's.
    pub fn corner(&self) -> [f64; 2] {
        let scale = self.scale();
        [0, 1].map(|axis| self.view[axis] / 2.0 - self.center[axis] * scale)
    }

    pub fn size(&self) -> [f64; 2] {
        self.size
    }

    /// For a person: "43%".
    pub fn words(&self) -> String {
        let percent = self.scale() * 100.0;
        if percent < 10.0 { format!("{percent:.1}%") } else { format!("{percent:.0}%") }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: [f64; 2], b: [f64; 2]) {
        assert!((a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9, "{a:?} is not {b:?}");
    }

    #[test]
    fn a_large_one_is_fitted_and_a_small_one_is_as_it_is() {
        let mut place = Place::new((2000, 1000));
        place.set_view([824.0, 624.0]);
        assert_eq!(place.scale(), 0.4);
        near(place.corner(), [12.0, 112.0]);
        assert_eq!(place.words(), "40%");
        // It follows the view for as long as nobody touched it.
        place.set_view([424.0, 624.0]);
        assert_eq!(place.scale(), 0.2);

        let mut icon = Place::new((16, 16));
        icon.set_view([824.0, 624.0]);
        assert_eq!(icon.scale(), 1.0);
        near(icon.corner(), [404.0, 304.0]);
    }

    #[test]
    fn what_is_under_the_pointer_stays_there() {
        let mut place = Place::new((2000, 1000));
        place.set_view([800.0, 600.0]);
        place.actual_size();
        let at = [200.0, 150.0];
        let under = |place: &Place| {
            let corner = place.corner();
            [0, 1].map(|axis| (at[axis] - corner[axis]) / place.scale())
        };
        let before = under(&place);
        place.zoom(3.0, at);
        assert_eq!(place.scale(), 3.0);
        near(under(&place), before);
        place.zoom(0.5, at);
        near(under(&place), before);
        assert!(!place.is_fitted());
        place.fit();
        assert!(place.is_fitted());
    }

    #[test]
    fn it_can_neither_be_lost_nor_grow_without_end() {
        let mut place = Place::new((2000, 1000));
        place.set_view([800.0, 600.0]);
        place.actual_size();
        place.pan([5000.0, 5000.0]);
        near(place.corner(), [0.0, 0.0]);
        place.pan([-9000.0, -9000.0]);
        near(place.corner(), [-1200.0, -400.0]);
        for _ in 0..100 {
            place.zoom(3.0, [400.0, 300.0]);
        }
        assert_eq!(place.scale(), LARGEST);
        for _ in 0..100 {
            place.zoom(0.3, [0.0, 0.0]);
        }
        assert!(place.scale() > 0.03);
        // Small, it is in the middle whatever was said.
        place.pan([90.0, 0.0]);
        let corner = place.corner();
        assert!((corner[0] * 2.0 + 2000.0 * place.scale() - 800.0).abs() < 1e-9);
        place.zoom(f64::NAN, [0.0; 2]);
        assert!(place.scale().is_finite());
    }

    #[test]
    fn written_again_in_the_same_size_it_stays() {
        let mut place = Place::new((100, 100));
        place.set_view([50.0, 50.0]);
        place.zoom(4.0, [0.0; 2]);
        let before = place;
        place.set_size((100, 100));
        assert_eq!(place, before);
        place.set_size((100, 101));
        assert!(place.is_fitted());
    }
}
