//! A pane that goes from one window to another: nothing of the text, of its
//! past or of where one was in it is lost.

use gpui::{Entity, Focusable as _, TestAppContext, VisualTestContext, px, size};
use overterm_syntax::Language;

use super::blamed::{asked, rests, said};
use super::changes::{dispatch, press, text};
use super::disk::{Files, look};
use super::folding::hidden;
use super::marks::{commit, marks};
use super::navigating::Checkout;
use super::serving::until;
use super::{Shown, of_file, of_text, select, shown};
use crate::{EditorPane, Options, VimMemory, Wraps};

/// Shows it in a second window, as an app that moves its tab does.
fn go(
    pane: &Entity<EditorPane>,
    from: &mut VisualTestContext,
    wide: f32,
    cx: &mut TestAppContext,
) -> VisualTestContext {
    let mut other = cx.add_empty_window().clone();
    other.simulate_resize(size(px(wide), px(400.)));
    from.update(|window, cx| {
        assert_eq!(pane.read(cx).stays(), None);
        pane.update(cx, |pane, cx| pane.leave_window(window, cx));
        window.remove_window();
    });
    let root = pane.clone();
    other.update(|window, cx| {
        window.replace_root(cx, |_, _| Shown(root));
        pane.update(cx, |pane, cx| pane.enter_window(window, cx));
        window.focus(&pane.focus_handle(cx), cx);
    });
    other.run_until_parked();
    other
}

const UNDO: &str = if cfg!(target_os = "macos") { "cmd-z" } else { "ctrl-z" };
const REDO: &str = if cfg!(target_os = "macos") { "cmd-shift-z" } else { "ctrl-y" };
const SAVE: &str = if cfg!(target_os = "macos") { "cmd-s" } else { "ctrl-s" };

#[gpui::test]
fn what_isnt_saved_and_its_past_go_along(cx: &mut TestAppContext) {
    let files = Files::new();
    let path = files.write("a.rs", "one\ntwo\nthree\n");
    let (pane, inside) = of_file(&path, &files.platform, cx);
    let mut first = inside.clone();
    select(&pane, &[4..7], &mut first);
    first.simulate_input("2");
    first.simulate_keystrokes("enter");
    first.simulate_input("x");
    select(&pane, &[0..3, 6..6], &mut first);
    let before = shown(&pane, &mut first);
    assert_eq!(before, "«one»\n2\n|x\nthree\n");
    let mut second = go(&pane, &mut first, 500., cx);
    assert_eq!(shown(&pane, &mut second), before);
    assert!(pane.read_with(&second, |pane, _| pane.is_unsaved()));
    second.simulate_keystrokes(UNDO);
    second.simulate_keystrokes(UNDO);
    second.simulate_keystrokes(UNDO);
    assert_eq!(shown(&pane, &mut second), "one\n«two»\nthree\n");
    assert!(!pane.read_with(&second, |pane, _| pane.is_unsaved()));
    second.simulate_keystrokes(REDO);
    second.simulate_input("!");
    second.simulate_keystrokes(SAVE);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "one\n2!\nthree\n");
    // It goes on following its file, in the window it is in.
    files.write("a.rs", "zero\none\n2!\nthree\n");
    look(&pane, &mut second);
    assert_eq!(shown(&pane, &mut second), "zero\none\n2!|\nthree\n");
}

#[gpui::test]
fn it_is_seen_from_the_same_line(cx: &mut TestAppContext) {
    // Long lines, broken in both windows and into more rows in the second.
    let line = |at: usize| format!("{at} {}\n", "word ".repeat(30));
    let text: String = (0..400).map(line).collect();
    let options = Options { wraps: Wraps::Always, ..Options::default() };
    let (pane, inside) = of_text(&text, options, cx);
    let mut first = inside.clone();
    first.simulate_resize(size(px(700.), px(400.)));
    let at = text.find("\n200 ").unwrap() + 1;
    select(&pane, &[at..at], &mut first);
    let top = |cx: &mut VisualTestContext| {
        pane.read_with(cx, |pane, cx| {
            pane.view.read(cx).visible_row_range().map_or(0, |rows| rows.start)
        })
    };
    let before = top(&mut first);
    assert!((150..=200).contains(&before), "{before}");
    let mut second = go(&pane, &mut first, 300., cx);
    for _ in 0..5 {
        second.update(|window, _| window.refresh());
        second.run_until_parked();
    }
    assert_eq!(
        (top(&mut second), pane.read_with(&second, |it, cx| it.selections(cx))),
        (before, vec![at..at])
    );
}

