use proptest::prelude::*;

use super::*;

const START: i64 = 1_800_000_000_000;

fn minutes(count: i64) -> i64 {
    START + count * 60_000
}

fn chart(series: Vec<Series>) -> Chart {
    Chart {
        series,
        ..Chart::new("CPU", Unit::Cores, Window { start: START, end: minutes(10) }, 60_000)
    }
}

/// Values a minute apart; none where there is `NAN`.
fn line(id: &str, values: &[f64]) -> Series {
    let points: Vec<Point> = values
        .iter()
        .enumerate()
        .filter(|(_, value)| !value.is_nan())
        .map(|(at, value)| (minutes(at as i64), *value))
        .collect();
    Series::new(id, id, runs(&points, 30_000))
}

fn plot(chart: &Chart) -> Plot {
    // The lines have a hundred by a hundred.
    Plot::new(chart, (148.0, 108.0), &Hidden::default(), Zone::UTC)
}

fn rounded(path: &[[f32; 2]]) -> Vec<[i32; 2]> {
    path.iter().map(|point| point.map(|it| it.round() as i32)).collect()
}

#[test]
fn a_gap_is_two_lines() {
    let points = [(0, 1.0), (10, 1.0), (30, 1.0), (51, 1.0)];
    let lengths: Vec<_> = runs(&points, 10).iter().map(Vec::len).collect();
    assert_eq!(lengths, [3, 1]);
    assert_eq!(runs(&[], 10), Vec::<Vec<Point>>::new());
    assert_eq!(runs(&[(i64::MIN, 1.0), (i64::MAX, 1.0)], i64::MAX).len(), 1);

    let mut chart = chart(vec![line("a", &[0.1, 0.2, f64::NAN, 0.4])]);
    chart.series[0].runs = vec![vec![(START, 0.1), (minutes(1), 0.2)], vec![(minutes(3), 0.4)]];
    let plot = plot(&chart);
    let [line] = &plot.lines[..] else { panic!() };
    assert_eq!(rounded(&line.strokes[0]), [[44, 83], [54, 58]]);
    assert_eq!(rounded(&line.strokes[1]), [[74, 8]]);
    // Down to the bottom, and back.
    assert_eq!(rounded(&line.areas[0]), [[44, 83], [54, 58], [54, 108], [44, 108]]);
    assert_eq!(line.areas.len(), 1, "under one point there is nothing");
    // What is no number is none, and not nought; what has no end is at the top.
    chart.series[0].runs = vec![vec![
        (START, 0.4),
        (minutes(1), f64::NAN),
        (minutes(2), f64::INFINITY),
        (minutes(3), -1.0),
    ]];
    let plot = self::plot(&chart);
    let strokes: Vec<_> = plot.lines[0].strokes.iter().map(|path| rounded(path)).collect();
    assert_eq!(strokes, [vec![[44, 8]], vec![[64, 8], [74, 108]]]);
    assert_eq!((plot.highest, plot.tip_at(minutes(1)).map(|tip| tip.rows.len())), (0.4, Some(1)));
    // What is far away is not far away on the screen.
    assert!(plot.x(i64::MAX) < 2_000.0 && plot.x(i64::MIN) > -2_000.0);
}

#[test]
fn a_stack_is_what_all_are_together() {
    let mut chart = chart(vec![line("a", &[1.0, 1.0]), line("b", &[2.0, 3.0])]);
    chart.is_stacked = true;
    let of = |plot: &Plot, at: usize| rounded(&plot.lines[at].strokes[0]);
    let stacked = plot(&chart);
    assert_eq!((stacked.highest, of(&stacked, 0)), (4.0, vec![[44, 83], [54, 83]]));
    assert_eq!(of(&stacked, 1), [[44, 33], [54, 8]]);
    assert_eq!(rounded(&stacked.lines[1].areas[0]), [[44, 33], [54, 8], [54, 83], [44, 83]]);
    let tip = stacked.tip(54.0).unwrap();
    let rows: Vec<_> = tip.rows.iter().map(|row| (&*row.name, &*row.value)).collect();
    assert_eq!(rows, [("b", "3000m"), ("a", "1000m")], "each its own");
    assert_eq!(Hidden::at_first(&chart), Hidden::default());
    // What is hidden stands under nothing, and the others keep their colours.
    let hidden = Hidden { series: ["a".into()].into(), beside: false };
    let rest = Plot::new(&chart, (148.0, 108.0), &hidden, Zone::UTC);
    assert_eq!((rest.highest, of(&rest, 0)), (3.0, vec![[44, 41], [54, 8]]));
    assert_eq!((rest.lines[0].colour, stacked.lines[1].colour), (1, 1));
    // Beside each other only the first has an area.
    chart.is_stacked = false;
    let areas: Vec<_> = plot(&chart).lines.iter().map(|line| line.areas.len()).collect();
    assert_eq!(areas, [1, 0]);
}

