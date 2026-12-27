//! Where a click in the pane lands on the device, how the device sits in the
//! pane (Swift's `SimulatorDisplayView.ratio` and `layout`), the wheel as a
//! finger, and which CoreSimulator still takes the legacy input
//! (`SimulatorHost.suppressesLegacyInput`).

use std::cmp::Ordering;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Size {
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    pub fn max_x(&self) -> f64 {
        self.x + self.width
    }

    pub fn max_y(&self) -> f64 {
        self.y + self.height
    }

    fn mid_x(&self) -> f64 {
        self.x + self.width / 2.0
    }

    fn mid_y(&self) -> f64 {
        self.y + self.height / 2.0
    }

    /// `insetBy(dx:dy:)`, the same on both axes.
    pub fn inset(&self, by: f64) -> Rect {
        Rect {
            x: self.x + by,
            y: self.y + by,
            width: self.width - 2.0 * by,
            height: self.height - 2.0 * by,
        }
    }

    /// `point` held inside, edges included.
    pub fn clamp(&self, point: Point) -> Point {
        Point { x: point.x.clamp(self.x, self.max_x()), y: point.y.clamp(self.y, self.max_y()) }
    }
}

/// Where `point` in the pane lands on the device: a ratio from the device's
/// top left, or none for a click beside the picture. `flipped`: the pane
/// counts down from its top, else up from its bottom (AppKit's way).
pub fn ratio(point: Point, picture: Rect, flipped: bool) -> Option<Point> {
    // Inclusive of the far edges: the right-hand and top rows of pixels
    // are the device's too.
    if picture.width <= 0.0
        || picture.height <= 0.0
        || point.x < picture.x
        || point.x > picture.max_x()
        || point.y < picture.y
        || point.y > picture.max_y()
    {
        return None;
    }
    let x = (point.x - picture.x) / picture.width;
    let y = (point.y - picture.y) / picture.height;
    Some(Point { x, y: if flipped { y } else { 1.0 - y } })
}

/// Where a finger lifted outside the picture lifted: the last point inside
/// it, so a swipe off the edge ends rather than sticking.
pub fn lifted(point: Point, picture: Rect, flipped: bool) -> Point {
    ratio(picture.clamp(point), picture, flipped).unwrap_or(Point { x: 0.5, y: 0.5 })
}

/// The wheel as a finger: iOS has no scroll, so a scroll is a swipe that
/// follows the wheel. `delta` is the wheel's, in points of the pane (down
/// positive, as AppKit's `scrollingDelta`), and the device's screen is the
/// picture; the finger stays on the screen.
pub fn scrolled(finger: Point, delta: Point, picture: Size) -> Point {
    let x = finger.x + delta.x / picture.width.max(1.0);
    let y = finger.y - delta.y / picture.height.max(1.0);
    Point { x: x.clamp(0.0, 1.0), y: y.clamp(0.0, 1.0) }
}

/// How the device sits in the pane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    /// The device's screen, centred with its own proportions.
    pub screen: Rect,
    /// The body around it.
    pub body: Rect,
    /// How round the screen's corners are.
    pub radius: f64,
}

/// The device's thickness around its screen, in points.
pub const THICKNESS: f64 = 10.0;

/// Where a screen of `natural` pixels sits in `bounds`. The corners are the
/// device's own: a phone's famously round, an iPad's barely, and the
/// proportions say which this is without a table of models.
pub fn layout(natural: Size, bounds: Rect, thickness: f64) -> Option<Layout> {
    if natural.width <= 0.0
        || natural.height <= 0.0
        || bounds.width <= thickness * 3.0
        || bounds.height <= thickness * 3.0
    {
        return None;
    }
    let room = bounds.inset(thickness + 2.0);
    let scale = (room.width / natural.width).min(room.height / natural.height);
    let size =
        Size { width: (natural.width * scale).round(), height: (natural.height * scale).round() };
    let screen = Rect {
        x: (bounds.mid_x() - size.width / 2.0).round(),
        y: (bounds.mid_y() - size.height / 2.0).round(),
        width: size.width,
        height: size.height,
    };
    let tall = natural.height / natural.width;
    let fraction = if !(0.55..=1.8).contains(&tall) { 0.135 } else { 0.045 };
    Some(Layout { screen, body: screen.inset(-thickness), radius: (size.width * fraction).round() })
}

/// The longest side, in pixels, that a polled frame is cut down to: the
/// pane's, at its scale, never under 320.
pub fn frame_pixels(pane: Size, scale: f64) -> u32 {
    let pixels = (pane.width.max(pane.height) * scale) as u32;
    pixels.max(320)
}

/// From CoreSimulator 1155.4 (Xcode 27) the guest drops the legacy (Indigo)
/// input for the whole boot: the bytes arrive and nothing happens, so the
/// pane says so rather than let a person tap at a picture. A numeric
/// comparison: 1155.10 is newer than 1155.4. None loaded: nothing to say.
pub fn suppresses_legacy_input(version: Option<&str>) -> bool {
    version.is_some_and(|version| numeric_compare(version, "1155.4") != Ordering::Less)
}

/// `compare(_:options: .numeric)`: runs of digits compared as numbers, the
/// rest character by character.
fn numeric_compare(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let run = |it: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut digits = String::new();
                    while let Some(c) = it.peek().copied().filter(char::is_ascii_digit) {
                        digits.push(c);
                        it.next();
                    }
                    digits
                };
                let (x, y) = (run(&mut a), run(&mut b));
                let (x, y) = (x.trim_start_matches('0'), y.trim_start_matches('0'));
                let order = x.len().cmp(&y.len()).then_with(|| x.cmp(y));
                if order != Ordering::Equal {
                    return order;
                }
            }
            (Some(x), Some(y)) => {
                if x != y {
                    return x.cmp(&y);
                }
                a.next();
                b.next();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wheel_moves_the_finger_on_the_screen() {
        let picture = Size { width: 200.0, height: 400.0 };
        let moved = scrolled(Point { x: 0.5, y: 0.5 }, Point { x: 20.0, y: 40.0 }, picture);
        assert_eq!(moved, Point { x: 0.6, y: 0.4 });
        let held = scrolled(Point { x: 0.99, y: 0.01 }, Point { x: 50.0, y: 50.0 }, picture);
        assert_eq!(held, Point { x: 1.0, y: 0.0 }, "never off the screen");
    }

    #[test]
    fn a_finger_lifted_outside_lifts_at_the_edge() {
        let picture = Rect { x: 50.0, y: 20.0, width: 200.0, height: 400.0 };
        assert_eq!(lifted(Point { x: 400.0, y: 220.0 }, picture, false), Point { x: 1.0, y: 0.5 });
        assert_eq!(
            lifted(Point { x: 1.0, y: 1.0 }, Rect::default(), false),
            Point { x: 0.5, y: 0.5 }
        );
    }

    #[test]
    fn a_frame_is_the_panes_size_in_pixels() {
        assert_eq!(frame_pixels(Size { width: 400.0, height: 900.5 }, 2.0), 1801);
        assert_eq!(frame_pixels(Size { width: 10.0, height: 10.0 }, 2.0), 320);
    }
}
