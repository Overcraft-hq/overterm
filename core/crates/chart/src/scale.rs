//! Where the ticks are, and which points are kept.

use crate::{Point, Unit, Window, Zone};

/// The top of an axis that has room for `highest`, and its ticks from nought: three to five
/// that a person can count in. Bytes go in steps of a unit of theirs.
pub fn scale(highest: f64, unit: Unit) -> (f64, Vec<f64>) {
    // Beyond this a step would be no number.
    const MOST: f64 = 1e300;
    let is_one = highest.is_finite() && highest > 0.0;
    let highest = if is_one { highest.min(MOST) } else { unit.least_top() };
    let mut size = 1.0;
    if unit.is_bytes() {
        while size * 1_024.0 <= highest && size < 1_024_f64.powi(6) {
            size *= 1_024.0;
        }
    }
    let highest = highest / size;
    let quarter = highest / 4.0;
    let ten = 10_f64.powf(quarter.log10().floor());
    // What is a hair over a step by counting is that step.
    let steps = [1.0, 2.0, 2.5, 5.0, 10.0].map(|step| step * ten);
    let step = steps.into_iter().find(|step| *step >= quarter * (1.0 - 1e-9));
    let step = step.unwrap_or(10.0 * ten).max(f64::MIN_POSITIVE);
    let count = (highest / step * (1.0 - 1e-9)).ceil().clamp(1.0, 10.0) as u32;
    let ticks: Vec<_> = (0..=count).map(|at| f64::from(at) * step * size).collect();
    (f64::from(count) * step * size, ticks)
}

/// As many of the ticks as have room in `height`: every second, every third, from nought.
/// Never fewer than two.
pub fn spaced(ticks: Vec<f64>, height: f32) -> Vec<f64> {
    /// A small line and some air.
    const LINE: f32 = 13.0;
    if ticks.len() <= 2 {
        return ticks;
    }
    let apart = height / (ticks.len() - 1) as f32;
    let every = (LINE / apart.max(0.1)).ceil().max(1.0) as usize;
    if every >= ticks.len() {
        return vec![ticks[0], ticks[ticks.len() - 1]];
    }
    ticks.into_iter().step_by(every).collect()
}

/// The moments that are written under a chart, on whole minutes, hours or days of the clock on
/// the wall and as near as there is room, and what is written.
pub(crate) fn moments(window: Window, width: f32, zone: Zone) -> Vec<(i64, String)> {
    /// What one takes.
    const ROOM: f32 = 70.0;
    const APART: [i64; 16] = [
        15, 30, 60, 120, 300, 600, 900, 1_800, 3_600, 7_200, 10_800, 21_600, 43_200, 86_400,
        172_800, 604_800,
    ];
    let most = (width / ROOM).clamp(1.0, 50.0) as i64;
    let length = window.length() / 1_000;
    let enough = |apart: &i64| length <= apart.saturating_mul(most);
    // Longer than all of them have room for, it is whole weeks.
    let weeks = || (length / most / 604_800 + 1).saturating_mul(604_800);
    let apart = APART.into_iter().find(enough).unwrap_or_else(weeks);
    let ahead = zone.ahead(window.start);
    let wall = window.start.div_euclid(1_000).saturating_add(ahead);
    let first = wall.div_euclid(apart).saturating_mul(apart);
    let at = |count: i64| {
        let wall = first.saturating_add(apart.saturating_mul(count));
        wall.saturating_sub(ahead).saturating_mul(1_000)
    };
    let inside = (0..most + 2).map(at).filter(|at| window.has(*at));
    inside.map(|at| (at, zone.tick(at, apart))).collect()
}

