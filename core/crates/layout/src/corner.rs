//! Where a notice lies over what the window shows: near the upper right corner,
//! and over nothing that somebody types into.

use crate::splits::Rect;

/// Between it and an edge, or what it stays clear of.
const APART: f32 = 12.0;

fn meet(one: &Rect, other: &Rect) -> bool {
    one.x < other.x + other.width
        && other.x < one.x + one.width
        && one.y < other.y + other.height
        && other.y < one.y + one.height
}

/// Its place in `area`, as high as it can be below `under`, which is a pane's
/// bar. `typed` is where text is being written. It stays where it lies already
/// (`held`) as long as that is clear: a notice that jumps can't be pressed.
pub fn corner(
    area: Rect,
    under: f32,
    [width, height]: [f32; 2],
    typed: &[Rect],
    held: Option<Rect>,
) -> Rect {
    let width = width.min(area.width - 2.0 * APART).max(0.0);
    let x = area.x + area.width - APART - width;
    let at = |y: f32| Rect { x, y, width, height };
    let top = at(area.y + under + APART);
    let ends = area.y + area.height - APART;
    let is_clear = |it: &Rect| {
        let whole = it.y >= top.y && it.y + height <= ends;
        whole && !typed.iter().any(|typed| meet(it, typed))
    };
    if let Some(held) = held.map(|it| at(it.y)).filter(is_clear) {
        return held;
    }
    let mut below: Vec<Rect> = typed.iter().map(|it| at(it.y + it.height + APART)).collect();
    below.sort_by(|a, b| a.y.total_cmp(&b.y));
    // Nowhere: in the corner, where it is looked for.
    std::iter::once(top).chain(below).find(is_clear).unwrap_or(top)
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect { x: 200.0, y: 60.0, width: 800.0, height: 500.0 };
    const SIZE: [f32; 2] = [340.0, 90.0];

    fn line(y: f32) -> Rect {
        Rect { x: 200.0, y, width: 800.0, height: 20.0 }
    }

    fn y(typed: &[Rect], held: Option<Rect>) -> f32 {
        corner(AREA, 38.0, SIZE, typed, held).y
    }

    #[test]
    fn it_is_in_the_corner_unless_someone_types_there() {
        let at = corner(AREA, 38.0, SIZE, &[line(500.0)], None);
        assert_eq!(at, Rect { x: 648.0, y: 110.0, width: 340.0, height: 90.0 });
        // At the first line of an empty screen, and with a find bar over it.
        assert_eq!(y(&[line(100.0)], None), 132.0);
        let bar = Rect { x: 700.0, y: 106.0, width: 288.0, height: 30.0 };
        assert_eq!(y(&[bar, line(540.0)], None), 148.0);
        assert_eq!(y(&[line(160.0), bar], None), 192.0);
        // A field at the left is not in its way.
        assert_eq!(y(&[Rect { width: 300.0, ..line(110.0) }], None), 110.0);
    }

    #[test]
    fn it_doesnt_jump() {
        let first = corner(AREA, 38.0, SIZE, &[line(100.0)], None);
        // The line went on down, and the corner is free.
        assert_eq!(y(&[line(300.0)], Some(first)), first.y);
        // Until the line comes to it.
        assert_eq!(y(&[line(140.0)], Some(first)), 172.0);
        // The window is lower by now.
        let low = Rect { y: 470.0, ..first };
        let small = Rect { height: 300.0, ..AREA };
        assert_eq!(corner(small, 38.0, SIZE, &[], Some(low)).y, 110.0);
    }

    #[test]
    fn a_window_with_no_room() {
        let narrow = Rect { width: 200.0, ..AREA };
        assert_eq!(corner(narrow, 38.0, SIZE, &[], None).width, 176.0);
        let low = Rect { height: 150.0, ..AREA };
        assert_eq!(corner(low, 38.0, SIZE, &[line(110.0)], None).y, 110.0);
    }
}
