//! What a right click offers, by the pointer and by the keyboard.

use gpui::{
    ClipboardItem, Entity, Modifiers, MouseButton, Pixels, Point, TestAppContext,
    VisualTestContext, point, px,
};
use overterm_syntax::Language;
use serde_json::json;

use super::serving::{Bench, until};
use super::{of_text, select, shown};
use crate::{EditorPane, Options, Shape, VimMemory};

const TEXT: &str = "fn one() {}\nfn two() {}\n";

fn rust() -> Options {
    Options { language: Language::named("rust"), ..Options::default() }
}

/// In the middle of the letter at `place`.
fn at(pane: &Entity<EditorPane>, place: usize, cx: &mut VisualTestContext) -> Point<Pixels> {
    let line = pane.read_with(cx, |pane, cx| pane.line_at(place, cx)).unwrap();
    line.origin + point(px(2.), line.size.height / 2.)
}

fn right_click(at: Point<Pixels>, cx: &mut VisualTestContext) {
    cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::none());
}

fn rows(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> Option<Vec<String>> {
    pane.read_with(cx, |pane, _| pane.menu_rows())
}

/// The titles of those that can be done, and the chosen one's sign.
fn can(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> Vec<String> {
    let rows = rows(pane, cx).expect("no menu").into_iter();
    let rows = rows.filter(|row| !row.starts_with('('));
    rows.map(|row| row.split('|').next().unwrap().to_owned()).collect()
}

#[gpui::test]
fn it_is_about_what_was_clicked(cx: &mut TestAppContext) {
    let (pane, cx) = of_text(TEXT, rust(), cx);
    let two = at(&pane, 16, cx);
    right_click(two, cx);
    assert_eq!(shown(&pane, cx), "fn one() {}\nfn t|wo() {}\n");
    let keys = if cfg!(target_os = "macos") {
        [
            "F12", "⇧F12", "⇧⌘O", "F2", "⌥⇧F", "⌘/", "›", "", "", "", "", "⇧⌘S", "", "", "", "",
            "⌘X", "⌘C", "⌘V", "⌘A",
        ]
    } else {
        let format = if cfg!(windows) { "Alt+Shift+F" } else { "Ctrl+Shift+I" };
        let (symbol, comment) = ("Ctrl+Shift+O", "Ctrl+/");
        let [cut, copy, paste, all] = ["Ctrl+X", "Ctrl+C", "Ctrl+V", "Ctrl+A"];
        [
            "F12",
            "Shift+F12",
            symbol,
            "F2",
            format,
            comment,
            "›",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            cut,
            copy,
            paste,
            all,
        ]
    };
    let titles = [
        ("Go to Definition", false),
        ("Find All References", false),
        ("Go to Symbol in File…", true),
        ("Rename Symbol…", false),
        ("Format Document", false),
        ("Toggle Line Comment", true),
        ("Folding", true),
        ("Show Old Lines", false),
        ("Revert Hunk", false),
        ("Show Line’s Last Commit", false),
        ("Ask an Agent to Fix Problems…", false),
        ("Save As…", false),
        ("Open With…", false),
        ("Run…", false),
        ("Copy Link for Notes", false),
        ("Notes Mentioning This File", false),
        ("Cut", false),
        ("Copy", false),
        ("Paste", true),
        ("Select All", true),
    ];
    let row = |((title, can), key): ((&str, bool), &str)| match can {
        true => format!("{title}|{key}"),
        false => format!("({title}|{key})"),
    };
    let all: Vec<_> = titles.into_iter().zip(keys).map(row).collect();
    assert_eq!(rows(&pane, cx), Some(all));
    // A click on the comment's row.
    let comment = two + point(px(40.), px(4. + 24. * 5.5 + 9.));
    cx.simulate_click(comment, Modifiers::none());
    assert_eq!(rows(&pane, cx), None);
    assert_eq!(shown(&pane, cx), "fn one() {}\n// fn t|wo() {}\n");
    cx.simulate_input("x");
    assert_eq!(shown(&pane, cx), "fn one() {}\n// fn tx|wo() {}\n");
}

#[gpui::test]
fn what_is_selected_stays(cx: &mut TestAppContext) {
    let (pane, cx) = of_text(TEXT, rust(), cx);
    select(&pane, &[3..6], cx);
    let one = at(&pane, 4, cx);
    right_click(one, cx);
    assert_eq!(shown(&pane, cx), "fn «one»() {}\nfn two() {}\n");
    assert_eq!(
        can(&pane, cx),
        [
            "Go to Symbol in File…",
            "Toggle Line Comment",
            "Folding",
            "Cut",
            "Copy",
            "Paste",
            "Select All"
        ]
    );
    // By its letter, and another time to the next one with it.
    cx.simulate_keystrokes("c c enter");
    assert_eq!(rows(&pane, cx), None);
    let copied = cx.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()));
    assert_eq!(copied.as_deref(), Some("one"));
    assert_eq!(shown(&pane, cx), "fn «one»() {}\nfn two() {}\n");
    right_click(one, cx);
    cx.simulate_keystrokes("c space");
    assert_eq!(shown(&pane, cx), "fn |() {}\nfn two() {}\n");
    // The end, and what comes before it; around, and past what can't be done.
    let end = at(&pane, 3, cx);
    right_click(end, cx);
    cx.simulate_keystrokes("end up enter");
    assert_eq!(shown(&pane, cx), "fn one|() {}\nfn two() {}\n");
    right_click(end, cx);
    cx.simulate_keystrokes("up down");
    assert_eq!(can(&pane, cx)[0], ">Go to Symbol in File…");
}

