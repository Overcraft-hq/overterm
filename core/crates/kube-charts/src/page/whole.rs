//! Something that has parts: a workload its pods, a namespace its workloads. The largest are
//! drawn, and all others are one.

use overterm_chart::Series;

use crate::numbers::{Runs, at_times_of, mean, rest};
use crate::panel::Panel;

pub(super) struct Whole {
    pub total: Runs,
    /// The largest first, each with its id and its name.
    pub largest: Vec<(String, String, Runs)>,
    /// There are more than those.
    pub has_more: bool,
}

/// Less than this is what is left of numbers that were rounded.
const NOTHING: f64 = 1e-9;

impl Whole {
    /// Brings its parts to the moments of the whole.
    pub fn aligned(mut self, longest: i64) -> Self {
        for (_, _, runs) in &mut self.largest {
            *runs = at_times_of(&self.total, runs, longest);
        }
        self
    }

    /// Draws the parts upon each other, or the whole where none are known.
    pub fn stack(&self, panel: &mut Panel) {
        let chart = &mut panel.chart;
        if self.largest.is_empty() {
            return chart.series.push(Series::new("total", "total", self.total.clone()));
        }
        self.each(panel);
        let others = rest(&self.total, self.largest.iter().map(|(_, _, runs)| runs));
        let chart = &mut panel.chart;
        if self.has_more || others.iter().flatten().any(|(_, value)| *value > NOTHING) {
            // No part has this id: they have a slash, or are what a name can't be.
            chart.series.push(Series::new("(other)", "other", others));
        }
        chart.is_stacked = true;
    }

    /// Draws the parts each by itself.
    pub fn each(&self, panel: &mut Panel) {
        let series =
            |(id, name, runs): &(String, String, Runs)| Series::new(id, name, runs.clone());
        panel.chart.series.extend(self.largest.iter().map(series));
    }
}

/// The first `count` of `lines` by their mean, and the others.
pub(super) fn largest<T>(
    mut lines: Vec<T>,
    count: usize,
    runs: impl Fn(&T) -> &Runs,
) -> (Vec<T>, Vec<T>) {
    lines.sort_by(|a, b| mean(runs(b)).total_cmp(&mean(runs(a))));
    let others = lines.split_off(count.min(lines.len()));
    (lines, others)
}
