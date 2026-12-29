//! Whatever is done to it, the view shows what the buffer has: a different
//! text there would be edits made to letters nobody sees.

use std::time::Duration;

use gpui::{Entity, TestAppContext, VisualTestContext};
use overterm_text::{Rope, position};
use proptest::prelude::*;
use proptest::sample::Index;

use super::{LEAVE_THE_TEXT, of_text, take_all_back};
use crate::{Command, EditorPane, Options, Place};

/// What goes wrong first: line endings of all kinds, letters of more than one
/// byte or unit, letters joined to one, brackets and blanks.
fn text() -> impl Strategy<Value = String> {
    let part = prop_oneof![
        4 => "[a-c ]{0,6}",
        3 => Just("\n".to_owned()),
        1 => Just("\r\n".to_owned()),
        1 => Just("\r".to_owned()),
        1 => Just("\u{2028}".to_owned()),
        2 => "[şİığ日本語😀]{1,3}",
        1 => Just("👩‍👩‍👧".to_owned()),
        1 => Just("s\u{327}".to_owned()),
        2 => "[(){}\"\t]{1,3}",
        1 => (100usize..300).prop_map(|count| "ş {\n".repeat(count)),
        2 => Just("\n{\n  a {\n    b\n\n  }\n}\n".to_owned()),
    ];
    proptest::collection::vec(part, 0..12).prop_map(|parts| parts.concat())
}

fn note() -> impl Strategy<Value = String> {
    let part = prop_oneof![
        4 => "[a-c ş*_`~=$%]{0,6}",
        3 => Just("\n".to_owned()),
        1 => Just("\r\n".to_owned()),
        1 => Just("\n```\n".to_owned()),
        1 => Just("---\n".to_owned()),
        2 => "(# |- |- \\[[ x]\\] |> |> \\[!a\\] )",
        2 => "(%%|\n%%\n|\n\n)",
        1 => Just("[[Note#a|b]]".to_owned()),
        1 => Just("[a](b.md) https://x.dev".to_owned()),
    ];
    proptest::collection::vec(part, 0..16).prop_map(|parts| parts.concat())
}

#[derive(Debug, Clone)]
enum Step {
    Type(String),
    /// What an input method has one after another; then what it ends with, or
    /// it is given up, or the text stays as it is.
    Compose(Vec<(String, Index)>, Option<String>, bool),
    /// In place of what the system says, as for an accent chosen by hand.
    TypeAt(Index, Index, String),
    /// A key: one of all that are bound.
    Command(Index),
    Undo,
    Redo,
    Select(Vec<(Index, Index)>),
    /// Someone else's text, in this one's place.
    Outside(String),
    Paste(String),
    Click(Index, Index),
    /// Time goes by, and a long text comes to the view.
    Wait(u8),
}

fn step() -> impl Strategy<Value = Step> {
    let composed = proptest::collection::vec(("[a-zかんşé😀]{0,3}", any::<Index>()), 1..5);
    let ends = proptest::option::of("[漢字şa]{0,2}");
    prop_oneof![
        6 => "[a-zş😀 (){}\"]{1,3}".prop_map(Step::Type),
        4 => (composed, ends, any::<bool>()).prop_map(|(a, b, c)| Step::Compose(a, b, c)),
        1 => (any::<Index>(), any::<Index>(), "[éa]{0,2}")
            .prop_map(|(a, b, c)| Step::TypeAt(a, b, c)),
        12 => any::<Index>().prop_map(Step::Command),
        4 => Just(Step::Undo),
        2 => Just(Step::Redo),
        4 => proptest::collection::vec((any::<Index>(), any::<Index>()), 1..5)
            .prop_map(Step::Select),
        2 => text().prop_map(Step::Outside),
        1 => text().prop_map(Step::Paste),
        1 => (any::<Index>(), any::<Index>()).prop_map(|(a, b)| Step::Click(a, b)),
        4 => (1u8..12).prop_map(Step::Wait),
    ]
}

fn place(text: &Rope, index: &Index) -> usize {
    position::clamp(text, index.index(text.len() + 1))
}