#[gpui::test]
fn what_is_folded_and_vims_mode_stay(cx: &mut TestAppContext) {
    let text = "fn a() {\n    b\n    c\n}\n\nfn d() {\n    e\n}\n";
    let options = Options {
        language: Language::named("rust"),
        vim: Some(VimMemory::default()),
        ..Options::default()
    };
    let (pane, inside) = of_text(text, options, cx);
    let mut first = inside.clone();
    first.simulate_keystrokes("z c");
    let at = text.find("e\n").unwrap();
    select(&pane, &[at..at], &mut first);
    first.simulate_keystrokes("v l");
    let mode = |cx: &mut VisualTestContext| pane.read_with(cx, |pane, _| pane.vim_mode());
    let (folded, was, seen) =
        (hidden(&pane, &mut first), mode(&mut first), shown(&pane, &mut first));
    assert_eq!(folded, [1, 2]);
    let mut second = go(&pane, &mut first, 500., cx);
    assert_eq!(hidden(&pane, &mut second), folded);
    assert_eq!((mode(&mut second), shown(&pane, &mut second)), (was, seen));
    // Its keys are pressed in the second window now.
    second.simulate_keystrokes("escape i x escape");
    assert!(pane.read_with(&second, |pane, _| pane.text().to_string()).contains('x'));
    second.simulate_keystrokes("u");
    assert_eq!(pane.read_with(&second, |pane, _| pane.text().to_string()), text);
}

/// What is marked in a view is marked in the next one too.
#[gpui::test]
fn a_merges_conflicts_are_shaded_there_too(cx: &mut TestAppContext) {
    let files = Files::new();
    let path = files.write("a", "<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> cart\n");
    let (pane, inside) = of_file(&path, &files.platform, cx);
    let mut first = inside.clone();
    until("the conflict is read", &mut first, |cx| {
        pane.read_with(cx, |pane, _| pane.merging.conflicts.len()) == 1
    });
    let mut second = go(&pane, &mut first, 500., cx);
    let shaded = |cx: &VisualTestContext| pane.read_with(cx, |pane, _| pane.merging.shaded.get());
    let before = shaded(&second);
    second.update(|window, _| window.refresh());
    second.run_until_parked();
    assert!(shaded(&second) > before, "the view doesn't ask for them");
    assert_eq!(pane.read_with(&second, |pane, _| pane.merging.conflicts.len()), 1);
}

/// A file that isn't there is waited for in the window it is in by then, and
/// made there too.
#[gpui::test]
fn one_that_isnt_there_is_waited_for(cx: &mut TestAppContext) {
    for is_made_here in [false, true] {
        let files = Files::new();
        let path = files.folder.path().join("a.rs");
        let (pane, inside) = of_file(&path, &files.platform, cx);
        let mut first = inside.clone();
        pane.update(&mut first, |pane, cx| pane.go_when_read(|_| vec![4..7], cx));
        let mut second = go(&pane, &mut first, 500., cx);
        assert!(pane.read_with(&second, |pane, _| pane.is_missing()));
        if is_made_here {
            press("make-file", &mut second);
            assert_eq!(shown(&pane, &mut second), "|");
        } else {
            std::fs::write(&path, "one\ntwo\n").unwrap();
            until("it is heard of", &mut second, |cx| text(&pane, cx) == "one\ntwo\n");
            assert_eq!(shown(&pane, &mut second), "one\n«two»\n");
        }
        second.simulate_input("2");
        second.simulate_keystrokes(SAVE);
        let written = std::fs::read_to_string(&path).unwrap();
        assert_eq!(written, if is_made_here { "2" } else { "one\n2\n" });
        std::fs::write(&path, "theirs\n").unwrap();
        until("it is followed there", &mut second, |cx| text(&pane, cx) == "theirs\n");
    }
}

/// What is folded by a mark, and what git said of the line: nobody is asked
/// again.
#[gpui::test]
fn regions_and_who_last_changed_a_line_stay(cx: &mut TestAppContext) {
    let Some(checkout) = Checkout::new() else { return };
    let before = "//#region a\none\n//#endregion\ntwo\n// b\n// c\nthree\n";
    std::fs::write(checkout.file("src/main.rs"), before).unwrap();
    commit(&checkout);
    let (pane, inside) = checkout.open("src/main.rs", checkout.options(), cx);
    let mut first = inside.clone();
    dispatch("editor.foldAll", &mut first);
    let two = before.find("two").unwrap();
    select(&pane, &[two..two], &mut first);
    rests(&pane, &mut first);
    let as_it_is = |cx: &mut VisualTestContext| {
        (hidden(&pane, cx), said(&pane, cx), marks(&pane, cx), asked(&pane, cx))
    };
    let was = as_it_is(&mut first);
    assert_eq!(was, (vec![1, 2, 5], Some("a: one".into()), String::new(), 1));
    let mut second = go(&pane, &mut first, 500., cx);
    assert_eq!(as_it_is(&mut second), was);
    // And they go on there.
    second.simulate_input("x");
    rests(&pane, &mut second);
    let now = (vec![1, 2, 5], Some("Not committed yet".into()), "~3..4".into(), 1);
    assert_eq!(as_it_is(&mut second), now);
    dispatch("editor.unfoldAll", &mut second);
    assert_eq!(hidden(&pane, &mut second), [0usize; 0]);
}