#[test]
fn what_is_counted_holds_until_it_is_another() {
    let mut chart = chart(vec![line("a", &[1.0, 2.0, 1.0])]);
    chart.is_stepped = true;
    let line = &plot(&chart).lines[0];
    assert_eq!(rounded(&line.strokes[0]), [[44, 58], [54, 58], [54, 8], [64, 8], [64, 58]]);
}

#[test]
fn a_limit_goes_from_edge_to_edge() {
    let mut requests = Series::level(Level::Wanted, "request", "request", 1.0);
    requests.runs = vec![vec![(minutes(2), 1.0), (minutes(5), 2.0)]];
    let limit = Series::level(Level::Limit, "limit", "limit", 4.0);
    let mut projection = Series::new("goes", "forecast", vec![vec![(minutes(5), 1.0)]]);
    projection.role = Role::Projection;
    let mut chart = chart(vec![line("a", &[1.0; 6]), requests, limit, projection.clone()]);
    let drawn = plot(&chart);
    let of = |at: usize| rounded(&drawn.held[at].stroke);
    assert_eq!(of(0), [[44, 83], [94, 83], [94, 58], [144, 58]]);
    assert_eq!(of(1), [[44, 8], [144, 8]]);
    assert_eq!(drawn.held.len(), 2, "one point leads nowhere");
    projection.runs[0].push((minutes(10), 3.0));
    chart.series[3] = projection;
    assert_eq!(rounded(&plot(&chart).held[2].stroke), [[94, 83], [144, 33]]);
    // It says what held then.
    let request = |at| plot(&chart).tip_at(minutes(at)).unwrap().rows[1].value.clone();
    assert_eq!(
        [0, 2, 4, 5].map(request),
        ["1000m · 100%", "1000m · 100%", "1000m · 100%", "2000m · 50%"]
    );
    let hidden = Hidden { beside: true, ..Hidden::default() };
    let without = Plot::new(&chart, (148.0, 108.0), &hidden, Zone::UTC);
    assert_eq!((without.held.len(), without.highest), (0, 1.0));
}

#[test]
fn words_at_the_end_stand_on_no_line_and_not_on_each_other() {
    let flat = |name: &str, value| Series::level(Level::Whole, name, name, value);
    let said = |all| {
        let plot = plot(&chart(all));
        let lines: Vec<_> = plot.held.iter().map(|it| it.stroke[0][1]).collect();
        let said = plot.held.iter().filter(|it| !it.label.is_empty());
        let said: Vec<_> = said.map(|it| (it.label.clone(), it.label_y)).collect();
        for (at, (name, y)) in said.iter().enumerate() {
            assert!(lines.iter().all(|line| (line - y).abs() >= 6.0), "{name}: {y} of {lines:?}");
            let others = said.iter().enumerate().filter(|it| it.0 != at);
            assert!(others.clone().all(|(_, it)| (it.1 - y).abs() >= 12.0), "{said:?}");
        }
        said.into_iter().map(|it| it.0).collect::<Vec<_>>()
    };
    let all = vec![flat("allocatable", 4.0), flat("capacity", 4.0), flat("a", 3.9), flat("b", 1.0)];
    assert_eq!(said(all), ["allocatable = capacity", "a", "b"]);
    // A line close under another has its words where neither is.
    assert_eq!(said(vec![flat("capacity", 4.0), flat("allocatable", 3.6)]).len(), 2);
    assert_eq!(said(vec![flat("capacity", 4.0), flat("a", 2.0), flat("b", 1.8)]).len(), 3);
}

#[test]
fn the_pointer_finds_the_nearest_measurement() {
    let mut chart = chart(vec![
        line("a", &[0.1, 0.2, 0.3]),
        Series { role: Role::Peak, ..line("peak", &[0.5, 0.6, 0.7]) },
        Series::level(Level::Limit, "limit", "limit", 0.4),
    ]);
    let drawn = plot(&chart);
    let tip = drawn.tip(52.0).unwrap();
    assert_eq!((tip.at, tip.x.round(), &*tip.time), (minutes(1), 54.0, "Jan 15, 08:01:00 GMT"));
    let rows: Vec<_> = tip.rows.iter().map(|row| (&*row.name, &*row.value, row.colour)).collect();
    assert_eq!(
        rows,
        [("a", "200m", Some(0)), ("peak", "600m", Some(1)), ("limit", "400m · 50%", None)]
    );
    assert_eq!(drawn.tip(48.0).unwrap().at, START, "it is nearer to the one before");
    // Far to the right it is the last there is; in a gap another chart's pointer finds nothing.
    assert_eq!(drawn.tip(1e9).unwrap().at, minutes(2));
    assert_eq!(drawn.tip_at(minutes(4)), None);
    // Of several that each have a limit of their own no part is said.
    chart.series.push(line("b", &[0.4, 0.4]));
    assert_eq!(plot(&chart).tip(52.0).unwrap().rows.last().unwrap().value, "400m");
    assert_eq!(plot(&Chart { series: vec![], ..chart }).tip(52.0), None);
}

