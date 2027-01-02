//! Characters drawn by us instead of the font, so that they join from cell to
//! cell: box drawing, blocks, braille, sextants and Powerline's separators.
//! Everything is in pixels of the screen, from the cell's top left corner.

/// A piece of a character.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Rect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        /// How much of the colour, for the shades.
        alpha: f32,
    },
    /// Closed and filled.
    Polygon(Vec<(f32, f32)>),
}

/// Whether we draw it.
pub fn is_sprite(char: char) -> bool {
    matches!(char,
        '\u{2500}'..='\u{259f}'
        | '\u{2800}'..='\u{28ff}'
        | '\u{e0b0}'..='\u{e0bf}'
        | '\u{1fb00}'..='\u{1fb3b}')
}

/// The pieces of `char` in a cell `w` by `h` whose light line is `line` thick;
/// none for a character that is the font's.
pub fn sprite(char: char, w: f32, h: f32, line: f32) -> Vec<Shape> {
    let cell = Cell { w, h, line };
    let mut shapes = match char {
        '\u{2500}'..='\u{257f}' => cell.lines(char),
        '\u{2580}'..='\u{259f}' => cell.block(char),
        '\u{2800}'..='\u{28ff}' => cell.braille(char as u32 - 0x2800),
        '\u{e0b0}'..='\u{e0bf}' => cell.powerline(char),
        '\u{1fb00}'..='\u{1fb3b}' => cell.sextant(char as u32 - 0x1fb00),
        _ => Vec::new(),
    };
    // In a cell of a pixel, half of one may be none.
    shapes.retain(|shape| !matches!(shape, Shape::Rect { w, h, .. } if *w <= 0.0 || *h <= 0.0));
    shapes
}

/// What each of U+2500 to U+257F has going up, right, down and left of the
/// middle: 0 nothing, 1 a light line, 2 a heavy one, 3 a double one. The
/// dashed, round and slanted ones are zeros here.
const ARMS: &[u8; 128 * 4] = b"\
0101020210102020000000000000000000000000000000000110021001200220\
0011001200210022110012002100220010011002200120021110121021101120\
2120221012202220101110122011102120212012102220220111011202110212\
0121012202210222110111021201120221012102220122021111111212111212\
2111112121212112221111221221221212222122222122220000000000000000\
0303303003100130033000130031003313003100330010033001300313103130\
3330101330313033031301310333130331013303131331313333000000000000\
0000000000000000000110000100001000022000020000200201102001022010";

struct Cell {
    w: f32,
    h: f32,
    line: f32,
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Shape {
    Shape::Rect { x, y, w, h, alpha: 1.0 }
}

impl Cell {
    fn lines(&self, char: char) -> Vec<Shape> {
        let heavy = self.line * 2.0;
        match char {
            '┄' => self.dashes(3, self.line, true),
            '┅' => self.dashes(3, heavy, true),
            '┆' => self.dashes(3, self.line, false),
            '┇' => self.dashes(3, heavy, false),
            '┈' => self.dashes(4, self.line, true),
            '┉' => self.dashes(4, heavy, true),
            '┊' => self.dashes(4, self.line, false),
            '┋' => self.dashes(4, heavy, false),
            '╌' => self.dashes(2, self.line, true),
            '╍' => self.dashes(2, heavy, true),
            '╎' => self.dashes(2, self.line, false),
            '╏' => self.dashes(2, heavy, false),
            '╭' => self.round(1.0, 1.0),
            '╮' => self.round(-1.0, 1.0),
            '╯' => self.round(-1.0, -1.0),
            '╰' => self.round(1.0, -1.0),
            '╱' => vec![self.slant(false)],
            '╲' => vec![self.slant(true)],
            '╳' => vec![self.slant(false), self.slant(true)],
            _ => {
                let at = (char as usize - 0x2500) * 4;
                let arm = |side: usize| ARMS[at + side] - b'0';
                self.arms([arm(0), arm(1), arm(2), arm(3)])
            }
        }
    }

    /// Where a line `thick` wide begins, in the middle of `size`.
    fn middle(size: f32, thick: f32) -> f32 {
        ((size - thick) / 2.0).floor()
    }

