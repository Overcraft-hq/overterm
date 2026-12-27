//! Where a window is, and where it may be when it is opened again: the screens
//! may be other ones by then.

use serde::{Deserialize, Serialize};

use crate::splits::Rect;

/// The strip across a window's top, by which it is taken hold of.
const STRIP: f32 = 38.0;
/// As much of it as a person needs to do so.
const HOLD: f32 = 120.0;
/// From one window to the one opened from it.
const STEP: f32 = 28.0;

/// A window's place on its screen, measured from that screen's upper left
/// corner: which corner that is of all of them says nothing the next time.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct WindowPlace {
    /// The system's lasting name for the screen, where it has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub screen: Option<String>,
    pub x: f32,
    pub y: f32,
    /// Of the window as it is when it fills nothing.
    pub width: f32,
    pub height: f32,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub is_maximized: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub is_full_screen: bool,
}

/// A screen that is there.
#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    pub name: Option<String>,
    /// What of it windows have, from its upper left corner: not a dock's or a
    /// bar's part.
    pub usable: Rect,
}

fn shows(usable: &Rect, window: &Rect) -> bool {
    let along = (window.x + window.width).min(usable.x + usable.width) - window.x.max(usable.x);
    let top = usable.y..=usable.y + usable.height - STRIP;
    along >= HOLD.min(window.width) && top.contains(&window.y)
}

/// As near to where it is as all of it can be seen.
fn fitted(usable: &Rect, window: Rect) -> Rect {
    let (width, height) = (window.width.min(usable.width), window.height.min(usable.height));
    let x = window.x.min(usable.x + usable.width - width).max(usable.x);
    let y = window.y.min(usable.y + usable.height - height).max(usable.y);
    Rect { x, y, width, height }
}

impl WindowPlace {
    fn rect(&self) -> Rect {
        Rect { x: self.x, y: self.y, width: self.width, height: self.height }
    }

    /// Whether it says anything: a file may have been written by anybody.
    fn is_one(&self, [least_width, least_height]: [f32; 2]) -> bool {
        let all = [self.x, self.y, self.width, self.height];
        all.iter().all(|it| it.is_finite())
            && self.width >= least_width
            && self.height >= least_height
    }

    /// The screen to open the window on and its place there: as it was where
    /// that screen is there and the window can still be taken hold of on it,
    /// else wherever all of it is seen, on the first when its own is gone.
    pub fn on(&self, screens: &[Screen], least: [f32; 2]) -> Option<(usize, Rect)> {
        if !self.is_one(least) {
            return None;
        }
        let is_its = |it: &Screen| it.name.is_some() && it.name == self.screen;
        let own = screens.iter().position(is_its);
        let at = own.unwrap_or(0);
        let usable = &screens.get(at)?.usable;
        let window = self.rect();
        let is_smaller = window.width <= usable.width && window.height <= usable.height;
        let as_it_was = own.is_some() && is_smaller && shows(usable, &window);
        Some((at, if as_it_was { window } else { fitted(usable, window) }))
    }

