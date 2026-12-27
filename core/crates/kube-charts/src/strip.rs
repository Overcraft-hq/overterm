//! A node's row of cells: which part of what it has was used, one cell for each stretch of
//! time.

use overterm_chart::Point;

const CELLS: usize = 60;
/// How long a cell is where the samples are ours.
const SAMPLED: i64 = 15_000;

/// Sixty cells, the oldest first. One in which nothing was measured is empty, and not nought.
#[derive(Clone, Debug, PartialEq)]
pub struct Strip {
    /// The highest part of all in each, 1 for the whole.
    pub cells: Vec<Option<f64>>,
    /// When the last one ends, in milliseconds since 1970, and how long each is.
    pub end: i64,
    pub cell: i64,
}

/// What is taken for a whole. Of nothing there are no parts.
fn whole(whole: Option<f64>) -> Option<f64> {
    whole.filter(|whole| *whole > 0.0 && whole.is_finite())
}

fn put(cell: &mut Option<f64>, part: f64) {
    if !part.is_nan() {
        *cell = Some(cell.map_or(part, |so_far| so_far.max(part)));
    }
}

impl Strip {
    /// Of what was sampled while somebody looked, in runs with a gap between two of them. It
    /// ends at the newest sample, so that the last cell isn't empty only because
    /// metrics-server is late. A sample stands for the time since the one before.
    pub fn sampled(runs: &[Vec<Point>], of: Option<f64>) -> Option<Self> {
        let whole = whole(of)?;
        let (end, _) = *runs.iter().rev().find_map(|run| run.last())?;
        // Counted from the end, the last one is 0.
        let back = |at: i64| end.saturating_sub(at).max(0) / SAMPLED;
        let mut cells = vec![None; CELLS];
        for run in runs {
            let mut before: Option<i64> = None;
            for (at, value) in run {
                let last = back(*at);
                let first = before.map_or(last, |before| (before - 1).max(last));
                before = Some(last);
                for back in last..=first.min(CELLS as i64 - 1) {
                    put(&mut cells[CELLS - 1 - back as usize], value / whole);
                }
            }
        }
        Some(Self { cells, end, cell: SAMPLED })
    }

    /// Of a line of Prometheus' between two moments. A point stands for the step that ends at
    /// it.
    pub fn over(points: &[Point], of: Option<f64>, start: i64, end: i64) -> Option<Self> {
        let whole = whole(of)?;
        let length = end.checked_sub(start).filter(|length| *length > 0)?;
        let mut cells = vec![None; CELLS];
        for (at, value) in points.iter().filter(|(at, _)| *at > start && *at <= end) {
            // Up to the end of its cell.
            let within = i128::from(at.saturating_sub(start)) * CELLS as i128;
            let cell = (within + i128::from(length) - 1) / i128::from(length) - 1;
            put(&mut cells[cell as usize], value / whole);
        }
        Some(Self { cells, end, cell: length / CELLS as i64 })
    }

    pub fn now(&self) -> Option<f64> {
        self.cells.last().copied().flatten()
    }

    /// The highest part, and when its cell began: the newest of those that are as high.
    pub fn peak(&self) -> Option<(f64, i64)> {
        let parts = self.cells.iter().enumerate().filter_map(|(at, part)| Some((at, (*part)?)));
        let (at, part) = parts.max_by(|(_, a), (_, b)| a.total_cmp(b))?;
        Some((part, self.end.saturating_sub((CELLS - at) as i64 * self.cell)))
    }

    /// How many cells have something.
    pub fn filled(&self) -> usize {
        self.cells.iter().flatten().count()
    }
}