    fn arms(&self, arms: [u8; 4]) -> Vec<Shape> {
        let mut shapes = Vec::new();
        // Left before right, for a rule across cells to be put together as one.
        for side in [3, 1, 0, 2] {
            let arm = arms[side];
            if arm == 0 {
                continue;
            }
            // Of the line it crosses: before is above or left of it.
            let across = side % 2 == 1;
            let (length, breadth) = if across { (self.w, self.h) } else { (self.h, self.w) };
            let (before, after) = if across { (arms[0], arms[2]) } else { (arms[3], arms[1]) };
            let opposite = arms[(side + 2) % 4];
            // Right and down go towards the cell's end.
            let onwards = side == 1 || side == 2;
            let mut line = |start: f32, at: f32, thick: f32| {
                let (from, to) = if onwards { (start, length) } else { (0.0, start) };
                if to > from {
                    shapes.push(if across {
                        rect(from, at, to - from, thick)
                    } else {
                        rect(at, from, thick, to - from)
                    });
                }
            };
            let centre = Self::middle(length, self.line);
            // A place `rails` lines off the middle line, by its far edge.
            let past = |rails: f32| {
                let edge = if onwards { rails } else { -rails };
                centre + edge * self.line + if onwards { 0.0 } else { self.line }
            };
            let (near, far) = (past(1.0), past(-1.0));
            if arm == 3 {
                let at = Self::middle(breadth, self.line);
                for (beside, other, at) in
                    [(before, after, at - self.line), (after, before, at + self.line)]
                {
                    let start = if beside == 3 {
                        near
                    } else if beside == 0 && opposite == 0 && other == 3 {
                        far
                    } else {
                        past(0.0)
                    };
                    line(start, at, self.line);
                }
            } else {
                let thick = self.line * f32::from(arm);
                let start = match (before, after) {
                    (3, 3) if opposite == 0 => near,
                    (3, _) | (_, 3) if opposite == 0 => far,
                    _ => {
                        // Over the crossing line, so that the corner is full.
                        let crossing = if before.max(after) == 2 { 2.0 } else { 1.0 };
                        let edge = Self::middle(length, self.line * crossing);
                        if onwards { edge } else { edge + self.line * crossing }
                    }
                };
                line(start, Self::middle(breadth, thick), thick);
            }
        }
        shapes
    }

    fn dashes(&self, count: usize, thick: f32, across: bool) -> Vec<Shape> {
        let (length, breadth) = if across { (self.w, self.h) } else { (self.h, self.w) };
        let at = Self::middle(breadth, thick);
        let step = length / count as f32;
        let gap = (step / 3.0).max(self.line).round();
        (0..count)
            .map(|index| {
                let from = (index as f32 * step + gap / 2.0).floor();
                let to = ((index + 1) as f32 * step - gap / 2.0).floor().max(from + 1.0);
                if across {
                    rect(from, at, to - from, thick)
                } else {
                    rect(at, from, thick, to - from)
                }
            })
            .collect()
    }

    /// A quarter of a circle between two arms: `right` and `down` are 1 or -1.
    fn round(&self, right: f32, down: f32) -> Vec<Shape> {
        let half = self.line / 2.0;
        let x = Self::middle(self.w, self.line) + half;
        let y = Self::middle(self.h, self.line) + half;
        let radius = (self.w.min(self.h) / 2.0).max(self.line).floor();
        let (cx, cy) = (x + right * radius, y + down * radius);
        let mut arc = Vec::with_capacity(2 * (STEPS + 1));
        for (radius, back) in [(radius + half, false), (radius - half, true)] {
            for step in 0..=STEPS {
                let step = if back { STEPS - step } else { step };
                let angle = step as f32 / STEPS as f32 * std::f32::consts::FRAC_PI_2;
                arc.push((cx - right * radius * angle.cos(), cy - down * radius * angle.sin()));
            }
        }
        let mut shapes = vec![Shape::Polygon(arc)];
        // What is left of the arms, to the cell's edges.
        let (from, to) = if right > 0.0 { (cx, self.w) } else { (0.0, cx) };
        if to > from {
            shapes.push(rect(from, y - half, to - from, self.line));
        }
        let (from, to) = if down > 0.0 { (cy, self.h) } else { (0.0, cy) };
        if to > from {
            shapes.push(rect(x - half, from, self.line, to - from));
        }
        shapes
    }