fn take(step: &Step, pane: &Entity<EditorPane>, cx: &mut VisualTestContext) {
    let text = pane.read_with(cx, |pane, _| pane.text().clone());
    let units = |a: &Index, b: &Index| {
        let (a, b) = (a.index(text.len_utf16() + 1), b.index(text.len_utf16() + 1));
        a.min(b)..a.max(b)
    };
    match step {
        Step::Type(text) => cx.simulate_input(text),
        Step::Compose(composed, end, clicks) => cx.update(|window, cx| {
            pane.update(cx, |pane, cx| {
                for (text, caret) in composed {
                    let caret = caret.index(text.encode_utf16().count() + 1);
                    pane.compose(None, text, Some(caret..caret), window, cx);
                }
                if let Some(text) = end {
                    pane.type_text(None, text, window, cx);
                } else if !clicks {
                    pane.end_composing(window, cx);
                }
                // Else what comes next comes in the middle of it.
            });
        }),
        Step::TypeAt(a, b, text) => cx.update(|window, cx| {
            pane.update(cx, |pane, cx| pane.type_text(Some(units(a, b)), text, window, cx));
        }),
        Step::Command(index) => {
            // Not the ones for other parts of the editor: they take the keyboard.
            let command = index.get(Command::all());
            if command.place != Place::Editor && !LEAVE_THE_TEXT.contains(&command.id) {
                let action = command.action();
                cx.update(|window, cx| window.dispatch_action(action, cx));
            }
        }
        Step::Undo => cx.dispatch_action(gpui_base::input::Undo),
        Step::Redo => cx.dispatch_action(gpui_base::input::Redo),
        Step::Select(places) => {
            let places: Vec<_> = places
                .iter()
                .map(|(a, b)| (place(&text, a), place(&text, b)))
                .map(|(a, b)| a.min(b)..a.max(b))
                .collect();
            pane.update(cx, |pane, cx| pane.select(&places, cx));
        }
        Step::Outside(text) => cx.update(|window, cx| {
            pane.update(cx, |pane, cx| pane.set_text(text.as_str(), window, cx));
        }),
        Step::Paste(text) => cx.update(|window, cx| {
            pane.update(cx, |pane, cx| pane.put(text, window, cx));
        }),
        Step::Click(a, b) => {
            let at = |index: &Index, size: usize| gpui::px(index.index(size) as f32);
            let at = gpui::point(at(a, 600), at(b, 400));
            cx.simulate_click(at, gpui::Modifiers::default());
        }
        Step::Wait(time) => {
            for _ in 0..*time {
                cx.executor().advance_clock(Duration::from_millis(1));
                cx.run_until_parked();
            }
        }
    }
    cx.run_until_parked();
}

#[track_caller]
fn agree(pane: &Entity<EditorPane>, cx: &mut VisualTestContext, after: &Step) {
    pane.read_with(cx, |pane, cx| {
        let view = pane.view.read(cx);
        let held = view.text();
        assert_eq!(*held, pane.text().slice(..held.len()), "after {after:?}");
        assert_eq!(held.len() == pane.text().len(), pane.filling.is_none(), "after {after:?}");
        for (one, _) in view.selections() {
            assert_eq!(position::clamp(pane.text(), one.start), one.start, "after {after:?}");
            assert_eq!(position::clamp(pane.text(), one.end), one.end, "after {after:?}");
            let line = position::line(held, one.start);
            assert!(!view.display_map().is_buffer_line_hidden(line), "after {after:?}");
        }
        assert_eq!(view.display_map().folded_ranges(), pane.folds.folded(), "after {after:?}");
    });
}

/// A window each, so no more than take a few seconds: `PROPTEST_CASES=1200` for
/// a long run by hand, of some minutes on one core.
pub(super) fn cases() -> u32 {
    let asked = std::env::var("PROPTEST_CASES").ok();
    asked.and_then(|cases| cases.parse().ok()).unwrap_or(24)
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: cases(),
        failure_persistence: None,
        ..Default::default()
    })]

    #[test]
    fn the_view_shows_what_the_buffer_has(
        first in text(),
        steps in proptest::collection::vec(step(), 1..40),
    ) {
        let mut cx = TestAppContext::single();
        {
            let options = Options {
                language: overterm_syntax::Language::named("rust"),
                ..Options::default()
            };
            let (pane, cx) = of_text(&first, options, &mut cx);
            // So that the test's texts are long ones.
            pane.update(cx, |pane, _| pane.piece = 50);
            for step in &steps {
                take(step, &pane, cx);
                agree(&pane, cx, step);
            }
            // The view keeps no history: ours alone takes it all back.
            cx.update(|window, cx| pane.update(cx, |pane, cx| pane.end_composing(window, cx)));
            take_all_back(&pane, cx, |cx| {
                take(&Step::Undo, &pane, cx);
                agree(&pane, cx, &Step::Undo);
            });
            for _ in 0..10_000 {
                if pane.read_with(cx, |pane, _| pane.filling.is_none()) {
                    break;
                }
                take(&Step::Wait(1), &pane, cx);
            }
            prop_assert!(pane.read_with(cx, |pane, _| pane.filling.is_none()), "never filled");
            agree(&pane, cx, &Step::Wait(1));
            pane.read_with(cx, |pane, _| assert_eq!(*pane.text(), first.as_str()));
        }
        cx.quit();
    }

    /// The same of a note in Live Preview, with what it draws.
    #[test]
    fn a_note_is_drawn_as_what_it_says(
        first in note(),
        steps in proptest::collection::vec(prop_oneof![
            4 => step(),
            1 => note().prop_map(Step::Paste),
            1 => note().prop_map(Step::Outside),
        ], 1..40),
    ) {
        let mut cx = TestAppContext::single();
        {
            let options = Options {
                language: overterm_syntax::Language::named("markdown"),
                ..Options::default()
            };
            let (pane, cx) = of_text(&first, options, &mut cx);
            cx.update(|window, cx| {
                pane.update(cx, |pane, cx| pane.set_live_preview(true, window, cx));
            });
            for step in &steps {
                take(step, &pane, cx);
                agree(&pane, cx, step);
                super::live::agrees(&pane, cx, &format!("after {step:?}"));
            }
            cx.update(|window, cx| pane.update(cx, |pane, cx| pane.end_composing(window, cx)));
            take_all_back(&pane, cx, |cx| {
                take(&Step::Undo, &pane, cx);
                super::live::agrees(&pane, cx, "taken back");
            });
            pane.read_with(cx, |pane, _| assert_eq!(*pane.text(), first.as_str()));
        }
        cx.quit();
    }
}