#[test]
fn only_what_is_inside_is_marked() {
    let mut chart = chart(vec![line("a", &[1.0; 3])]);
    let band = |start, end| Band { title: "pressure".into(), window: Window { start, end } };
    chart.bands =
        vec![band(START - 9, minutes(1)), band(START - 9, START), band(minutes(9), i64::MAX)];
    let marker = |id: &str, at| Marker {
        id: id.into(),
        at,
        tone: Tone::Change,
        title: String::new(),
        detail: None,
    };
    chart.mark([marker("late", minutes(5)), marker("before", START - 1)]);
    chart.mark([marker("first", minutes(1)), marker("late", minutes(6))]);
    let plot = plot(&chart);
    let bands: Vec<_> =
        plot.bands.iter().map(|band| [band.from.round(), band.to.round()]).collect();
    assert_eq!(bands, [[44.0, 54.0], [134.0, 144.0]]);
    assert_eq!(plot.marks, [Mark { marker: 0, x: 54.0 }, Mark { marker: 1, x: 94.0 }]);
    assert_eq!([50.0, 60.0, 97.0].map(|x| plot.marker(x)), [Some(0), None, Some(1)]);
    // Of two under the pointer it is the nearer one.
    chart.markers[0].at = minutes(5) - 24_000;
    chart.markers.push(marker("after", minutes(11)));
    let near = self::plot(&chart);
    assert_eq!(near.marks, [Mark { marker: 0, x: 90.0 }, Mark { marker: 1, x: 94.0 }]);
    assert_eq!([91.0, 93.0].map(|x| near.marker(x)), [Some(0), Some(1)]);
    chart.markers.truncate(2);
    chart.markers[0].at = minutes(1);
    // Of many the newest are marked, and it is said how many there were.
    chart.mark((0..60).map(|at| marker(&at.to_string(), minutes(2) + at)));
    assert_eq!((chart.markers.len(), chart.earlier, &*chart.markers[49].id), (50, 12, "late"));
    let part = chart.within(Window { start: minutes(4), end: minutes(6) });
    assert_eq!((part.markers.len(), part.earlier), (1, 12));
    assert_eq!(plot.moments[0], Label { at: 44.0, text: "08:00".into() });
    assert_eq!(plot.ticks[0], Label { at: 108.0, text: "0m".into() });
}

#[test]
fn a_chart_is_said_in_a_sentence() {
    let limit = Series::level(Level::Limit, "limit", "limit", 1.0);
    let mut chart = chart(vec![line("a", &[0.1, 0.5, 0.2]), line("b", &[0.1, 0.1, 0.1]), limit]);
    chart.is_stacked = true;
    let said = |chart: &Chart| chart.said("last 10 min", Zone::UTC);
    let gone = "CPU, last 10 min: last 300m at 08:02, peak 600m at 08:01, limit 1000m";
    assert_eq!(said(&chart), gone);
    chart.window.end = minutes(4);
    assert_eq!(said(&chart), "CPU, last 10 min: 300m now, peak 600m at 08:01, limit 1000m");
    chart.series[1].is_off = true;
    chart.series[0].runs[0].push((minutes(3), 0.5));
    chart.series[0].runs[0].push((minutes(4), 0.2));
    assert_eq!(said(&chart), "CPU, last 10 min: 200m now, peak 500m at 08:01, limit 1000m");
    // Several things are no sum.
    (chart.is_stacked, chart.series[1].is_off) = (false, false);
    assert_eq!(said(&chart), "CPU, last 10 min: a 200m, b 100m, peak 500m at 08:01, limit 1000m");
    chart.window.end = minutes(5);
    let one = "CPU, last 10 min: a 200m, b last 100m at 08:02, peak 500m at 08:01, limit 1000m";
    assert_eq!(said(&chart), one);
    let none = Chart { series: vec![], ..chart };
    assert_eq!((said(&none), none.is_empty()), ("CPU, last 10 min: nothing measured".into(), true));
}