    /// From corner to corner; `falls` is ╲.
    fn slant(&self, falls: bool) -> Shape {
        // Half the line's width, measured along the cell's top.
        let across = self.line * (self.w.hypot(self.h) / self.h) / 2.0;
        let (top, bottom) = if falls { (0.0, self.w) } else { (self.w, 0.0) };
        Shape::Polygon(vec![
            (top - across, 0.0),
            (top + across, 0.0),
            (bottom + across, self.h),
            (bottom - across, self.h),
        ])
    }

    fn block(&self, char: char) -> Vec<Shape> {
        let (w, h) = (self.w, self.h);
        let eighths = |size: f32, count: u32| (size * count as f32 / 8.0).round().max(1.0);
        let (middle, half) = ((w / 2.0).round(), (h / 2.0).round());
        let quarters = |which: u8| {
            let mut shapes = Vec::new();
            for (bit, x, y, w, h) in [
                (1, 0.0, 0.0, middle, half),
                (2, middle, 0.0, w - middle, half),
                (4, 0.0, half, middle, h - half),
                (8, middle, half, w - middle, h - half),
            ] {
                if which & bit != 0 {
                    shapes.push(rect(x, y, w, h));
                }
            }
            shapes
        };
        let shade = |alpha| vec![Shape::Rect { x: 0.0, y: 0.0, w, h, alpha }];
        match char {
            '▀' => vec![rect(0.0, 0.0, w, half)],
            '▁'..='█' => {
                let tall = eighths(h, char as u32 - 0x2580);
                vec![rect(0.0, h - tall, w, tall)]
            }
            '▉'..='▏' => vec![rect(0.0, 0.0, eighths(w, 0x2590 - char as u32), h)],
            '▐' => vec![rect(middle, 0.0, w - middle, h)],
            '░' => shade(0.25),
            '▒' => shade(0.5),
            '▓' => shade(0.75),
            '▔' => vec![rect(0.0, 0.0, w, eighths(h, 1))],
            '▕' => vec![rect(w - eighths(w, 1), 0.0, eighths(w, 1), h)],
            '▖' => quarters(4),
            '▗' => quarters(8),
            '▘' => quarters(1),
            '▙' => quarters(1 | 4 | 8),
            '▚' => quarters(1 | 8),
            '▛' => quarters(1 | 2 | 4),
            '▜' => quarters(1 | 2 | 8),
            '▝' => quarters(2),
            '▞' => quarters(2 | 4),
            '▟' => quarters(2 | 4 | 8),
            _ => Vec::new(),
        }
    }

    fn braille(&self, dots: u32) -> Vec<Shape> {
        let size = (self.w / 4.0).min(self.h / 8.0).round().max(1.0);
        let bits = [[0x01, 0x08], [0x02, 0x10], [0x04, 0x20], [0x40, 0x80]];
        let mut shapes = Vec::new();
        for (row, bits) in bits.iter().enumerate() {
            for (col, bit) in bits.iter().enumerate() {
                if dots & bit != 0 {
                    let x = self.w * (col as f32 * 2.0 + 1.0) / 4.0 - size / 2.0;
                    let y = self.h * (row as f32 * 2.0 + 1.0) / 8.0 - size / 2.0;
                    shapes.push(rect(x.round(), y.round(), size, size));
                }
            }
        }
        shapes
    }

    fn sextant(&self, index: u32) -> Vec<Shape> {
        // Every pattern of six in order, without the two that are half blocks.
        let mut dots = index + 1;
        dots += u32::from(dots >= 21);
        dots += u32::from(dots >= 42);
        let middle = (self.w / 2.0).round();
        let rows = [0.0, (self.h / 3.0).round(), (self.h * 2.0 / 3.0).round(), self.h];
        let mut shapes = Vec::new();
        for row in 0..3 {
            for (col, (x, w)) in [(0.0, middle), (middle, self.w - middle)].into_iter().enumerate()
            {
                if dots & (1 << (row * 2 + col)) != 0 {
                    shapes.push(rect(x, rows[row], w, rows[row + 1] - rows[row]));
                }
            }
        }
        shapes
    }

