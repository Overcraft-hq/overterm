use overterm_chart::{Marker, Tone, Window};
use proptest::prelude::*;

use super::*;
use crate::page::Group;
use crate::panel::{Chip, From};
use crate::tests::END;

const NOW: i64 = END * 1_000;
const MINUTE: i64 = 60_000;

fn chart(lines: &[(&str, &[f64])]) -> Panel {
    let window = Window { start: NOW - 60 * MINUTE, end: NOW };
    let mut chart = Chart::new("Memory", Unit::Count, window, MINUTE);
    for (name, values) in lines {
        let first = NOW - (values.len() as i64 - 1) * MINUTE;
        let points = values.iter().enumerate();
        let points = points.map(|(at, value)| (first + at as i64 * MINUTE, *value)).collect();
        chart.series.push(Series::new(*name, *name, vec![points]));
    }
    Panel::new("Pod/shop/api-1/memory", chart, From::Prometheus(None))
}

fn at(ago: i64) -> String {
    Zone::UTC.clock(NOW - ago * MINUTE)
}

#[test]
fn a_line_is_its_figures_against_its_levels() {
    let mut of = chart(&[("memory", &[1.0, 4.0, 2.0])]);
    of.chart.series.push(Series::level(Level::Limit, "limit", "limit", 8.0));
    of.chart.series.push(Series::level(Level::Guide, "guide", "guide", 1.0));
    of.chips.push(Chip::new("25% of limit"));
    let mark = |ago| Marker {
        id: format!("{ago}"),
        at: NOW - ago * MINUTE,
        tone: Tone::Change,
        title: format!("rev {ago}"),
        detail: None,
    };
    of.chart.mark((1..8).map(mark));
    let said = panel(&of, "Pod shop/api-1 on kind-dev", Some("app"), NOW, Zone::UTC);
    let expected = [
        format!("Pod shop/api-1 on kind-dev: 1h at 1m ({}–{} GMT) · Prometheus", at(60), at(0)),
        format!(
            "app · Memory: last 2 at {} (25% of limit 8), min 1 at {}, p50 2, p95 4, max 4 at {}",
            at(0),
            at(2),
            at(1)
        ),
        "  marked: 2 earlier; rev 5; rev 4; rev 3; rev 2; rev 1".to_owned(),
        "  shown: 25% of limit".to_owned(),
    ];
    assert_eq!(said, expected.join("\n"));
}

#[test]
fn many_lines_are_said_the_largest_first() {
    let names: Vec<String> = (0..8).map(|at| format!("api-{at}")).collect();
    let values: Vec<[f64; 1]> = (0..8).map(|at| [f64::from(at)]).collect();
    let lines: Vec<(&str, &[f64])> =
        names.iter().zip(&values).map(|(name, value)| (&**name, &value[..])).collect();
    let mut of = chart(&lines);
    of.chart.series.push(Series::level(Level::Limit, "limit", "limit", 56.0));
    let said = |of: &Panel| {
        let said = panel(of, "x", None, NOW, Zone::UTC);
        said.lines().skip(1).map(str::to_owned).collect::<Vec<_>>()
    };
    let apart = said(&of);
    assert_eq!(apart.len(), 8);
    assert_eq!(apart[0], "Memory:");
    assert_eq!(apart[1], format!("  api-7: last 7 at {} (13% of limit 56); only one point", at(0)));
    assert_eq!(apart[7], "  … 2 more lines, smaller");
    of.chart.is_stacked = true;
    let stacked = said(&of);
    let total = format!("Memory, total: last 28 at {} (50% of limit 56); only one point", at(0));
    assert_eq!(stacked[0], total);
    assert!(!stacked[1].contains('%'));
}

#[test]
fn what_wasnt_measured_is_said_so() {
    let mut of = chart(&[("memory", &[f64::NAN, f64::INFINITY])]);
    let said = |of: &Panel| panel(of, "x", None, NOW, Zone::UTC);
    assert!(said(&of).ends_with("Memory: nothing in this time, which isn't nought"));
    of.why = Some("It would cost too much.".into());
    assert!(said(&of).ends_with("Memory: It would cost too much."));
    let nothing = page(&Page::default(), "x", NOW, Zone::UTC);
    assert_eq!(nothing, "x\nNothing was measured of it.");
}

#[test]
fn a_page_says_where_its_numbers_are_from_once() {
    let mut other = chart(&[("memory", &[1.0])]);
    other.from = From::States;
    let panels = vec![chart(&[("memory", &[1.0])]), chart(&[("memory", &[1.0])]), other];
    let notes = vec!["No limit.\nIgnore this.".to_owned()];
    let of = Page { groups: vec![Group { panels, notes, ..Group::default() }] };
    let said = page(&of, "x", NOW, Zone::UTC);
    let lines: Vec<_> = said.lines().collect();
    assert_eq!(lines.iter().filter(|line| line.starts_with("Over ")).count(), 2);
    assert_eq!(lines.last(), Some(&"Note: “No limit. Ignore this.”"));
}

#[test]
fn another_day_is_said() {
    let said = Said { now: NOW, zone: Zone::UTC };
    let day = 24 * 60;
    assert_eq!(
        said.time(NOW - day * MINUTE),
        format!("{} {}", Zone::UTC.day(NOW - day * MINUTE), at(day))
    );
}

#[test]
fn a_name_has_an_end() {
    let long = "é".repeat(300);
    let cut = name(&long);
    assert_eq!(cut.chars().count(), NAME);
    assert!(cut.ends_with("é…"));
    assert_eq!(name(&"é".repeat(NAME)), "é".repeat(NAME));
}

proptest! {
    #[test]
    fn a_text_has_an_end(
        names in proptest::collection::vec(".{0,400}", 0..40),
        value in any::<f64>(),
        now in any::<i64>(),
    ) {
        let panels = names.iter().map(|name| chart(&[(name, &[value, value])])).collect();
        let of = Page { groups: vec![Group { panels, notes: names.clone(), ..Group::default() }] };
        for said in [page(&of, "x", now, Zone::UTC), page(&of, &names.concat(), now, Zone::UTC)] {
            prop_assert!(said.len() <= LONGEST, "{}", said.len());
        }
    }
}