    /// One opened from it: as large, a little to the right and down. From the
    /// screen's upper left corner again where that would reach beyond it.
    pub fn beside(&self, screens: &[Screen], least: [f32; 2]) -> Option<(usize, Rect)> {
        let (at, from) = self.on(screens, least)?;
        let usable = &screens.get(at)?.usable;
        let next = Rect { x: from.x + STEP, y: from.y + STEP, ..from };
        let begin = Rect { x: usable.x, y: usable.y, ..fitted(usable, from) };
        Some((at, if fitted(usable, next) == next { next } else { begin }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEAST: [f32; 2] = [480.0, 300.0];

    const fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
        Rect { x, y, width, height }
    }

    fn screen(name: &str, width: f32, height: f32) -> Screen {
        // A bar at the top, and a dock at the foot.
        let usable = rect(0.0, 25.0, width, height - 25.0 - 70.0);
        Screen { name: Some(name.into()), usable }
    }

    fn place(screen: &str, at: Rect) -> WindowPlace {
        let Rect { x, y, width, height } = at;
        WindowPlace { screen: Some(screen.into()), x, y, width, height, ..Default::default() }
    }

    #[test]
    fn it_is_where_it_was() {
        let screens = [screen("laptop", 1512.0, 982.0), screen("desk", 2560.0, 1440.0)];
        for at in [
            rect(100.0, 60.0, 1200.0, 800.0),
            // Partly beyond the right edge, the left one, and the foot, as the
            // person left it.
            rect(2300.0, 60.0, 1200.0, 800.0),
            rect(-900.0, 60.0, 1200.0, 800.0),
            rect(100.0, 1300.0, 1200.0, 800.0),
        ] {
            assert_eq!(place("desk", at).on(&screens, LEAST), Some((1, at)));
        }
    }

    #[test]
    fn what_can_t_be_taken_hold_of_is_seen_whole() {
        let screens = [screen("desk", 2560.0, 1440.0)];
        let at = |x, y| place("desk", rect(x, y, 1200.0, 800.0)).on(&screens, LEAST).unwrap().1;
        assert_eq!(at(2500.0, 60.0), rect(1360.0, 60.0, 1200.0, 800.0));
        assert_eq!(at(-1150.0, 60.0), rect(0.0, 60.0, 1200.0, 800.0));
        assert_eq!(at(100.0, 1360.0), rect(100.0, 570.0, 1200.0, 800.0));
        // Under the bar.
        assert_eq!(at(100.0, 0.0), rect(100.0, 25.0, 1200.0, 800.0));
    }

    #[test]
    fn its_screen_is_gone_or_smaller() {
        let laptop = [screen("laptop", 1512.0, 982.0)];
        let was = place("desk", rect(1300.0, 500.0, 1200.0, 800.0));
        assert_eq!(was.on(&laptop, LEAST), Some((0, rect(312.0, 112.0, 1200.0, 800.0))));
        let was = place("desk", rect(0.0, 25.0, 2560.0, 1345.0));
        assert_eq!(was.on(&laptop, LEAST), Some((0, rect(0.0, 25.0, 1512.0, 887.0))));
        // The same one, turned down.
        let was = place("laptop", rect(10.0, 30.0, 1800.0, 1000.0));
        assert_eq!(was.on(&laptop, LEAST), Some((0, rect(0.0, 25.0, 1512.0, 887.0))));
        // One without a name is nobody's own.
        let nameless = Screen { name: None, ..screen("", 1512.0, 982.0) };
        let was = WindowPlace { screen: None, ..place("", rect(1400.0, 60.0, 700.0, 500.0)) };
        let there = rect(812.0, 60.0, 700.0, 500.0);
        assert_eq!(was.on(&[nameless], LEAST), Some((0, there)));
        assert_eq!(was.on(&[], LEAST), None);
    }

    #[test]
    fn what_is_no_place_is_none() {
        let screens = [screen("desk", 2560.0, 1440.0)];
        assert_eq!(WindowPlace::default().on(&screens, LEAST), None);
        for at in [
            rect(0.0, 30.0, 100.0, 800.0),
            rect(f32::NAN, 30.0, 1200.0, 800.0),
            rect(0.0, f32::INFINITY, 1200.0, 800.0),
        ] {
            assert_eq!(place("desk", at).on(&screens, LEAST), None);
        }
    }

    #[test]
    fn windows_opened_from_each_other_never_hide_one_another() {
        let screens = [screen("laptop", 1512.0, 982.0)];
        let mut at = place("laptop", rect(156.0, 60.0, 1200.0, 800.0));
        let mut seen = vec![at.rect()];
        for _ in 0..6 {
            let (_, next) = at.beside(&screens, LEAST).unwrap();
            assert_eq!(fitted(&screens[0].usable, next), next);
            assert_ne!(Some(&next), seen.last());
            seen.push(next);
            at = place("laptop", next);
        }
        assert_eq!(seen[1], rect(184.0, 88.0, 1200.0, 800.0));
        assert_eq!(seen[2], rect(0.0, 25.0, 1200.0, 800.0));
        // From one that fills the screen there is no going on.
        let full = place("laptop", rect(0.0, 25.0, 1512.0, 887.0));
        assert_eq!(full.beside(&screens, LEAST), Some((0, full.rect())));
    }
}