    fn powerline(&self, char: char) -> Vec<Shape> {
        let (w, h) = (self.w, self.h);
        let mirrored = |points: Vec<(f32, f32)>| points.iter().map(|&(x, y)| (w - x, y)).collect();
        let arrow = vec![(0.0, 0.0), (w, h / 2.0), (0.0, h)];
        let half = |inset: f32| {
            (0..=STEPS * 2).map(move |step| {
                let angle = step as f32 / (STEPS * 2) as f32 * std::f32::consts::PI;
                ((w - inset) * angle.sin(), h / 2.0 - (h / 2.0 - inset) * angle.cos())
            })
        };
        // Thin ones are the outline alone, on the inside.
        let chevron = {
            let t = self.line * (w.hypot(h / 2.0) / (h / 2.0));
            vec![(0.0, 0.0), (t, 0.0), (w, h / 2.0), (t, h), (0.0, h), (w - t, h / 2.0)]
        };
        let bow = || half(0.0).chain(half(self.line).collect::<Vec<_>>().into_iter().rev());
        let points: Vec<(f32, f32)> = match char as u32 {
            0xe0b0 => arrow,
            0xe0b1 => chevron,
            0xe0b2 => mirrored(arrow),
            0xe0b3 => mirrored(chevron),
            0xe0b4 => half(0.0).collect(),
            0xe0b5 => bow().collect(),
            0xe0b6 => mirrored(half(0.0).collect()),
            0xe0b7 => mirrored(bow().collect()),
            0xe0b8 => vec![(0.0, 0.0), (w, h), (0.0, h)],
            0xe0ba => vec![(w, 0.0), (w, h), (0.0, h)],
            0xe0bc => vec![(0.0, 0.0), (w, 0.0), (0.0, h)],
            0xe0be => vec![(0.0, 0.0), (w, 0.0), (w, h)],
            0xe0b9 | 0xe0bf => return vec![self.slant(true)],
            _ => return vec![self.slant(false)],
        };
        vec![Shape::Polygon(points)]
    }
}

/// The straight pieces a quarter of a circle is made of.
const STEPS: usize = 8;

#[cfg(test)]
mod tests {
    use super::*;

    /// The cell's pixels, by their middles, `#` where a rectangle covers one.
    fn picture(char: char) -> Vec<String> {
        let (w, h) = (9, 9);
        let shapes = sprite(char, w as f32, h as f32, 1.0);
        let on = |x: i32, y: i32| {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            shapes.iter().any(|shape| match shape {
                Shape::Rect { x, y, w, h, .. } => {
                    (*x..x + w).contains(&px) && (*y..y + h).contains(&py)
                }
                Shape::Polygon(_) => false,
            })
        };
        (0..h).map(|y| (0..w).map(|x| if on(x, y) { '#' } else { '.' }).collect()).collect()
    }

    #[test]
    fn corners_are_full_and_reach_the_edges() {
        let corner = picture('┌');
        assert_eq!(corner[3], ".........");
        assert_eq!(corner[4], "....#####");
        assert_eq!(corner[5], "....#....");
        assert_eq!(corner[8], "....#....");
        assert_eq!(picture('┘')[4], "#####....");
        // A heavy line's corner is as thick as it is, both ways.
        assert_eq!(picture('┏')[2..5], [".........", "...######", "...######"]);
    }

    #[test]
    fn double_lines_meet_without_a_gap_or_a_crossing() {
        assert_eq!(
            picture('╔')[2..7],
            [".........", "...######", "...#.....", "...#.####", "...#.#..."]
        );
        assert_eq!(
            picture('╬')[2..7],
            ["...#.#...", "####.####", ".........", "####.####", "...#.#..."]
        );
        assert_eq!(
            picture('╠')[2..7],
            ["...#.#...", "...#.####", "...#.....", "...#.####", "...#.#..."]
        );
        assert_eq!(
            picture('╝')[2..7],
            ["...#.#...", "####.#...", ".....#...", "######...", "........."]
        );
        // A single line stops at a double one, or goes through it.
        assert_eq!(picture('╟')[4], "...#.####");
        assert_eq!(picture('╫')[4], "#########");
        assert_eq!(picture('╓')[3..6], [".........", "...######", "...#.#..."]);
        assert_eq!(picture('╒')[2..6], [".........", "....#####", "....#....", "....#####"]);
        assert_eq!(picture('╧')[2..6], ["....#....", "#########", ".........", "#########"]);
    }