#[gpui::test]
fn what_is_selected_there_can_be_pasted(cx: &mut TestAppContext) {
    let (pane, inside) = of_text("one two", Options::default(), cx);
    let mut first = inside.clone();
    let mut second = go(&pane, &mut first, 500., cx);
    second.simulate_keystrokes("shift-right shift-right");
    second.executor().advance_clock(std::time::Duration::from_secs(1));
    second.run_until_parked();
    let kept = second.update(|_, cx| crate::primary::system::read(cx));
    assert_eq!(kept.as_deref(), Some("on"));
}

struct Reads(Entity<EditorPane>);

impl gpui::Render for Reads {
    fn render(
        &mut self,
        _: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        let _ = self.0.read(cx);
        gpui::div()
    }
}

/// Its tasks are in the window that it is in by then, whichever read it last.
#[gpui::test]
fn its_tasks_have_its_own_window(cx: &mut TestAppContext) {
    let (pane, inside) = of_text("one", Options::default(), cx);
    let mut first = inside.clone();
    let id_of =
        |cx: &mut VisualTestContext| cx.update(|window, _| window.window_handle().window_id());
    let own = |cx: &mut VisualTestContext| {
        let pane = pane.downgrade();
        let task = cx.update(|window, cx| {
            window.spawn(cx, async move |cx| {
                let id = |window: &gpui::Window| window.window_handle().window_id();
                EditorPane::in_window(&pane, cx, |_, window, _| id(window)).unwrap()
            })
        });
        cx.run_until_parked();
        futures::FutureExt::now_or_never(task).unwrap()
    };
    let read = pane.clone();
    cx.add_window(|_, _| Reads(read));
    cx.run_until_parked();
    assert_eq!(own(&mut first), id_of(&mut first));
    let mut second = go(&pane, &mut first, 500., cx);
    let read = pane.clone();
    cx.add_window(|_, _| Reads(read));
    cx.run_until_parked();
    assert_eq!(own(&mut second), id_of(&mut second));
}

/// The find bar closes, and knows what it looked for.
#[gpui::test]
fn what_is_open_over_the_text_closes(cx: &mut TestAppContext) {
    let (pane, inside) = of_text("one two one", Options::default(), cx);
    let mut first = inside.clone();
    let find = if cfg!(target_os = "macos") { "cmd-f" } else { "ctrl-f" };
    first.simulate_keystrokes(find);
    first.simulate_input("two");
    let mut second = go(&pane, &mut first, 500., cx);
    assert!(pane.read_with(&second, |pane, _| pane.search.is_none()));
    second.simulate_input("2");
    assert_eq!(shown(&pane, &mut second), "one 2| one");
    second.simulate_keystrokes(find);
    let asked = pane.read_with(&second, |pane, cx| {
        pane.search.as_ref().unwrap().field.read(cx).text().to_string()
    });
    assert_eq!(asked, "two");
}

/// One in the middle of something stays where it is, and says why.
#[gpui::test]
fn it_says_why_it_cant_go(cx: &mut TestAppContext) {
    let files = Files::new();
    let path = files.write("a", "text\n");
    let (pane, inside) = of_file(&path, &files.platform, cx);
    inside.simulate_input("x");
    let why = |cx: &mut VisualTestContext| pane.read_with(cx, |pane, _| pane.stays());
    assert_eq!(why(inside), None);
    let saved = inside.update(|window, cx| {
        let saved = pane.update(cx, |pane, cx| pane.save(window, cx));
        assert_eq!(pane.read(cx).stays(), Some("is being saved"));
        saved
    });
    saved.detach();
    inside.run_until_parked();
    assert_eq!(why(inside), None);
    // Where to save it is asked in this window.
    dispatch("file.saveAs", inside);
    assert_eq!(why(inside), Some("is being saved"));
    inside.simulate_new_path_selection(|_| None);
    inside.run_until_parked();
    assert_eq!(why(inside), None);
    let read = inside.update(|window, cx| {
        let (path, platform) = (path.clone(), files.platform.clone());
        gpui::AppContext::new(cx, |cx| {
            EditorPane::open(path, &platform, Options::default(), Default::default(), window, cx)
        })
    });
    assert_eq!(read.read_with(inside, |pane, _| pane.stays()), Some("is still being read"));
}
