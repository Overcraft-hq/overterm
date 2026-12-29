//! A note as Live Preview shows it: its text drawn as what it says, but for
//! the lines somebody is on.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    Entity, Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualTestContext, point, px,
    size,
};
use overterm_notes::live;
use overterm_syntax::Language;

use super::changes::dispatch;
use super::finding::{count, find, settle};
use super::folding::hidden;
use super::{of_text, select, shown};
use crate::{EditorEvent, EditorPane, NoteLink, Options};

const NOTE: &str = "\
# Title
Some **bold** and `code`, see [[Plan#Goals|the plan]].
- [ ] open
- [x] done

---
> said
end
";

const DRAWN: &str = "\
Title
Some bold and code, see the plan.
□ open
✓ done


▎ said
end
";

const UNDO: &str = if cfg!(target_os = "macos") { "cmd-z" } else { "ctrl-z" };
const COPY: &str = if cfg!(target_os = "macos") { "cmd-c" } else { "ctrl-c" };

fn note<'a>(
    text: &str,
    cx: &'a mut TestAppContext,
) -> (Entity<EditorPane>, &'a mut VisualTestContext) {
    let options = Options { language: Language::named("markdown"), ..Options::default() };
    let (pane, cx) = of_text(text, options, cx);
    cx.update(|window, cx| pane.update(cx, |pane, cx| pane.set_live_preview(true, window, cx)));
    let end = text.len();
    select(&pane, &[end..end], cx);
    (pane, cx)
}

fn drawn(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> String {
    pane.read_with(cx, |pane, cx| pane.drawn(cx))
}

/// What the view has is what the text and the places in it make: nothing that
/// was so before.
#[track_caller]
pub(super) fn agrees(pane: &Entity<EditorPane>, cx: &mut VisualTestContext, after: &str) {
    pane.read_with(cx, |pane, cx| {
        let text = pane.text().to_string();
        let selections = pane.selections(cx);
        let lines = live::read(&text);
        let lines = lines.iter().filter(|it| !it.is_touched(&selections));
        let wanted: Vec<_> = lines.flat_map(|it| &it.markup).map(|it| it.range.clone()).collect();
        let view = pane.view.read(cx);
        let has: Vec<_> = view.conceals().iter().map(|it| it.range.clone()).collect();
        assert_eq!(has, wanted, "{after}, of {text:?} at {selections:?}");
    });
}

/// In the middle of the letter at `before`, as it is drawn.
fn letter(pane: &Entity<EditorPane>, before: &str, cx: &mut VisualTestContext) -> Point<Pixels> {
    pane.read_with(cx, |pane, cx| {
        let at = pane.text().to_string().find(before).unwrap();
        let view = pane.view.read(cx);
        let place = view.range_to_bounds(&(at..at)).unwrap();
        place.origin + point(px(3.), view.line_height().unwrap() / 2.)
    })
}

#[gpui::test]
fn markup_is_seen_where_the_caret_is(cx: &mut TestAppContext) {
    let (pane, cx) = note(NOTE, cx);
    assert_eq!(drawn(&pane, cx), DRAWN);
    select(&pane, &[0..0], cx);
    assert_eq!(drawn(&pane, cx), DRAWN.replacen("Title", "# Title", 1));
    // By a key, from line to line.
    cx.simulate_keystrokes("down");
    let line = "Some **bold** and `code`, see [[Plan#Goals|the plan]].";
    let on_it = DRAWN.replacen("Some bold and code, see the plan.", line, 1);
    assert_eq!(drawn(&pane, cx), on_it);
    // Several carets, and what is selected over lines.
    let (open, said) = (NOTE.find("- [ ]").unwrap(), NOTE.find("> said").unwrap());
    select(&pane, &[open..open, said..said], cx);
    assert_eq!(
        drawn(&pane, cx),
        DRAWN.replacen("□ open", "- [ ] open", 1).replacen("▎ said", "> said", 1)
    );
    // One that a command puts beside the caret's own.
    let mark = NOTE.find("- [ ] open").unwrap() + 2;
    select(&pane, &[mark..mark + 1], cx);
    dispatch("editor.selectNext", cx);
    assert!(drawn(&pane, cx).contains("- [ ] open\n- [x] done"));
    select(&pane, &[0..NOTE.len()], cx);
    assert_eq!(drawn(&pane, cx), NOTE);
    // A copy is of the text.
    cx.simulate_keystrokes(COPY);
    assert_eq!(cx.read_from_clipboard().and_then(|it| it.text()).as_deref(), Some(NOTE));
    // As it is written, wherever one is.
    cx.update(|window, cx| pane.update(cx, |it, cx| it.set_live_preview(false, window, cx)));
    select(&pane, &[0..0], cx);
    assert_eq!(drawn(&pane, cx), NOTE);
    assert!(pane.read_with(cx, |pane, cx| pane.drawn_styles(cx).is_empty()));
}

/// No frame has the line as it was before the caret came to it, or left it.
#[gpui::test]
fn it_is_so_in_the_frame_of_the_key(cx: &mut TestAppContext) {
    let (pane, cx) = note(NOTE, cx);
    let place = NOTE.find("open").unwrap();
    let view = pane.read_with(cx, |pane, _| pane.view.clone());
    let frames = Rc::new(RefCell::new(Vec::new()));
    let seen = frames.clone();
    // Whoever draws is told by the view, as this is.
    let watched = pane.clone();
    let _watch = cx.update(|window, cx| {
        window.observe(&view, cx, move |_, window, _| {
            let (seen, pane) = (seen.clone(), watched.clone());
            window.on_next_frame(move |_, cx| seen.borrow_mut().push(pane.read(cx).drawn(cx)));
        })
    });
    // The effects of an update are over before a frame.
    cx.update(|_, cx| pane.update(cx, |pane, cx| pane.select(&[place..place], cx)));
    assert!(drawn(&pane, cx).contains("- [ ] open"));
    cx.update(|window, cx| {
        pane.update(cx, |pane, cx| pane.type_text(None, "**x** ", window, cx));
        assert!(pane.read(cx).drawn(cx).contains("- [ ] **x** open"));
    });
    cx.run_until_parked();
    for frame in frames.borrow().iter() {
        assert!(frame.contains("- [ ] "), "{frame}");
    }
}

#[gpui::test]
fn edits_undo_and_composing_go_on(cx: &mut TestAppContext) {
    let (pane, cx) = note(NOTE, cx);
    // A line above that becomes code changes what all under it are.
    cx.simulate_input("**a** b");
    cx.simulate_keystrokes("enter");
    assert!(drawn(&pane, cx).ends_with("end\na b\n"));
    select(&pane, &[0..0], cx);
    cx.simulate_input("```\n");
    agrees(&pane, cx, "opened");
    assert_eq!(drawn(&pane, cx), pane.read_with(cx, |it, _| it.text().to_string()));
    cx.simulate_keystrokes(UNDO);
    agrees(&pane, cx, "undone");
    assert!(drawn(&pane, cx).ends_with("end\na b\n"));
    // What an input method has so far is on the caret's line.
    let end = pane.read_with(cx, |pane, _| pane.text().len());
    select(&pane, &[end..end], cx);
    cx.update(|window, cx| {
        pane.update(cx, |pane, cx| pane.compose(None, "**か**", Some(1..1), window, cx));
    });
    assert!(drawn(&pane, cx).ends_with("a b\n**か**"));
    assert!(pane.read_with(cx, |pane, cx| pane.view.read(cx).is_composing()));
    cx.update(|window, cx| {
        pane.update(cx, |pane, cx| pane.type_text(None, "**漢**", window, cx));
    });
    cx.simulate_keystrokes("enter");
    assert!(drawn(&pane, cx).ends_with("a b\n漢\n"));
    agrees(&pane, cx, "composed");
}

#[gpui::test]
fn a_press_ticks_opens_or_places_the_caret(cx: &mut TestAppContext) {
    let (pane, cx) = note(NOTE, cx);
    let heard = Rc::new(RefCell::new(Vec::new()));
    let hears = heard.clone();
    cx.update(|_, cx| {
        let hear = move |_, event: &EditorEvent, _: &mut gpui::App| {
            if let EditorEvent::Follow(to) = event {
                hears.borrow_mut().push(to.clone());
            }
        };
        cx.subscribe(&pane, hear).detach();
    });
    let press = |before: &str, cx: &mut VisualTestContext| {
        let at = letter(&pane, before, cx);
        cx.simulate_click(at, Modifiers::default());
    };
    press("- [ ] open", cx);
    assert!(shown(&pane, cx).ends_with("- [x] open\n- [x] done\n\n---\n> said\nend\n|"));
    press("- [x] done", cx);
    assert!(shown(&pane, cx).contains("- [x] open\n- [ ] done\n"));
    cx.simulate_keystrokes(UNDO);
    cx.simulate_keystrokes(UNDO);
    assert_eq!(shown(&pane, cx), format!("{NOTE}|"));
    press("plan]]", cx);
    let anchor = Some("Goals".to_owned());
    let plan = NoteLink::Note { target: "Plan".into(), anchor, is_markdown: false };
    assert_eq!(*heard.borrow(), [plan]);
    assert_eq!(shown(&pane, cx), format!("{NOTE}|"), "the caret stays");
    // Beside the link the press is the caret's, and the line is then written:
    // now a link is letters.
    let see = letter(&pane, "see", cx);
    cx.simulate_click(see, Modifiers::default());
    assert!(shown(&pane, cx).contains("|see [[Plan"));
    assert!(drawn(&pane, cx).contains("see [[Plan#Goals|the plan]]."));
    press("plan]]", cx);
    assert!(shown(&pane, cx).contains("the |plan]]"));
    assert_eq!(heard.borrow().len(), 1);
}

/// The line isn't written out under a button that is down: the pointer would
/// be over other letters, and select up to them.
#[gpui::test]
fn nothing_moves_while_the_button_is_down(cx: &mut TestAppContext) {
    let (pane, cx) = note(NOTE, cx);
    let at = letter(&pane, "and", cx);
    cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
    assert_eq!(drawn(&pane, cx), DRAWN);
    let to = letter(&pane, "see", cx);
    cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
    assert_eq!(drawn(&pane, cx), DRAWN);
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    assert!(shown(&pane, cx).contains("«and `code`, »see"), "{}", shown(&pane, cx));
    assert!(drawn(&pane, cx).contains("Some **bold** and `code`, see [[Plan"));
}

#[gpui::test]
fn a_narrow_window_a_fold_and_a_search_go_on(cx: &mut TestAppContext) {
    let words = "**some words** and ".repeat(12);
    let text = format!("- One\n  - {words}\n- Two\nend\n");
    let (pane, cx) = note(&text, cx);
    cx.simulate_resize(size(px(300.), px(900.)));
    cx.run_until_parked();
    let rows = |cx: &mut VisualTestContext| {
        pane.read_with(cx, |pane, cx| pane.view.read(cx).display_map().wrap_row_count())
    };
    let away = rows(cx);
    select(&pane, &[12..12], cx);
    assert!(rows(cx) > away, "with its markup the line is longer");
    let end = text.len();
    select(&pane, &[end..end], cx);
    assert_eq!(rows(cx), away);
    // What is found is the text, with the markup in it.
    let found = text.find("** and").unwrap();
    pane.update(cx, |pane, cx| pane.select(&[found..found + 6], cx));
    cx.run_until_parked();
    assert!(drawn(&pane, cx).contains("**some words** and"));
    select(&pane, &[0..0], cx);
    dispatch("editor.fold", cx);
    assert_eq!(hidden(&pane, cx), [1]);
    select(&pane, &[end..end], cx);
    agrees(&pane, cx, "folded");
    dispatch("editor.unfoldAll", cx);
    assert_eq!(rows(cx), away);
}

/// The bar finds what is written, and a match that is hidden, wholly or in part,
/// is seen once it is gone to.
#[gpui::test]
fn a_match_in_hidden_markup_is_seen(cx: &mut TestAppContext) {
    let text = "a **bold** word\n[plan](far/bold.md)\n%%\n\nold **bold** one\n%%\n*end*\n";
    let (pane, cx) = note(text, cx);
    let clean = "a bold word\nplan\n\n\n\n\nend\n";
    assert_eq!(drawn(&pane, cx), clean);
    select(&pane, &[0..0], cx);
    find(&pane, "bold", cx);
    assert_eq!(count(&pane, cx), "1/3");
    assert_eq!(drawn(&pane, cx), clean.replacen("a bold", "a **bold**", 1));
    // In a link's address, which nobody sees; then in a comment over lines.
    cx.simulate_keystrokes("enter");
    assert!(shown(&pane, cx).contains("[plan](far/«bold».md)"));
    assert_eq!(drawn(&pane, cx), clean.replacen("plan", "[plan](far/bold.md)", 1));
    cx.simulate_keystrokes("enter");
    let comment = "%%\n\nold **bold** one\n%%";
    assert_eq!(drawn(&pane, cx), clean.replacen("\n\n\n\n\n", &format!("\n{comment}\n"), 1));
    // Across the markup and the words, in the letters of the text.
    cx.simulate_keystrokes("escape");
    select(&pane, &[text.len()..text.len()], cx);
    assert_eq!(drawn(&pane, cx), clean);
    find(&pane, "a **b", cx);
    settle(cx);
    assert!(shown(&pane, cx).starts_with("«a **b»old**"));
    assert!(drawn(&pane, cx).starts_with("a **bold** word\nplan"));
    agrees(&pane, cx, "found");
    cx.simulate_keystrokes("escape");
    // Two in one comment, the second to the line under it.
    let (first, second) = (text.find("%%").unwrap(), text.find("old **").unwrap());
    select(&pane, &[first..first, second..text.find("*end").unwrap()], cx);
    agrees(&pane, cx, "two in one");
}

/// It is drawn so in the next window too, and a long text only as it is
/// written.
#[gpui::test]
fn it_goes_along_and_leaves_long_texts(cx: &mut TestAppContext) {
    let (pane, cx) = note(NOTE, cx);
    cx.update(|window, cx| {
        pane.update(cx, |pane, cx| {
            pane.leave_window(window, cx);
            pane.enter_window(window, cx);
        });
    });
    cx.run_until_parked();
    assert_eq!(drawn(&pane, cx), DRAWN);
    let long = "a **b**\n".repeat(60_000);
    cx.update(|window, cx| pane.update(cx, |pane, cx| pane.set_text(long, window, cx)));
    cx.run_until_parked();
    assert!(pane.read_with(cx, |pane, cx| pane.view.read(cx).conceals().is_empty()));
    cx.update(|window, cx| pane.update(cx, |pane, cx| pane.set_text(NOTE, window, cx)));
    cx.run_until_parked();
    agrees(&pane, cx, "short again");
    assert!(pane.read_with(cx, |pane, cx| !pane.view.read(cx).conceals().is_empty()));
}