    #[test]
    fn every_line_reaches_the_edges_its_name_says_and_no_other() {
        for code in 0x2500..=0x257f_u32 {
            let char = char::from_u32(code).unwrap();
            let arms = &ARMS[(code as usize - 0x2500) * 4..][..4];
            assert!(!sprite(char, 9.0, 18.0, 1.0).is_empty(), "{char}");
            if arms == b"0000" {
                continue;
            }
            let cells = picture(char);
            let edges = [
                cells[0].contains('#'),
                cells.iter().any(|row| row.ends_with('#')),
                cells[8].contains('#'),
                cells.iter().any(|row| row.starts_with('#')),
            ];
            assert_eq!(edges, [0, 1, 2, 3].map(|side| arms[side] != b'0'), "{char}");
        }
    }

    #[test]
    fn blocks_fill_what_they_say() {
        let area = |char| -> f32 {
            sprite(char, 8.0, 16.0, 1.0)
                .iter()
                .map(|shape| match shape {
                    Shape::Rect { w, h, alpha, .. } => w * h * alpha,
                    Shape::Polygon(_) => 0.0,
                })
                .sum()
        };
        assert_eq!(
            [area('█'), area('▀'), area('▄'), area('▌'), area('▐')],
            [128.0, 64.0, 64.0, 64.0, 64.0]
        );
        assert_eq!([area('▁'), area('▏'), area('░'), area('▓')], [16.0, 16.0, 32.0, 96.0]);
        assert_eq!([area('▘'), area('▚'), area('▟')], [32.0, 64.0, 96.0]);
        // Halves meet, whatever the cell's size.
        assert_eq!(
            sprite('▄', 9.0, 17.0, 1.0),
            [Shape::Rect { x: 0.0, y: 8.0, w: 9.0, h: 9.0, alpha: 1.0 }]
        );
        assert_eq!(
            sprite('▀', 9.0, 17.0, 1.0),
            [Shape::Rect { x: 0.0, y: 0.0, w: 9.0, h: 9.0, alpha: 1.0 }]
        );
    }

    #[test]
    fn braille_and_sextants_have_a_piece_for_each_dot() {
        for dots in 0..=0xff_u32 {
            let char = char::from_u32(0x2800 + dots).unwrap();
            assert_eq!(sprite(char, 9.0, 18.0, 1.0).len(), dots.count_ones() as usize);
        }
        let of = |code: u32| sprite(char::from_u32(code).unwrap(), 8.0, 18.0, 1.0);
        assert_eq!(of(0x1fb00), [rect(0.0, 0.0, 4.0, 6.0)]);
        assert_eq!(of(0x1fb01), [rect(4.0, 0.0, 4.0, 6.0)]);
        // The last is all but the first; the ones left out are the half blocks.
        assert_eq!(of(0x1fb3b).len(), 5);
        let left = [rect(0.0, 0.0, 4.0, 6.0), rect(0.0, 6.0, 4.0, 6.0), rect(0.0, 12.0, 4.0, 6.0)];
        assert!((0x1fb00..=0x1fb3b).all(|code| of(code) != left));
    }

    #[test]
    fn whatever_the_cell_a_shape_is_finite() {
        for (w, h, line) in [(1.0, 1.0, 1.0), (7.0, 15.0, 1.0), (40.0, 90.0, 5.0)] {
            for code in (0x2500..=0x259f).chain(0x2800..=0x28ff).chain(0xe0b0..=0xe0bf) {
                let char = char::from_u32(code).unwrap();
                assert!(is_sprite(char));
                for shape in sprite(char, w, h, line) {
                    match shape {
                        Shape::Rect { x, y, w, h, .. } => {
                            assert!([x, y, w, h].iter().all(|value| value.is_finite()), "{char}");
                            assert!(w > 0.0 && h > 0.0, "{char}");
                        }
                        Shape::Polygon(points) => {
                            assert!(points.len() > 2, "{char}");
                            assert!(points.iter().all(|(x, y)| x.is_finite() && y.is_finite()));
                        }
                    }
                }
            }
        }
    }
}
