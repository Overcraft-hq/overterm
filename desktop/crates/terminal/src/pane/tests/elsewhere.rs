//! A pane that goes from one window to another.

use super::*;

/// Shows the pane in a second window, as an app that moves its tab does.
fn go(pane: &Pane, from: &mut VisualTestContext, cx: &mut TestAppContext) -> VisualTestContext {
    let other = cx.add_empty_window().clone();
    let mut other = other;
    from.update(|window, cx| {
        pane.update(cx, |pane, cx| pane.leave_window(window, cx));
        window.replace_root(cx, |_, _| Nothing);
    });
    let root = pane.clone();
    other.update(|window, cx| {
        window.replace_root(cx, |_, _| Root(root));
        pane.update(cx, |pane, cx| pane.enter_window(window, cx));
        window.focus(&pane.focus_handle(cx), cx);
        window.activate_window();
    });
    other.run_until_parked();
    other
}

struct Nothing;

impl Render for Nothing {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

fn opened(cx: &mut TestAppContext) -> (Pane, VisualTestContext) {
    let (pane, cx) = open(cx);
    (pane, cx.clone())
}

#[gpui::test]
fn it_is_drawn_and_typed_in_where_it_is_now(cx: &mut TestAppContext) {
    let (pane, mut first) = opened(cx);
    feed(&pane, "\x1b[?1004hhello", &mut first);
    written(&pane, &mut first);
    let mut second = go(&pane, &mut first, cx);
    second.simulate_resize(gpui::size(px(400.), px(200.)));
    feed(&pane, " there", &mut second);
    let frames = pane.update(&mut second, |pane, _| pane.stats().frames);
    feed(&pane, "!", &mut second);
    pane.update(&mut second, |pane, _| {
        assert!(pane.stats().frames > frames, "it isn't drawn any more");
        assert!(pane.text().starts_with("hello there!"));
    });
    // The keyboard went from one window to the other, and the program heard.
    assert_eq!(written(&pane, &mut second), "\x1b[O\x1b[I");
    second.simulate_keystrokes("x");
    assert_eq!(written(&pane, &mut second), "x");
    // The first window has no more to say of it, not even as it closes.
    first.deactivate_window();
    first.update(|window, _| window.remove_window());
    second.run_until_parked();
    assert_eq!(written(&pane, &mut second), "");
    second.simulate_keystrokes("y");
    assert_eq!(written(&pane, &mut second), "y");
    // The one it is in does.
    second.deactivate_window();
    assert_eq!(written(&pane, &mut second), "\x1b[O");
}

#[gpui::test]
fn its_find_bar_goes_with_it(cx: &mut TestAppContext) {
    let (pane, mut first) = opened(cx);
    feed(&pane, "one two one", &mut first);
    first.dispatch_action(edit::Find);
    first.simulate_input("two");
    assert_eq!(counted(&pane, &mut first).0, 1);
    let mut second = go(&pane, &mut first, cx);
    assert_eq!(counted(&pane, &mut second).0, 1);
    second.dispatch_action(edit::Find);
    second.simulate_input("one");
    assert_eq!(counted(&pane, &mut second).0, 2);
    second.simulate_keystrokes("escape");
    pane.update(&mut second, |pane, _| assert!(pane.matches().is_none()));
    second.simulate_keystrokes("x");
    assert_eq!(written(&pane, &mut second), "x");
}

/// What was under way in the first window ends there.
#[gpui::test]
fn it_lets_go_of_the_mouse_and_of_what_is_composed(cx: &mut TestAppContext) {
    let (pane, mut first) = opened(cx);
    feed(&pane, "text\x1b[?1000h\x1b[?1006h", &mut first);
    let at = cell(&pane, 1, 0, &mut first);
    let none = gpui::Modifiers::none();
    first.simulate_mouse_down(at, gpui::MouseButton::Left, none);
    assert!(written(&pane, &mut first).ends_with('M'));
    first.update(|window, cx| {
        pane.update(cx, |pane, cx| pane.compose("^", None, window, cx));
    });
    let mut second = go(&pane, &mut first, cx);
    let said = written(&pane, &mut second);
    assert!(said.starts_with("\x1b[<0;") && said.ends_with('m'), "{said:?}");
    pane.update(&mut second, |pane, _| assert_eq!(pane.composing(), ""));
}

/// Another window read it as it was drawn, which GPUI takes for its window from
/// then on. What follows an answer is done where it was asked all the same: a
/// second question, for one.
#[gpui::test]
fn an_answer_is_for_the_window_that_asked(cx: &mut TestAppContext) {
    let (pane, asked) = open(cx);
    let own = asked.update(|window, _| window.window_handle());
    let question = crate::questions::clipboard_write("vim", "some words");
    let answered = Arc::new(Mutex::new(None));
    let told = Arc::clone(&answered);
    asked.update(|window, cx| {
        pane.update(cx, |pane, cx| {
            pane.question(&question, window, cx, move |_, allowed, window, _| {
                *told.lock().unwrap() = Some((allowed, window.window_handle()));
            });
        });
    });
    let mut cx = asked.cx.clone();
    let reads = pane.clone();
    let other = cx.add_window(move |_, _| Reads(reads));
    cx.run_until_parked();
    let found =
        cx.update(|cx| cx.with_window(pane.entity_id(), |window, _| window.window_handle()));
    assert_eq!(found, Some(other.into()), "GPUI goes by that no more: is this needed?");
    cx.simulate_prompt_answer(question.allow);
    cx.run_until_parked();
    assert_eq!(*answered.lock().unwrap(), Some((true, own)));
}

/// It only looks.
struct Reads(Pane);

impl Render for Reads {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _ = self.0.read(cx).is_asking();
        div()
    }
}