#[gpui::test]
fn it_goes_and_the_text_has_the_keyboard(cx: &mut TestAppContext) {
    let (pane, cx) = of_text(TEXT, rust(), cx);
    let two = at(&pane, 16, cx);
    right_click(two, cx);
    // Nothing is chosen, so nothing is done.
    cx.simulate_keystrokes("enter");
    assert!(rows(&pane, cx).is_some());
    cx.simulate_keystrokes("escape");
    assert_eq!(rows(&pane, cx), None);
    cx.simulate_input("x");
    assert_eq!(shown(&pane, cx), "fn one() {}\nfn tx|wo() {}\n");
    // A click elsewhere is one there too, and a right one shows it there.
    right_click(two, cx);
    let one = at(&pane, 4, cx);
    cx.simulate_click(one, Modifiers::none());
    assert_eq!(rows(&pane, cx), None);
    assert_eq!(shown(&pane, cx), "fn o|ne() {}\nfn txwo() {}\n");
    right_click(two, cx);
    right_click(one, cx);
    assert!(rows(&pane, cx).is_some());
    assert_eq!(shown(&pane, cx), "fn o|ne() {}\nfn txwo() {}\n");
    // Another takes the keyboard, which is only told in the window in front.
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    pane.update_in(cx, |pane, window, cx| pane.find(window, cx));
    cx.run_until_parked();
    assert_eq!(rows(&pane, cx), None);
    cx.simulate_input("one");
    assert_eq!(shown(&pane, cx).replace(['«', '»', '|'], ""), "fn one() {}\nfn txwo() {}\n");
}

#[gpui::test]
fn by_the_keyboard(cx: &mut TestAppContext) {
    let options = Options { read_only: true, ..rust() };
    let (pane, cx) = of_text(TEXT, options, cx);
    select(&pane, &[3..6], cx);
    cx.simulate_keystrokes("shift-f10");
    // The first that can be done is chosen; nothing that writes can be.
    assert_eq!(can(&pane, cx), [">Go to Symbol in File…", "Folding", "Copy", "Select All"]);
    cx.simulate_keystrokes("s enter");
    assert_eq!(shown(&pane, cx), "«fn one() {}\nfn two() {}\n»");
}

/// Vim's keys are the menu's while it is there.
#[gpui::test]
fn with_vim(cx: &mut TestAppContext) {
    let options = Options { vim: Some(VimMemory::default()), ..rust() };
    let (pane, cx) = of_text(TEXT, options, cx);
    cx.write_to_clipboard(ClipboardItem::new_string("p".into()));
    let one = at(&pane, 3, cx);
    right_click(one, cx);
    cx.simulate_keystrokes("x d d j p");
    assert_eq!(can(&pane, cx)[3], ">Paste");
    cx.simulate_keystrokes("enter");
    assert_eq!(shown(&pane, cx).replace('|', ""), "fn pone() {}\nfn two() {}\n");
    cx.simulate_keystrokes("d d");
    assert_eq!(shown(&pane, cx).replace('|', ""), "fn two() {}\n");
}

/// One line has only what every field has.
#[gpui::test]
fn in_a_line(cx: &mut TestAppContext) {
    let (pane, cx) = of_text("one", Options { shape: Shape::Line, ..Options::default() }, cx);
    let one = at(&pane, 1, cx);
    right_click(one, cx);
    let titles: Vec<_> = rows(&pane, cx).unwrap();
    assert_eq!(titles.len(), 4, "{titles:?}");
    cx.simulate_keystrokes("s enter");
    assert_eq!(shown(&pane, cx), "«one»");
}

#[gpui::test]
fn a_server_makes_more_of_it(cx: &mut TestAppContext) {
    let bench = Bench::answering(|bench| {
        let start = json!({"line": 0, "character": 5});
        let range = json!({"start": start, "end": start});
        json!({"textDocument/definition": {"uri": bench.uri("a.go"), "range": range}})
    });
    let (pane, cx) = bench.open("a.go", "func One() {}\nvar a = One\n", bench.options(), cx);
    let one = at(&pane, 23, cx);
    right_click(one, cx);
    assert_eq!(can(&pane, cx)[..4].join(", "), GO.join(", "));
    cx.simulate_keystrokes("g enter");
    until("it is there", cx, |cx| shown(&pane, cx).starts_with("func |One"));
}

const GO: [&str; 4] =
    ["Go to Definition", "Find All References", "Go to Symbol in File…", "Rename Symbol…"];
