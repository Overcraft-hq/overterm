//! Which lines are others, against the longest that two texts have in common.

use std::time::Instant;

use overterm_text::{Cancel, ChangedLines, Fingerprint, Rope};
use proptest::prelude::*;

fn changed(before: &str, now: &str) -> Vec<ChangedLines> {
    let of = |text: &str| Fingerprint::of(&Rope::from_str(text));
    of(before).changed_in(&of(now), &Cancel::default()).unwrap()
}

fn said(before: &str, now: &str) -> String {
    let one = |one: ChangedLines| format!("{:?}>{:?}", one.before, one.now);
    changed(before, now).into_iter().map(one).collect::<Vec<_>>().join(" ")
}

#[test]
fn added_changed_and_gone() {
    let before = "a\nb\nc\nd\n";
    assert_eq!(said(before, before), "");
    assert_eq!(said(before, "a\nx\ny\nb\nc\nd\n"), "1..1>1..3");
    assert_eq!(said(before, "a\nB\nc\nd\ne"), "1..2>1..2 4..4>4..5");
    assert_eq!(said(before, "c\nd\n"), "0..2>0..0");
    assert_eq!(said(before, "a\nb\n"), "2..4>2..2");
    assert_eq!(said("", before), "0..0>0..4");
    assert_eq!(said(before, ""), "0..4>0..0");
    // Among the same ones, the last: where it was most likely put.
    assert_eq!(said("}\n}\n", "}\n}\n}\n"), "2..2>2..3");
}

/// Git has `\n` in a file that is written with `\r\n` on Windows.
#[test]
fn what_a_line_ends_with_is_no_change() {
    assert_eq!(said("a\nb\n", "a\r\nb"), "");
    assert_eq!(said("a\n\nb", "a\r\n\r\nb\r\n"), "");
    // But for one that ends nothing.
    assert_eq!(said("a\nb", "a\nb\r"), "1..2>1..2");
    assert_eq!(said("a\rb\n", "ab\n"), "0..1>0..1");
    assert_eq!(said("a\r\n", "a\r\r\n"), "0..1>0..1");
}

#[test]
fn a_text_that_is_another_altogether() {
    let text = |name: &str| (0..60_000).map(|line| format!("{name} {line}\n")).collect::<String>();
    let begun = Instant::now();
    assert_eq!(said(&text("one"), &text("two")), "0..60000>0..60000");
    // The square of the lines would take minutes.
    assert!(begun.elapsed().as_secs() < 20, "{:?}", begun.elapsed());
    let cancel = Cancel::default();
    cancel.cancel();
    let of = |name| Fingerprint::of(&Rope::from_str(&text(name)));
    assert_eq!(of("one").changed_in(&of("two"), &cancel), None);
}

/// How many lines two texts have in common, in order.
fn in_common(a: &[&str], b: &[&str]) -> usize {
    let mut above = vec![0; b.len() + 1];
    for one in a {
        let mut row = vec![0; b.len() + 1];
        for (at, other) in b.iter().enumerate() {
            row[at + 1] = if one == other { above[at] + 1 } else { row[at].max(above[at + 1]) };
        }
        above = row;
    }
    above[b.len()]
}

proptest! {
    #[test]
    fn the_rest_is_the_same_and_no_more_could_be(
        a in proptest::collection::vec("[a-d]?", 0..40),
        b in proptest::collection::vec("[a-d]?", 0..40),
    ) {
        let text = |lines: &[String]| lines.iter().map(|line| format!("{line}\n")).collect::<String>();
        let found = changed(&text(&a), &text(&b));
        let (a, b): (Vec<_>, Vec<_>) =
            (a.iter().map(String::as_str).collect(), b.iter().map(String::as_str).collect());
        let (mut at_a, mut at_b, mut same) = (0, 0, 0);
        for one in found.iter().chain([&ChangedLines {
            before: a.len()..a.len(),
            now: b.len()..b.len(),
        }]) {
            prop_assert!(one.before.start >= at_a && one.now.start >= at_b);
            prop_assert_eq!(&a[at_a..one.before.start], &b[at_b..one.now.start]);
            same += one.before.start - at_a;
            (at_a, at_b) = (one.before.end, one.now.end);
        }
        prop_assert_eq!(same, in_common(&a, &b));
        // In between there is always one that is the same.
        for two in found.windows(2) {
            prop_assert!(two[0].before.end < two[1].before.start);
        }
    }
}
