//! Going somewhere while the view doesn't know yet how many rows the lines
//! above take: it wraps for some milliseconds a frame.

use std::time::Duration;

use gpui::{Entity, ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext, point, px, size};

use super::{of_text, select, with};
use crate::{EditorPane, Look, Options, VimMemory};

/// Lines of `line`, of some 100 KB each `hundreds`.
fn text(line: &str, hundreds: usize) -> String {
    (0..)
        .map(|at| format!("{at:06} {line}\n"))
        .scan(0, |all, line| {
            *all += line.len();
            (*all < hundreds * 100_000).then_some(line)
        })
        .collect()
}

const SHORT: &str = "a line";
/// Which takes some rows, and more of them the narrower the window.
const LONG: &str = "a line that goes on for a while, past what a window of some width shows of it, \
    and with letters like ş, ğ and é in it, so that the view has something to measure in each of \
    the many lines that there are of it before it knows how high all of the text is by now";

/// Frames, until the view has all of the text and has wrapped it.
pub(super) fn settle(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) {
    let (mut last, mut same) = (0, 0);
    while same < 5 {
        cx.executor().advance_clock(Duration::from_millis(1));
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        let rows = pane.read_with(cx, |pane, cx| {
            let is_whole = pane.filling.is_none();
            is_whole.then(|| pane.view.read(cx).display_map().display_row_count())
        });
        same = if rows == Some(last) { same + 1 } else { 0 };
        last = rows.unwrap_or(0);
    }
}

/// Where the caret's row is on the screen, in rows from its top, and how many
/// there are.
fn caret(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> (f64, f64) {
    pane.read_with(cx, |pane, cx| {
        let view = pane.view.read(cx);
        let line = f64::from(f32::from(view.line_height().expect("drawn")));
        let row = view.display_map().offset_to_display_row(pane.selections(cx)[0].start, false);
        let seen = f64::from(f32::from(view.input_bounds().size.height));
        (row as f64 + view.scroll_y_f64() / line, seen / line)
    })
}

#[track_caller]
fn assert_seen(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) {
    let (row, rows) = caret(pane, cx);
    assert!(-0.1 < row && row + 1. < rows + 0.1, "row {row} of the {rows} on the screen");
}

#[gpui::test]
fn a_line_is_a_row_from_the_first_frame_on(cx: &mut TestAppContext) {
    let (pane, cx) = of_text(&text(SHORT, 1), Options::default(), cx);
    pane.read_with(cx, |pane, cx| {
        let lines = overterm_text::position::lines(pane.text());
        assert_eq!(pane.view.read(cx).display_map().display_row_count(), lines);
    });
}

#[gpui::test]
fn a_place_that_is_gone_to_at_once(cx: &mut TestAppContext) {
    for line in [SHORT, LONG] {
        let (pane, cx) = of_text(&text(line, 7), Options::default(), cx);
        select(&pane, &[650_000..650_000], cx);
        settle(&pane, cx);
        assert_seen(&pane, cx);
    }
}

#[gpui::test]
fn before_the_first_frame(cx: &mut TestAppContext) {
    for at in [100_000, 650_000] {
        let text = text(LONG, 7);
        let (pane, cx) = with(cx, |window, cx| {
            let options = Options::default();
            let mut pane = EditorPane::with_text(text, options, Look::default(), window, cx);
            pane.select(&[at..at], cx);
            pane
        });
        settle(&pane, cx);
        assert_seen(&pane, cx);
    }
}

/// The view knows how high the text is from its last frame.
#[gpui::test]
fn what_is_pasted_is_seen_to_its_end(cx: &mut TestAppContext) {
    let (pane, cx) = of_text("one\ntwo\n", Options::default(), cx);
    select(&pane, &[8..8], cx);
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("a line\n".repeat(500)));
    cx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-v" } else { "ctrl-v" });
    pane.read_with(cx, |pane, cx| assert_eq!(pane.selections(cx), [3508..3508]));
    settle(&pane, cx);
    assert_seen(&pane, cx);
}

#[gpui::test]
fn when_the_width_has_just_changed(cx: &mut TestAppContext) {
    let (pane, cx) = of_text(&text(LONG, 8), Options::default(), cx);
    settle(&pane, cx);
    for (width, at) in [(500., 780_000), (1500., 400_000), (700., 600_000)] {
        cx.simulate_resize(size(px(width), px(800.)));
        select(&pane, &[at..at], cx);
        settle(&pane, cx);
        assert_seen(&pane, cx);
    }
}

#[gpui::test]
fn vim_scrolls_when_the_width_has_just_changed(cx: &mut TestAppContext) {
    let options = Options { vim: Some(VimMemory::default()), ..Options::default() };
    let (pane, cx) = of_text(&text(LONG, 8), options, cx);
    settle(&pane, cx);
    for (width, line, keys) in [(500., 2700, "z t"), (1500., 1500, "z b"), (700., 2200, "z z")] {
        cx.simulate_resize(size(px(width), px(800.)));
        for key in line.to_string().chars() {
            cx.simulate_keystrokes(&key.to_string());
        }
        cx.simulate_keystrokes("g g");
        cx.simulate_keystrokes(keys);
        settle(&pane, cx);
        let (row, rows) = caret(&pane, cx);
        let wanted = match keys {
            "z t" => 0.,
            "z b" => rows - 1.,
            _ => (rows - 1.) / 2.,
        };
        assert!((row - wanted).abs() < 0.1, "{keys}: row {row} of {rows}, not {wanted}");
    }
}

/// Whoever scrolls meanwhile isn't taken back to where it was going.
#[gpui::test]
fn the_wheel_has_the_last_word(cx: &mut TestAppContext) {
    let (pane, cx) = of_text(&text(LONG, 8), Options::default(), cx);
    settle(&pane, cx);
    cx.simulate_resize(size(px(500.), px(800.)));
    select(&pane, &[600_000..600_000], cx);
    cx.simulate_event(ScrollEvent {
        position: point(px(200.), px(200.)),
        delta: ScrollDelta::Lines(point(0., 200.)),
        ..Default::default()
    });
    pane.read_with(cx, |pane, _| assert!(pane.aim.get().is_none()));
    settle(&pane, cx);
    let (row, rows) = caret(&pane, cx);
    assert!(row > rows, "row {row} of the {rows} on the screen");
}

/// Nor by the find bar, which holds the first lines under it while they are
/// seen, and marks others with each step.
#[gpui::test]
fn the_wheel_goes_on_with_the_find_bar_open(cx: &mut TestAppContext) {
    let (pane, cx) = of_text(&"let a = 1;\n".repeat(400), Options::default(), cx);
    cx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-f" } else { "ctrl-f" });
    cx.simulate_input("let");
    super::finding::settle(cx);
    settle(&pane, cx);
    let mut tops = Vec::new();
    for _ in 0..5 {
        cx.simulate_event(ScrollEvent {
            position: point(px(200.), px(200.)),
            delta: ScrollDelta::Lines(point(0., -20.)),
            ..Default::default()
        });
        settle(&pane, cx);
        let top = |pane: &crate::EditorPane, cx: &gpui::App| {
            pane.view.read(cx).visible_row_range().map_or(0, |rows| rows.start)
        };
        tops.push(pane.read_with(cx, top));
    }
    assert!(tops[0] > 0 && tops.windows(2).all(|two| two[0] < two[1]), "{tops:?}");
}