/// At most two points for each of `columns` of the window, its lowest and its highest, in the
/// order of time. Fewer points than columns stay as they are.
pub fn decimate(points: &[Point], columns: usize, window: Window) -> Vec<Point> {
    let length = window.length();
    if columns == 0 || length <= 0 || points.len() <= columns {
        return points.to_vec();
    }
    let column = |(at, _): &Point| {
        let part = at.saturating_sub(window.start) as f64 / length as f64;
        (part * columns as f64).floor() as i64
    };
    let mut kept = Vec::with_capacity(2 * columns + 2);
    for run in points.chunk_by(|a, b| column(a) == column(b)) {
        // The first of those that are alike.
        let lowest = run.iter().enumerate().min_by(|a, b| a.1.1.total_cmp(&b.1.1));
        let highest = run.iter().enumerate().rev().max_by(|a, b| a.1.1.total_cmp(&b.1.1));
        let (Some(low), Some(high)) = (lowest, highest) else { continue };
        let (first, second) = if low.0 <= high.0 { (low, high) } else { (high, low) };
        kept.push(*first.1);
        if first.0 != second.0 {
            kept.push(*second.1);
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn ticks_are_numbers_a_person_counts_in() {
        const MI: f64 = 1_048_576.0;
        for (highest, unit, top, ticks) in [
            (0.42, Unit::Cores, 0.6, vec![0.0, 0.2, 0.4, 0.6]),
            (3.0, Unit::Count, 3.0, vec![0.0, 1.0, 2.0, 3.0]),
            (100.0, Unit::Count, 100.0, vec![0.0, 25.0, 50.0, 75.0, 100.0]),
            (0.0, Unit::Ratio, 1.0, vec![0.0, 0.25, 0.5, 0.75, 1.0]),
            (
                300.0 * MI,
                Unit::Bytes,
                300.0 * MI,
                [0.0, 100.0, 200.0, 300.0].map(|it| it * MI).into(),
            ),
        ] {
            let (its_top, its_ticks) = scale(highest, unit);
            assert!((its_top - top).abs() <= top * 1e-9, "{highest}: {its_top}");
            assert_eq!(its_ticks.len(), ticks.len(), "{highest}: {its_ticks:?}");
            for (a, b) in its_ticks.iter().zip(&ticks) {
                assert!((a - b).abs() <= top * 1e-9, "{highest}: {its_ticks:?}");
            }
        }
    }

    #[test]
    fn a_step_is_not_missed_by_a_hair() {
        for power in -12..12 {
            for step in [1.0, 2.0, 2.5, 5.0] {
                let highest = 4.0 * step * 10_f64.powi(power);
                assert_eq!(scale(highest, Unit::Count).1.len(), 5, "{highest}");
            }
        }
        assert!(scale(f64::MAX, Unit::Count).0.is_finite());
    }

    #[test]
    fn a_low_chart_has_fewer_ticks() {
        let ticks = vec![0.0, 1.0, 2.0, 3.0, 4.0];
        assert_eq!(spaced(ticks.clone(), 200.0).len(), 5);
        assert_eq!(spaced(ticks.clone(), 40.0), [0.0, 2.0, 4.0]);
        assert_eq!(spaced(ticks.clone(), 18.0), [0.0, 3.0]);
        assert_eq!(spaced(ticks, 1.0), [0.0, 4.0]);
        assert_eq!(spaced(vec![0.0, 1.0], 1.0).len(), 2);
    }

    #[test]
    fn moments_are_whole_ones_on_the_wall() {
        const HOUR: i64 = 3_600_000;
        // 08:07 in UTC, and 13:37 where the person is.
        let start = 1_800_000_000_000 + 7 * 60_000;
        let zone = Zone(|_| 5 * 3_600 + 1_800);
        let said = |span: i64, width, zone| {
            let moments = moments(Window { start, end: start + span }, width, zone);
            moments.into_iter().map(|(_, said)| said).collect::<Vec<_>>()
        };
        assert_eq!(said(HOUR, 300.0, Zone::UTC), ["08:15", "08:30", "08:45", "09:00"]);
        assert_eq!(said(HOUR, 300.0, zone), ["13:45", "14:00", "14:15", "14:30"]);
        assert_eq!(said(24 * HOUR, 210.0, zone), ["Jan 16", "12:00"]);
        assert_eq!(said(7 * 24 * HOUR, 210.0, zone).len(), 1);
        assert_eq!(said(400 * 24 * HOUR, 210.0, zone).len(), 3);
        assert_eq!(said(0, 210.0, zone), ["13:37"]);
    }

    #[test]
    fn each_column_keeps_its_lowest_and_its_highest() {
        let mut points: Vec<Point> = (0..1_000).map(|at| (at, 1.0)).collect();
        points[503].1 = 9.0;
        points[505].1 = -4.0;
        let kept = decimate(&points, 100, Window { start: 0, end: 1_000 });
        assert!(kept.len() <= 200);
        assert_eq!(kept.iter().filter(|(_, value)| *value != 1.0).count(), 2);
        assert!(kept.is_sorted_by_key(|(at, _)| *at));
        assert_eq!(decimate(&points, 1_000, Window { start: 0, end: 1_000 }), points);
        let twice = [1.0, 9.0, 9.0, 1.0, 5.0].map(|value| (value as i64, value));
        let twice: Vec<Point> =
            twice.iter().enumerate().map(|(at, it)| (at as i64, it.1)).collect();
        assert_eq!(
            decimate(&twice, 1, Window { start: 0, end: 5 }),
            [(0, 1.0), (1, 9.0)],
            "the first of each"
        );
    }

    proptest! {
        #[test]
        fn whatever_is_the_highest_there_is_room_for_it(
            highest in prop::num::f64::ANY, unit in prop::sample::select(vec![Unit::Count, Unit::Bytes]),
        ) {
            let (top, ticks) = scale(highest, unit);
            prop_assert!(top.is_finite() && top > 0.0);
            prop_assert!((2..=11).contains(&ticks.len()), "{:?}", ticks);
            prop_assert!(ticks.is_sorted() && ticks[0] == 0.0);
            if (1e-300..1e299).contains(&highest) {
                prop_assert!(top >= highest * (1.0 - 1e-6) && top <= highest * 2.6, "{} {}", top, highest);
            }
        }

        #[test]
        fn whenever_it_is_there_are_not_too_many_moments(
            start in any::<i64>(), length in any::<i64>(), width in 0.0_f32..5_000.0, ahead in any::<bool>(),
        ) {
            let zone = if ahead { Zone(|_| i32::MAX) } else { Zone(|_| -3_600) };
            let end = start.saturating_add(length.saturating_abs());
            let count = moments(Window { start, end }, width, zone).len();
            prop_assert!(count <= 52);
        }

        #[test]
        fn decimated_it_is_the_same_line(
            values in prop::collection::vec(-5.0..5.0_f64, 0..300), columns in 1..50_usize,
        ) {
            let points: Vec<Point> = values.iter().enumerate().map(|(at, value)| (at as i64, *value)).collect();
            let kept = decimate(&points, columns, Window { start: 0, end: points.len() as i64 });
            prop_assert!(kept.len() <= (2 * columns + 2).max(points.len().min(columns)));
            prop_assert!(kept.iter().all(|point| points.contains(point)));
            let of = |points: &[Point]| points.iter().map(|(_, value)| *value).fold((f64::MAX, f64::MIN), |(low, high), it| (low.min(it), high.max(it)));
            prop_assert_eq!(of(&kept), of(&points));
        }
    }
}
