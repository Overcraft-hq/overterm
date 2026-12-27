//! How many tabs need the person, on the app's picture: in the Dock, and on each
//! window's button in the taskbar. Neither has to know the app by a name. Linux has no
//! such place that asks for none.

use gpui::{AnyWindowHandle, App};

/// What the app's picture says. Asked again with the same, it does nothing.
#[derive(Debug, Default)]
pub struct Badge {
    count: usize,
    windows: Vec<AnyWindowHandle>,
}

impl Badge {
    /// `count` tabs need the person, in any of `windows`.
    pub fn say(&mut self, count: usize, windows: Vec<AnyWindowHandle>, cx: &mut App) {
        // A window that came since has nothing on its button yet.
        let has_new = count > 0 && windows.iter().any(|it| !self.windows.contains(it));
        if count != self.count || has_new {
            system::say(count, &windows, cx);
        }
        (self.count, self.windows) = (count, windows);
    }
}

#[cfg(target_os = "macos")]
mod system {
    use gpui::{AnyWindowHandle, App};
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSApplication;
    use objc2_foundation::NSString;

    pub(super) fn say(count: usize, _: &[AnyWindowHandle], _: &mut App) {
        // In a test there is no Dock of ours, and none is asked for.
        let Some(main) = MainThreadMarker::new().filter(|_| !cfg!(test)) else { return };
        let label = (count > 0).then(|| NSString::from_str(&count.to_string()));
        NSApplication::sharedApplication(main).dockTile().setBadgeLabel(label.as_deref());
    }
}

#[cfg(windows)]
mod system;

#[cfg(not(any(target_os = "macos", windows)))]
mod system {
    use gpui::{AnyWindowHandle, App};

    pub(super) fn say(_: usize, _: &[AnyWindowHandle], _: &mut App) {}
}

/// The number as a picture for a button in the taskbar, which shows no text: a red
/// disc of [`SIDE`] by [`SIDE`] points, blue, green, red and opacity of each.
#[cfg(any(windows, test))]
fn picture(count: usize) -> Vec<u8> {
    const RED: [f32; 3] = [66.0, 54.0, 217.0];
    let half = SIDE as f32 / 2.0;
    let text = match count {
        0..=9 => vec![count],
        _ => vec![9, PLUS],
    };
    // One digit is drawn larger than two signs.
    let size = if text.len() == 1 { 3 } else { 2 };
    let width = text.len() * (WIDE + 1) * size - size;
    let (left, top) = ((SIDE - width) / 2, (SIDE - HIGH * size) / 2);
    let is_ink = |x: usize, y: usize| {
        let (Some(x), Some(y)) = (x.checked_sub(left), y.checked_sub(top)) else { return false };
        let (x, y) = (x / size, y / size);
        let sign = text.get(x / (WIDE + 1)).map(|it| SIGNS[*it]);
        let bit = x % (WIDE + 1);
        bit < WIDE && y < HIGH && sign.is_some_and(|it| it[y] >> (WIDE - 1 - bit) & 1 == 1)
    };
    let point = |at: usize| {
        let (x, y) = (at % SIDE, at / SIDE);
        let from = |it: usize| it as f32 + 0.5 - half;
        // Its edge is as soft as one point is wide.
        let cover = (half - from(x).hypot(from(y)) + 0.5).clamp(0.0, 1.0);
        let [blue, green, red] = if is_ink(x, y) { [255.0; 3] } else { RED };
        [blue, green, red, cover * 255.0].map(|it| it.round() as u8)
    };
    (0..SIDE * SIDE).flat_map(point).collect()
}

#[cfg(any(windows, test))]
const SIDE: usize = 32;
/// A sign's points across and down.
#[cfg(any(windows, test))]
const WIDE: usize = 5;
#[cfg(any(windows, test))]
const HIGH: usize = 7;
/// The place of `+` among the signs.
#[cfg(any(windows, test))]
const PLUS: usize = 10;

/// The digits and `+`, a row a number, its bits the points from the left.
#[cfg(any(windows, test))]
#[rustfmt::skip]
const SIGNS: [[u8; 7]; 11] = [
    [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
    [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
    [0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b01000, 0b11111],
    [0b11111, 0b00010, 0b00100, 0b00010, 0b00001, 0b10001, 0b01110],
    [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
    [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
    [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
    [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
    [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
    [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
    [0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000],
];

#[cfg(test)]
mod tests {
    use super::*;

    /// The picture as it is seen: ink, disc and nothing.
    fn drawn(count: usize) -> Vec<String> {
        let points: Vec<char> = picture(count)
            .chunks(4)
            .map(|it| match it {
                [_, _, _, 0..128] => ' ',
                [255, 255, 255, _] => '#',
                _ => '.',
            })
            .collect();
        points.chunks(SIDE).map(|it| it.iter().collect()).collect()
    }

    #[test]
    fn a_number_is_drawn_in_the_middle_of_a_disc() {
        let seven = drawn(7);
        let ink = |row: usize| seven[row].matches('#').count();
        assert_eq!((ink(4), ink(5), ink(25), ink(26)), (0, 15, 3, 0), "{seven:#?}");
        for count in 0..12 {
            let rows = drawn(count);
            assert_eq!((rows.len(), rows[0].len()), (SIDE, SIDE));
            // As much disc above the number as below it, and nothing beside it.
            let inked: Vec<_> = (0..SIDE).filter(|it| rows[*it].contains('#')).collect();
            assert!(
                inked[0].abs_diff(SIDE - 1 - inked[inked.len() - 1]) <= 4,
                "{count}: {rows:#?}"
            );
            assert!(rows.iter().all(|it| !it.starts_with('#') && !it.ends_with('#')));
        }
        // Each number has its own picture, up to nine; more is more.
        let all: std::collections::HashSet<_> = (1..=10).map(picture).collect();
        assert_eq!(all.len(), 10);
        assert_eq!(picture(10), picture(99));
    }
}
