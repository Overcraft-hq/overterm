//! What a person sets while a file is open.

use gpui::TestAppContext;
use overterm_syntax::Language;

use super::changes::dispatch;
use super::folding::hidden;
use super::marks::{BEFORE, NAME, UNDO, committed, idle, marks};
use super::serving::{Bench, until};
use super::{of_text, select, shown};
use crate::{Options, VimMemory, Wraps};

/// Nothing of the text or of where one is in it changes with them, and each is
/// back to what it was.
#[gpui::test]
fn an_open_file_takes_them_at_once(cx: &mut TestAppContext) {
    let text = format!("fn a() {{\n\tb\n}}\n{}\n", "long ".repeat(200));
    let options = Options { language: Language::named("rust"), ..Options::default() };
    let (pane, cx) = of_text(&text, options.clone(), cx);
    dispatch("editor.foldAll", cx);
    let at = text.find("long").unwrap();
    select(&pane, &[at..at + 4], cx);
    cx.simulate_input("wide");
    let was = shown(&pane, cx);
    // How far in the tab puts the letter after it, in columns of a letter.
    let width = |cx: &mut gpui::VisualTestContext| {
        dispatch("editor.unfoldAll", cx);
        pane.read_with(cx, |pane, cx| {
            let at = |byte| pane.line_at(byte, cx).unwrap().left();
            let letter = at(1) - at(0);
            ((at(text.find('b').unwrap()) - at(0)) / letter).round() as usize
        })
    };
    assert_eq!(hidden(&pane, cx), [1]);
    let wanted = Options {
        vim: Some(VimMemory::default()),
        tab_width: 8,
        wraps: Wraps::Always,
        indent_guides: false,
        relative_line_numbers: true,
        ..options.clone()
    };
    let prefer = |wanted: &Options, cx: &mut gpui::VisualTestContext| {
        pane.update_in(cx, |pane, window, cx| pane.prefer(wanted, window, cx));
        cx.run_until_parked();
    };
    prefer(&wanted, cx);
    assert_eq!((hidden(&pane, cx), shown(&pane, cx)), (vec![1], was.clone()));
    pane.read_with(cx, |pane, _| assert!(pane.vim_mode().is_some() && pane.wraps));
    assert_eq!(width(cx), 8);
    // Vim's keys are heard: the text has the keyboard still.
    cx.simulate_keystrokes("x u");
    assert_eq!(super::changes::text(&pane, cx), was.replace('|', ""));
    prefer(&options, cx);
    pane.read_with(cx, |pane, _| assert!(pane.vim_mode().is_none() && !pane.wraps));
    assert_eq!(width(cx), 4);
    // What was typed before all that is undone.
    cx.simulate_keystrokes(UNDO);
    assert_eq!(super::changes::text(&pane, cx), text);
}

/// A save that is under way ends as it would have.
#[gpui::test]
fn not_in_the_way_of_a_save(cx: &mut TestAppContext) {
    let files = super::disk::Files::new();
    let path = files.write("a.txt", "a\tb\n");
    let (pane, cx) = super::of_file(&path, &files.platform, cx);
    cx.simulate_input("x");
    let saved = pane.update_in(cx, |pane, window, cx| {
        let saved = pane.save(window, cx);
        pane.prefer(&Options { tab_width: 8, ..Options::default() }, window, cx);
        saved
    });
    cx.run_until_parked();
    assert_eq!(futures::FutureExt::now_or_never(saved), Some(true));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "xa\tb\n");
    let view =
        |cx: &mut gpui::VisualTestContext| pane.read_with(cx, |pane, _| pane.view.entity_id());
    let before = view(cx);
    cx.executor().advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    assert_ne!(view(cx), before, "it is as wide as before");
}

#[gpui::test]
fn gits_marks_come_and_go(cx: &mut TestAppContext) {
    let Some(checkout) = committed(BEFORE) else { return };
    let options = checkout.options();
    let (pane, cx) = checkout.open(NAME, options.clone(), cx);
    select(&pane, &[0..0], cx);
    cx.simulate_input("x");
    idle(&pane, cx);
    assert_eq!(marks(&pane, cx), "~0..1");
    let without = Options { git_marks: false, ..options.clone() };
    pane.update_in(cx, |pane, window, cx| pane.prefer(&without, window, cx));
    cx.run_until_parked();
    assert_eq!(marks(&pane, cx), "");
    pane.update_in(cx, |pane, window, cx| pane.prefer(&options, window, cx));
    idle(&pane, cx);
    assert_eq!(marks(&pane, cx), "~0..1");
}

#[gpui::test]
fn servers_end_and_begin(cx: &mut TestAppContext) {
    let bench = Bench::new(&[]);
    let (pane, cx) = bench.open("a.go", "a bad one\n", bench.options(), cx);
    let without = Options { servers: None, ..bench.options() };
    pane.update_in(cx, |pane, window, cx| pane.prefer(&without, window, cx));
    until("closed", cx, |_| bench.told("textDocument/didClose") == 1);
    pane.update_in(cx, |pane, window, cx| pane.prefer(&bench.options(), window, cx));
    until("opened again", cx, |_| bench.told("textDocument/didOpen") == 2);
}
