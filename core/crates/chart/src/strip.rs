//! A row of cells beside a name: what something used, one bar for each stretch of time.

/// How much of what there is a cell uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Heat {
    /// Less than half.
    Low,
    /// Less than four fifths.
    Middle,
    High,
    /// All of it, or more.
    Over,
}

impl Heat {
    /// `part`: of the whole, 1 for all of it.
    pub fn of(part: f64) -> Self {
        match part {
            ..0.5 => Self::Low,
            ..0.8 => Self::Middle,
            ..1.0 => Self::High,
            _ => Self::Over,
        }
    }
}

/// A bar, from the upper left corner of the row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bar {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    /// None for a cell in which nothing was measured: a line at the foot, and no nought.
    pub heat: Option<Heat>,
}

/// The bars of `cells`, the oldest first, in a row so wide and so high. A cell is as high as
/// its part of `whole`; of something that has no whole its highest can be it.
pub fn strip(cells: &[Option<f64>], whole: f64, (width, height): (f32, f32)) -> Vec<Bar> {
    /// So that little is seen to be something.
    const LEAST: f32 = 2.0;
    let each = width / cells.len().max(1) as f32;
    let bar = |(at, cell): (usize, &Option<f64>)| {
        let part = cell
            .filter(|cell| !cell.is_nan())
            .map(|cell| if whole > 0.0 { cell / whole } else { 0.0 });
        let high = part.map_or(1.0, |part| (height * part.clamp(0.0, 1.0) as f32).max(LEAST));
        let x = at as f32 * each;
        Bar { x, y: height - high, width: each, height: high, heat: part.map(Heat::of) }
    };
    cells.iter().enumerate().map(bar).collect()
}

/// The highest of the cells, for something that has no whole.
pub fn highest(cells: &[Option<f64>]) -> f64 {
    cells.iter().flatten().copied().filter(|cell| cell.is_finite()).fold(0.0, f64::max)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cell_is_as_high_as_its_part_and_a_gap_is_no_nought() {
        let cells = [Some(0.0), Some(2.0), None, Some(9.0), Some(f64::NAN)];
        let bars = strip(&cells, 4.0, (50.0, 20.0));
        let of: Vec<_> = bars.iter().map(|bar| (bar.x, bar.y, bar.height, bar.heat)).collect();
        assert_eq!(
            of,
            [
                (0.0, 18.0, 2.0, Some(Heat::Low)),
                (10.0, 10.0, 10.0, Some(Heat::Middle)),
                (20.0, 19.0, 1.0, None),
                (30.0, 0.0, 20.0, Some(Heat::Over)),
                (40.0, 19.0, 1.0, None),
            ]
        );
        assert_eq!(highest(&cells), 9.0);
        assert_eq!(highest(&[Some(f64::INFINITY), Some(1.0)]), 1.0);
        assert_eq!(strip(&[Some(5.0)], 0.0, (5.0, 20.0))[0].height, 2.0);
        assert_eq!(strip(&[], 1.0, (5.0, 20.0)), []);
        assert_eq!(
            [0.49, 0.5, 0.8, 1.0].map(Heat::of),
            [Heat::Low, Heat::Middle, Heat::High, Heat::Over]
        );
    }
}