#[test]
fn a_part_of_a_chart_is_a_chart() {
    let mut requests = Series::new("request", "request", vec![vec![]]);
    requests.role = Role::Level(Level::Wanted);
    requests.runs = vec![vec![(minutes(1), 1.0), (minutes(3), 2.0), (minutes(8), 3.0)]];
    let later = Series { runs: vec![vec![(minutes(8), 3.0)]], ..requests.clone() };
    let limit = Series::level(Level::Limit, "limit", "limit", 4.0);
    let gone = line("gone", &[1.0; 3]);
    let chart = chart(vec![line("a", &[1.0; 9]), requests, later, limit, gone]);
    let part = chart.within(Window { start: minutes(4), end: minutes(6) });
    let of = |at: usize| part.series[at].points().copied().collect::<Vec<_>>();
    assert_eq!(of(0).len(), 3);
    assert_eq!(of(1), [(minutes(4), 2.0)], "what held then");
    assert_eq!(of(2), [(minutes(4), 3.0)], "the only one there is");
    assert_eq!(of(3), [(minutes(4), 4.0)]);
    assert_eq!(of(4), [], "what was measured holds no longer than that");
    let part = chart.within(Window { start: minutes(2), end: minutes(6) });
    let requests: Vec<_> = part.series[1].points().copied().collect();
    assert_eq!(requests, [(minutes(2), 1.0), (minutes(3), 2.0)]);
}

proptest! {
    /// Whatever is measured whenever: everything drawn is within the chart.
    #[test]
    fn everything_is_within_the_chart(
        values in prop::collection::vec((any::<i64>(), any::<f64>(), 0..4_usize), 0..60),
        start in any::<i64>(), length in any::<i64>(),
        size in (any::<f32>(), any::<f32>()).prop_map(|(a, b)| (a.abs().min(5_000.0), b.abs().min(5_000.0))),
        is_stacked in any::<bool>(), is_stepped in any::<bool>(), is_near in any::<bool>(),
    ) {
        let end = start.saturating_add(length.saturating_abs());
        let mut series: Vec<Series> = ["a", "b"].map(|id| Series::new(id, id, vec![])).into();
        for (id, role) in [("limit", Role::Level(Level::Limit)), ("goes", Role::Projection)] {
            series.push(Series { role, ..Series::new(id, id, vec![]) });
        }
        let mut values = values;
        values.sort_by_key(|(at, ..)| *at);
        for (at, value, which) in values {
            let at = if is_near && end > start { start + at.rem_euclid((end - start).max(1)) } else { at };
            series[which].runs.push(vec![(at, value)]);
        }
        for series in &mut series {
            let mut points: Vec<Point> = series.runs.iter().flatten().copied().collect();
            points.sort_by_key(|(at, _)| *at);
            series.runs = runs(&points, length.unsigned_abs() as i64 / 7);
        }
        let mut chart = Chart { series, ..Chart::new("", Unit::Bytes, Window { start, end }, 1) };
        (chart.is_stacked, chart.is_stepped) = (is_stacked, is_stepped);
        let size = if size.0.is_nan() || size.1.is_nan() { (0.0, 0.0) } else { size };
        let plot = Plot::new(&chart, size, &Hidden::default(), Zone::UTC);
        let strokes = plot.lines.iter().flat_map(|line| line.strokes.iter().chain(&line.areas));
        let strokes = strokes.chain(plot.held.iter().map(|it| &it.stroke));
        for [x, y] in strokes.flatten() {
            prop_assert!(x.is_finite() && (plot.top - 0.01..=plot.bottom + 0.01).contains(y), "{} {}", x, y);
            if is_near && end > start {
                prop_assert!((plot.left - 0.01..=plot.right + 0.01).contains(x), "{}", x);
            }
        }
        for x in [f32::NEG_INFINITY, 0.0, 77.7, f32::INFINITY, f32::NAN] {
            plot.tip(x);
        }
        chart.said("", Zone::UTC);
        chart.csv(&Hidden::default());
        chart.within(Window { start: start.saturating_add(1), end });
    }
}

#[test]
fn a_dot_is_on_its_line() {
    let mut chart = chart(vec![line("a", &[0.2, 0.2]), line("b", &[0.1, f64::NAN, 0.1])]);
    let apart = plot(&chart);
    let dots = |plot: &Plot, at| -> Vec<_> { plot.dots(at).into_iter().map(|it| it.0).collect() };
    assert_eq!(dots(&apart, minutes(0)), [0, 1]);
    assert_eq!(apart.dots(minutes(0))[1].1, apart.y(0.1));
    assert_eq!(dots(&apart, minutes(9)), [0; 0]);
    chart.is_stacked = true;
    let stacked = plot(&chart);
    assert_eq!(stacked.dots(minutes(0))[1].1, stacked.y(0.2 + 0.1));
}

#[test]
fn a_bare_chart_is_all_lines() {
    let chart = chart(vec![line("a", &[1.0; 11])]);
    let plot = Plot::bare(&chart, (100.0, 44.0), &Hidden::default(), Zone::UTC);
    assert_eq!([plot.left, plot.top, plot.right, plot.bottom], [0.0, 1.0, 100.0, 44.0]);
    assert_eq!(plot.lines[0].strokes[0][0], [0.0, 1.0]);
}
