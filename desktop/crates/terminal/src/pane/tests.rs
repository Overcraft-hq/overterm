//! The view in GPUI's test window: a screen that is fed, and what the pane
//! would have written to a program.

use super::*;
use gpui::{TestAppContext, TouchPhase, VisualTestContext};
use overterm_platform::secure_input::SecureInput;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

type Pane = Entity<TerminalPane>;

fn open(cx: &mut TestAppContext) -> (Pane, &mut VisualTestContext) {
    let window = cx.add_empty_window();
    let pane = window.update(|window, cx| {
        let settings = TerminalSettings { copy_on_select: true, ..TerminalSettings::default() };
        TerminalPane::scripted(settings, window, cx).unwrap()
    });
    let root = pane.clone();
    window.update(|window, cx| {
        window.replace_root(cx, |_, _| Root(root));
        window.focus(&pane.focus_handle(cx), cx);
        window.activate_window();
    });
    window.run_until_parked();
    window.simulate_resize(gpui::size(px(800.), px(400.)));
    window.run_until_parked();
    (pane, window)
}

struct Root(Pane);

impl Render for Root {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.0.clone())
    }
}

fn feed(pane: &Pane, text: &str, cx: &mut VisualTestContext) {
    cx.update(|window, cx| pane.update(cx, |pane, cx| pane.feed(text.as_bytes(), window, cx)));
    cx.run_until_parked();
}

/// What was written since the last time this was asked.
fn written(pane: &Pane, cx: &mut VisualTestContext) -> String {
    cx.run_until_parked();
    let bytes = pane.update(cx, |pane, _| pane.written.take());
    String::from_utf8_lossy(&bytes).into_owned()
}

/// The middle of a cell, a little to the left of it.
fn cell(pane: &Pane, col: u16, row: u16, cx: &mut VisualTestContext) -> gpui::Point<Pixels> {
    pane.update(cx, |pane, _| {
        let metrics = pane.inks.as_ref().unwrap().metrics;
        let x = (f32::from(col) + 0.3) * metrics.width / metrics.scale;
        let y = (f32::from(row) + 0.5) * metrics.height / metrics.scale;
        pane.corner + point(px(x), px(y))
    })
}

fn selected(pane: &Pane, cx: &mut VisualTestContext) -> Option<String> {
    pane.update(cx, |pane, _| pane.selected_text())
}

fn drag(pane: &Pane, from: (u16, u16), to: (u16, u16), cx: &mut VisualTestContext) {
    let (from, to) = (cell(pane, from.0, from.1, cx), cell(pane, to.0, to.1, cx));
    let none = gpui::Modifiers::none();
    cx.simulate_mouse_down(from, gpui::MouseButton::Left, none);
    cx.simulate_mouse_move(to, gpui::MouseButton::Left, none);
    cx.simulate_mouse_up(to, gpui::MouseButton::Left, none);
}

fn wheel(pane: &Pane, delta: ScrollDelta, cx: &mut VisualTestContext) {
    let position = cell(pane, 2, 2, cx);
    let touch_phase = TouchPhase::Moved;
    cx.simulate_event(ScrollEvent { position, delta, touch_phase, ..Default::default() });
    cx.run_until_parked();
}

#[gpui::test]
fn keys_are_written_as_the_program_wants_them(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    written(&pane, cx);
    cx.simulate_keystrokes("ctrl-c up escape enter backspace f5");
    assert_eq!(written(&pane, cx), "\x03\x1b[A\x1b\r\x7f\x1b[15~");
    feed(&pane, "\x1b[?1h", cx);
    cx.simulate_keystrokes("up");
    assert_eq!(written(&pane, cx), "\x1bOA");
    feed(&pane, "\x1b[>1u", cx);
    cx.simulate_keystrokes("escape");
    assert_eq!(written(&pane, cx), "\x1b[27u");
}

#[gpui::test]
fn the_apps_own_keys_are_not_written(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    written(&pane, cx);
    cx.simulate_keystrokes("cmd-k cmd-left");
    assert_eq!(written(&pane, cx), "");
}

#[gpui::test]
fn composed_text_is_shown_and_only_then_typed(cx: &mut TestAppContext) {
    use crate::input::PaneInput;
    use gpui::InputHandler as _;
    let (pane, cx) = open(cx);
    feed(&pane, "$ ", cx);
    written(&pane, cx);
    let mut input = PaneInput::new(&pane);
    cx.update(|window, cx| {
        input.replace_and_mark_text_in_range(None, "に", Some(1..1), window, cx);
        input.replace_and_mark_text_in_range(None, "にほん", Some(3..3), window, cx);
        assert_eq!(input.marked_text_range(window, cx), Some(0..3));
        let text = input.text_for_range(1..9, &mut None, window, cx);
        assert_eq!(text.as_deref(), Some("ほん"));
    });
    // A key that the input method is using is not the program's too.
    cx.simulate_keystrokes("enter");
    assert_eq!(written(&pane, cx), "");
    let (first, last) = cx.update(|window, cx| {
        let first = input.bounds_for_range(0..1, window, cx).unwrap();
        (first, input.bounds_for_range(3..3, window, cx).unwrap())
    });
    let cell = first.size.width;
    assert_eq!(first.left(), px(8.) + cell * 2.);
    assert_eq!(last.left() - first.left(), cell * 6.);
    cx.update(|window, cx| input.replace_text_in_range(None, "日本", window, cx));
    assert_eq!(written(&pane, cx), "日本");
    cx.update(|window, cx| assert_eq!(input.marked_text_range(window, cx), None));
}

#[gpui::test]
fn typing_goes_back_to_the_end_and_lets_go_of_the_selection(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    feed(&pane, &"line\r\n".repeat(200), cx);
    wheel(&pane, ScrollDelta::Pixels(point(px(0.), px(95.))), cx);
    drag(&pane, (0, 1), (3, 1), cx);
    let at_end = |cx: &mut VisualTestContext| {
        pane.update(cx, |pane, _| {
            let position = pane.terminal.with(|terminal| terminal.scroll_position());
            position.is_at_bottom() && pane.shift == 0.0
        })
    };
    assert!(!at_end(cx));
    assert!(selected(&pane, cx).is_some());
    cx.simulate_keystrokes("a");
    assert!(at_end(cx));
    assert_eq!(selected(&pane, cx), None);
}

#[gpui::test]
fn a_drag_selects_characters_and_clicks_words_and_lines(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    feed(&pane, "one two-three four\r\nsecond line", cx);
    drag(&pane, (4, 0), (7, 0), cx);
    assert_eq!(selected(&pane, cx).as_deref(), Some("two"));
    let primary = cx.update(|_, cx| pane.read(cx).clipboards.read(Clipboard::Primary, cx));
    assert_eq!(primary.as_deref(), Some("two"));
    drag(&pane, (14, 0), (6, 1), cx);
    assert_eq!(selected(&pane, cx).as_deref(), Some("four\nsecond"));

    for (clicks, text) in [(2, "four"), (3, "one two-three four")] {
        let position = cell(&pane, 15, 0, cx);
        let (button, modifiers) = (gpui::MouseButton::Left, gpui::Modifiers::none());
        cx.simulate_event(MouseDownEvent {
            button,
            position,
            modifiers,
            click_count: clicks,
            first_mouse: false,
        });
        cx.simulate_mouse_up(position, button, modifiers);
        assert_eq!(selected(&pane, cx).as_deref(), Some(text));
    }
    let position = cell(&pane, 9, 1, cx);
    cx.simulate_click(position, gpui::Modifiers::none());
    assert_eq!(selected(&pane, cx), None);
}

#[gpui::test]
fn a_drag_held_past_the_edge_scrolls(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    let lines: String = (0..200).map(|line| format!("line {line}\r\n")).collect();
    feed(&pane, &lines, cx);
    let from = cell(&pane, 0, 3, cx);
    let none = gpui::Modifiers::none();
    let first = |cx: &mut VisualTestContext| {
        pane.update(cx, |pane, _| pane.terminal.with(|terminal| terminal.scroll_position().first))
    };
    let before = first(cx);
    cx.simulate_mouse_down(from, gpui::MouseButton::Left, none);
    cx.simulate_mouse_move(point(px(20.), px(-30.)), gpui::MouseButton::Left, none);
    cx.executor().advance_clock(DRAG * 5);
    cx.run_until_parked();
    let held = first(cx);
    assert!(held < before, "{held} {before}");
    cx.simulate_mouse_up(point(px(20.), px(-30.)), gpui::MouseButton::Left, none);
    cx.executor().advance_clock(DRAG * 5);
    cx.run_until_parked();
    assert_eq!(first(cx), held);
    assert!(selected(&pane, cx).unwrap().lines().count() > 4);
}

#[gpui::test]
fn the_mouse_is_the_programs_when_it_asks_but_for_shift(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    feed(&pane, "some text\x1b[?1002h\x1b[?1006h", cx);
    written(&pane, cx);
    drag(&pane, (1, 0), (4, 0), cx);
    assert_eq!(written(&pane, cx), "\x1b[<0;2;1M\x1b[<32;5;1M\x1b[<0;5;1m");
    assert_eq!(selected(&pane, cx), None);
    wheel(&pane, ScrollDelta::Lines(point(0., 1.)), cx);
    assert!(written(&pane, cx).starts_with("\x1b[<64;3;3M"));

    let (from, to) = (cell(&pane, 0, 0, cx), cell(&pane, 4, 0, cx));
    let shift = gpui::Modifiers::shift();
    cx.simulate_mouse_down(from, gpui::MouseButton::Left, shift);
    cx.simulate_mouse_move(to, gpui::MouseButton::Left, shift);
    cx.simulate_mouse_up(to, gpui::MouseButton::Left, shift);
    assert_eq!(written(&pane, cx), "");
    assert_eq!(selected(&pane, cx).as_deref(), Some("some"));
}

#[gpui::test]
fn the_wheel_scrolls_to_the_pixel_and_is_arrows_on_the_other_screen(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    feed(&pane, &"line\r\n".repeat(100), cx);
    let place = |cx: &mut VisualTestContext| {
        pane.update(cx, |pane, _| {
            let metrics = pane.inks.as_ref().unwrap().metrics;
            let position = pane.terminal.with(|terminal| terminal.scroll_position());
            let from_end = (position.total - position.shown - position.first) as f32;
            (from_end * metrics.height + pane.shift, metrics.scale, pane.above.is_some())
        })
    };
    let by = |y: f32| ScrollDelta::Pixels(point(px(0.), px(y)));
    wheel(&pane, by(5.), cx);
    let (moved, scale, above) = place(cx);
    assert_eq!((moved, above), (5. * scale, true));
    wheel(&pane, by(40.), cx);
    assert_eq!(place(cx).0, 45. * scale);
    wheel(&pane, by(-400.), cx);
    assert_eq!(place(cx).0, 0.0);
    assert_eq!(written(&pane, cx), "");

    feed(&pane, "\x1b[?1049h", cx);
    let height = pane.update(cx, |pane, _| pane.inks.as_ref().unwrap().metrics.height / scale);
    wheel(&pane, by(height * 2.), cx);
    assert_eq!(written(&pane, cx), "\x1b[A\x1b[A");
    // Halves of a line add up.
    wheel(&pane, by(-height / 2.), cx);
    assert_eq!(written(&pane, cx), "");
    wheel(&pane, by(-height / 2.), cx);
    assert_eq!(written(&pane, cx), "\x1b[B");
    feed(&pane, "\x1b[?1007l", cx);
    wheel(&pane, by(height * 2.), cx);
    assert_eq!(written(&pane, cx), "");
}

fn put_on_clipboard(pane: &Pane, text: &str, cx: &mut VisualTestContext) {
    let text = text.to_owned();
    pane.update(cx, |pane, cx| pane.clipboards.write(Clipboard::Standard, text, cx));
}

#[gpui::test]
fn text_that_could_run_is_pasted_only_when_allowed(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    put_on_clipboard(&pane, "plain", cx);
    cx.dispatch_action(Paste);
    assert_eq!(written(&pane, cx), "plain");
    put_on_clipboard(&pane, "rm this\nand that", cx);
    cx.dispatch_action(Paste);
    cx.run_until_parked();
    let (title, detail) = cx.pending_prompt().unwrap();
    assert!(title.starts_with("Paste"), "{title}");
    assert!(detail.contains("rm this\nand that"), "{detail}");
    // No second question on top of it.
    cx.dispatch_action(Paste);
    cx.simulate_prompt_answer("Cancel");
    assert_eq!(written(&pane, cx), "");
    assert!(!cx.has_pending_prompt());
    cx.dispatch_action(Paste);
    cx.run_until_parked();
    cx.simulate_prompt_answer("Paste");
    assert_eq!(written(&pane, cx), "rm this\rand that");
    // A program that says it takes pastes whole is not asked for.
    feed(&pane, "\x1b[?2004h", cx);
    cx.dispatch_action(Paste);
    assert_eq!(written(&pane, cx), "\x1b[200~rm this\nand that\x1b[201~");
}

#[gpui::test]
fn a_program_reads_the_clipboard_only_when_allowed(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    // What it writes itself needs no question, and is never the system's here.
    feed(&pane, "\x1b]52;c;c2VjcmV0\x07", cx);
    let text = cx.update(|_, cx| pane.read(cx).clipboards.read(Clipboard::Standard, cx));
    assert_eq!(text.as_deref(), Some("secret"));
    assert!(cx.read_from_clipboard().is_none());
    written(&pane, cx);

    let ask = "\x1b]52;c;?\x07";
    feed(&pane, ask, cx);
    assert_eq!(written(&pane, cx), "");
    assert!(cx.pending_prompt().unwrap().1.contains("secret"));
    // One that comes meanwhile is refused at once.
    feed(&pane, ask, cx);
    assert_eq!(written(&pane, cx), "\x1b]52;c;\x1b\\");
    cx.simulate_prompt_answer("Deny");
    assert_eq!(written(&pane, cx), "\x1b]52;c;\x1b\\");
    feed(&pane, ask, cx);
    cx.simulate_prompt_answer("Allow");
    assert_eq!(written(&pane, cx), "\x1b]52;c;c2VjcmV0\x1b\\");
}

#[gpui::test]
fn dropped_files_are_typed_quoted(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    written(&pane, cx);
    let paths = [PathBuf::from("/tmp/a b.txt"), PathBuf::from("/tmp/c")];
    cx.update(|window, cx| pane.update(cx, |pane, cx| pane.drop_files(&paths, window, cx)));
    assert_eq!(written(&pane, cx), "'/tmp/a b.txt' /tmp/c ");
}

#[gpui::test]
fn a_link_is_marked_under_the_pointer_and_opened_with_the_key(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    let link = |uri: &str| format!("\x1b]8;;{uri}\x1b\\link\x1b]8;;\x1b\\ ");
    feed(&pane, &(link("https://example.com/a") + &link("file:///bin/sh") + "text"), cx);
    let (first, second, text) =
        (cell(&pane, 1, 0, cx), cell(&pane, 6, 0, cx), cell(&pane, 11, 0, cx));
    let none = gpui::Modifiers::none();
    let marked = |cx: &mut VisualTestContext| pane.update(cx, |pane, _| pane.linked(&pane.frame));
    cx.simulate_mouse_move(first, None, none);
    assert_eq!(marked(cx), [(0, 0..4)]);
    cx.simulate_mouse_move(text, None, none);
    assert_eq!(marked(cx), []);
    cx.simulate_click(first, none);
    assert_eq!(cx.opened_url(), None);
    let key = if cfg!(target_os = "macos") {
        gpui::Modifiers::command()
    } else {
        gpui::Modifiers::control()
    };
    cx.simulate_click(second, key);
    assert_eq!(cx.opened_url(), None);
    cx.simulate_click(first, key);
    assert_eq!(cx.opened_url().as_deref(), Some("https://example.com/a"));
}

#[gpui::test]
fn an_address_in_the_text_is_opened_with_the_key(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    let cols = pane.update(cx, |pane, _| pane.grid().cols);
    let before = " ".repeat(usize::from(cols) - 10);
    feed(&pane, &format!("{before}(https://a.b/{}/ş).\r\nfile:///bin/sh", "c".repeat(20)), cx);
    let place = cell(&pane, 3, 1, cx);
    let key = cx.update(|_, cx| gpui::Modifiers::secondary_key(cx));
    let marked = |cx: &mut VisualTestContext| pane.update(cx, |pane, _| pane.linked(&pane.frame));
    cx.simulate_mouse_move(place, None, gpui::Modifiers::none());
    assert_eq!(marked(cx), []);
    cx.simulate_click(place, gpui::Modifiers::none());
    assert_eq!(cx.opened_url(), None);
    // Marked as soon as the key is held, on both rows, and let go with it.
    cx.simulate_modifiers_change(key);
    assert_eq!(marked(cx), [(0, cols - 9..cols), (1, 0..25)]);
    cx.simulate_modifiers_change(gpui::Modifiers::none());
    assert_eq!(marked(cx), []);
    let other = cell(&pane, 3, 2, cx);
    cx.simulate_click(other, key);
    assert_eq!(cx.opened_url(), None);
    cx.simulate_modifiers_change(key);
    cx.simulate_mouse_move(place, None, key);
    cx.simulate_click(place, key);
    let address = format!("https://a.b/{}/%C5%9F", "c".repeat(20));
    assert_eq!(cx.opened_url(), Some(address));
    // Written over: nothing is marked that isn't there.
    feed(&pane, "\x1b[2;1H\x1b[K", cx);
    assert_eq!(marked(cx), []);
}

#[test]
fn only_addresses_of_pages_and_mail_are_opened() {
    for uri in ["https://a.b/c?d", "HTTP://a.b", "mailto:a@b.c"] {
        assert!(opens(uri), "{uri}");
    }
    for uri in ["file:///x", "javascript:x", "ssh://a", "x", "", "https://a b", "https://a\nb"] {
        assert!(!opens(uri), "{uri}");
    }
}

#[gpui::test]
fn only_changed_rows_are_shaped_and_nothing_is_drawn_for_nothing(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    feed(&pane, "\x1b[2 q\x1b[Hfirst\r\nsecond\r\nthird", cx);
    let stats = |cx: &mut VisualTestContext| pane.update(cx, |pane, _| pane.stats());
    let before = stats(cx);
    feed(&pane, "\x1b[2;1Hchanged", cx);
    let after = stats(cx);
    assert_eq!(after.rows_shaped - before.rows_shaped, 1);
    assert_eq!(after.frames - before.frames, 1);
    // The same again, and time passing by a cursor that stands still.
    feed(&pane, "", cx);
    cx.executor().advance_clock(BLINK * 10);
    cx.run_until_parked();
    assert_eq!(stats(cx).frames, after.frames);
}

#[gpui::test]
fn a_hidden_pane_is_not_drawn_and_shows_the_newest_after(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    cx.simulate_visibility_change(WindowVisibility::Hidden);
    cx.run_until_parked();
    let frames = pane.update(cx, |pane, _| pane.stats().frames);
    for line in 0..20 {
        feed(&pane, &format!("line {line}\r\n"), cx);
    }
    cx.executor().advance_clock(BLINK * 10);
    cx.run_until_parked();
    // GPUI may draw once for the change itself.
    assert!(pane.update(cx, |pane, _| pane.stats().frames) <= frames + 1);
    cx.simulate_visibility_change(WindowVisibility::Visible);
    cx.run_until_parked();
    assert!(pane.update(cx, |pane, _| pane.frame.text()).contains("line 19"));
}

#[gpui::test]
fn the_cursor_blinks_only_while_the_pane_has_the_keyboard(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    feed(&pane, "\x1b[1 q", cx);
    let lit = |cx: &mut VisualTestContext| pane.update(cx, |pane, _| (pane.focused, pane.lit));
    assert_eq!(lit(cx), (true, true));
    cx.executor().advance_clock(BLINK);
    cx.run_until_parked();
    assert_eq!(lit(cx), (true, false));
    cx.simulate_keystrokes("a");
    assert_eq!(lit(cx), (true, true));
    feed(&pane, "\x1b[?1004h", cx);
    written(&pane, cx);
    cx.deactivate_window();
    assert_eq!(written(&pane, cx), "\x1b[O");
    cx.executor().advance_clock(BLINK);
    cx.run_until_parked();
    assert_eq!(lit(cx), (false, true));
    cx.update(|window, _| window.activate_window());
    assert_eq!(written(&pane, cx), "\x1b[I");
}

#[gpui::test]
fn another_screens_pixels_are_measured_again(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    feed(&pane, "text", cx);
    let metrics = |cx: &mut VisualTestContext| {
        pane.update(cx, |pane, _| (pane.inks.as_ref().unwrap().metrics, pane.size))
    };
    for scale in [1.0, 2.0, 1.5] {
        cx.simulate_scale_factor_change(scale);
        cx.run_until_parked();
        let (metrics, size) = metrics(cx);
        assert_eq!(metrics.scale, scale);
        assert_eq!((metrics.width.fract(), metrics.height.fract()), (0.0, 0.0));
        assert_eq!(size.cell_width, metrics.width as u32);
    }
}

#[gpui::test]
fn the_grid_follows_the_window(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    let grid = |cx: &mut VisualTestContext| pane.update(cx, |pane, _| pane.grid());
    let before = grid(cx);
    cx.simulate_resize(gpui::size(px(400.), px(200.)));
    cx.run_until_parked();
    let after = grid(cx);
    assert!(after.cols < before.cols && after.rows < before.rows);
    // However small, there is something to draw on.
    cx.simulate_resize(gpui::size(px(1.), px(1.)));
    cx.run_until_parked();
    assert!(grid(cx).cols >= 1 && grid(cx).rows >= 1);
}

#[gpui::test]
fn images_are_kept_only_while_they_are_shown(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    feed(&pane, "\x1b_Ga=T,f=32,s=1,v=1,i=1,q=2;/wAA/w==\x1b\\", cx);
    let kept = |cx: &mut VisualTestContext| {
        pane.update(cx, |pane, _| pane.pictures.values().filter(|one| one.is_some()).count())
    };
    assert_eq!(kept(cx), 1);
    feed(&pane, "\x1b[2J\x1b_Ga=d\x1b\\", cx);
    assert_eq!(kept(cx), 0);
}

#[gpui::test]
fn a_program_that_ends_badly_at_once_is_said(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    pane.update(cx, |pane, cx| pane.ended(Ended::Failed("not\x1b here yet".into()), cx));
    let text = pane.update(cx, |pane, _| pane.text());
    assert!(text.contains("The shell could not be started: not here yet."), "{text}");
}

/// With a real shell where there are terminals for one; where there are none
/// yet, on Windows, the pane says so and stays.
#[gpui::test]
fn a_pane_starts_the_shell_or_says_why_not(cx: &mut TestAppContext) {
    use overterm_platform::App as Name;
    use overterm_platform::process::warden::Guard;
    // The shell answers when it does, not when the test's clock says.
    cx.executor().allow_parking();
    let platform = Platform::isolated(Name::OVERTERM).unwrap();
    let processes = Processes::new(Guard::Nobody).unwrap();
    let launch = Launch { platform, processes, directory: None };
    let cx = cx.add_empty_window();
    let pane = cx.update(|window, cx| {
        let settings = TerminalSettings::default();
        let pane = TerminalPane::open(launch, settings, window, cx).unwrap();
        window.replace_root(cx, |_, _| Root(pane.clone()));
        pane
    });
    cx.run_until_parked();
    let wanted = if cfg!(windows) {
        "The shell could not be started"
    } else {
        pane.update(cx, |pane, cx| {
            pane.type_text("echo $((40 + 2)) $TERM", cx);
            pane.press(Key::Enter, Modifiers::NONE, cx);
        });
        "42 xterm-ghostty"
    };
    let begun = Instant::now();
    loop {
        cx.run_until_parked();
        let text = pane.update(cx, |pane, _| pane.text());
        if text.contains(wanted) {
            break;
        }
        assert!(begun.elapsed() < Duration::from_secs(20), "{text}");
        std::thread::sleep(Duration::from_millis(20));
    }
    if cfg!(windows) {
        return;
    }
    // Ended by the person, it is gone. Well ended: a test is quick enough for
    // a failure to be taken for a shell that never came up.
    let closed = std::rc::Rc::new(std::cell::Cell::new(false));
    let told = closed.clone();
    let _watching = cx.update(|_, cx| {
        cx.subscribe(&pane, move |_, event, _| {
            told.set(told.get() || matches!(event, PaneEvent::Closed));
        })
    });
    pane.update(cx, |pane, cx| {
        pane.type_text("exit 0", cx);
        pane.press(Key::Enter, Modifiers::NONE, cx);
    });
    while !closed.get() {
        assert!(
            begun.elapsed() < Duration::from_secs(40),
            "{}",
            pane.update(cx, |pane, _| pane.text())
        );
        cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(5));
    }
    // The isolated run's folder goes with the pane.
    drop(pane);
    cx.update(|window, _| window.remove_window());
    cx.run_until_parked();
}

#[gpui::test]
fn a_screen_reader_can_come_while_the_pane_is_open(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    feed(&pane, "Türkçe 日本語 👩‍💻\r\n$ ", cx);
    cx.simulate_accessibility_activation();
    cx.run_until_parked();
    feed(&pane, "more", cx);
    assert!(pane.update(cx, |pane, _| pane.frame.text()).contains("$ more"));
}

#[gpui::test]
fn a_closed_pane_is_let_go_of(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    feed(&pane, "\x1b[1 qtext\x1b_Ga=T,f=32,s=1,v=1,i=1,q=2;/wAA/w==\x1b\\", cx);
    let left = pane.downgrade();
    drop(pane);
    cx.update(|window, _| window.remove_window());
    cx.run_until_parked();
    assert!(left.upgrade().is_none());
}

fn marks(pane: &Pane, cx: &mut VisualTestContext) -> Vec<(i32, Range<u16>, bool)> {
    cx.run_until_parked();
    pane.update(cx, |pane, _| {
        pane.marks().into_iter().map(|mark| (mark.row, mark.cols, mark.chosen)).collect()
    })
}

fn counted(pane: &Pane, cx: &mut VisualTestContext) -> (usize, Option<usize>) {
    cx.run_until_parked();
    let matches = pane.update(cx, |pane, _| pane.matches()).expect("a search");
    assert!(matches.complete);
    (matches.found, matches.chosen)
}

#[gpui::test]
fn text_is_found_marked_and_gone_through(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    let lines: String = (0..500).map(|line| format!("line {line}\r\n")).collect();
    feed(&pane, &lines, cx);
    written(&pane, cx);
    cx.dispatch_action(Find);
    cx.simulate_input("LINE 4");
    // What is typed there is not the program's.
    assert_eq!(written(&pane, cx), "");
    assert_eq!(counted(&pane, cx), (111, None));
    let shown = marks(&pane, cx);
    assert!(shown.len() > 5, "{shown:?}");
    assert!(shown.iter().all(|(_, cols, chosen)| *cols == (0..6) && !chosen));
    cx.simulate_keystrokes("enter");
    assert_eq!(counted(&pane, cx), (111, Some(0)));
    assert_eq!(marks(&pane, cx).iter().filter(|(.., chosen)| *chosen).count(), 1);
    // The other way from the newest is round to the oldest, brought into view.
    cx.simulate_keystrokes("shift-enter");
    assert_eq!(counted(&pane, cx), (111, Some(110)));
    pane.update(cx, |pane, _| assert!(pane.text().contains("line 4\n"), "{}", pane.text()));
    assert!(marks(&pane, cx).iter().any(|(.., chosen)| *chosen));
    // Output above which the view stays: the marks stay on their text.
    let before = marks(&pane, cx);
    feed(&pane, "line 4 once more\r\n", cx);
    assert_eq!(counted(&pane, cx).0, 112);
    assert_eq!(marks(&pane, cx), before);
    cx.simulate_keystrokes("escape");
    pane.update(cx, |pane, _| assert!(pane.matches().is_none()));
    assert_eq!(marks(&pane, cx), []);
    written(&pane, cx);
    cx.simulate_keystrokes("x");
    assert_eq!(written(&pane, cx), "x");
}

#[gpui::test]
fn a_match_over_the_end_of_a_row_is_marked_on_both(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    let cols = pane.update(cx, |pane, _| pane.grid().cols);
    let before = ".".repeat(usize::from(cols) - 3);
    feed(&pane, &format!("{before}ışıklar"), cx);
    cx.dispatch_action(Find);
    cx.simulate_input("ışıklar");
    assert_eq!(counted(&pane, cx).0, 1);
    assert_eq!(marks(&pane, cx), [(0, cols - 3..cols, false), (1, 0..4, false)]);
}

#[gpui::test]
fn a_short_text_waits_for_the_next_letter(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    feed(&pane, "one two one", cx);
    cx.dispatch_action(Find);
    cx.simulate_input("on");
    assert_eq!(counted_so_far(&pane, cx), 0);
    cx.executor().advance_clock(Duration::from_millis(400));
    assert_eq!(counted_so_far(&pane, cx), 2);
    // Return does not wait.
    cx.simulate_input("e t");
    cx.simulate_keystrokes("backspace backspace backspace enter");
    assert_eq!(counted(&pane, cx), (2, Some(0)));
    cx.simulate_keystrokes("backspace backspace");
    assert_eq!(marks(&pane, cx), []);
}

fn counted_so_far(pane: &Pane, cx: &mut VisualTestContext) -> usize {
    cx.run_until_parked();
    pane.update(cx, |pane, _| pane.matches()).expect("a search").found
}

#[gpui::test]
fn the_bar_copies_and_pastes_by_the_panes_clipboard(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    feed(&pane, "alpha beta", cx);
    let key = if cfg!(target_os = "macos") { "cmd" } else { "ctrl" };
    cx.dispatch_action(Find);
    cx.simulate_input("alpha");
    cx.simulate_keystrokes(&format!("{key}-a {key}-x"));
    pane.update(cx, |pane, cx| {
        let copied = pane.clipboards.read(Clipboard::Standard, cx);
        assert_eq!(copied.as_deref(), Some("alpha"));
        pane.clipboards.write(Clipboard::Standard, "beta\n".into(), cx);
    });
    cx.simulate_keystrokes(&format!("{key}-v enter"));
    assert_eq!(counted(&pane, cx), (1, Some(0)));
    assert_eq!(marks(&pane, cx), [(0, 6..10, true)]);
    // Asked for again, its text is there to be typed over.
    cx.dispatch_action(Find);
    cx.simulate_input("alp");
    assert_eq!(marks(&pane, cx), [(0, 0..3, false)]);
}

/// The pane's guard with a system that writes down what it is told, and a
/// program that asks for a password when the flag says so.
fn guarded(pane: &Pane, cx: &mut VisualTestContext) -> (Arc<AtomicBool>, Arc<Mutex<Vec<bool>>>) {
    let asking = Arc::new(AtomicBool::new(false));
    let told = Arc::new(Mutex::new(Vec::new()));
    let (asks, record) = (asking.clone(), told.clone());
    let input = SecureInput::with(move |on| {
        record.lock().unwrap().push(on);
        true
    });
    pane.update(cx, |pane, cx| {
        pane.guard.input = Some(input);
        pane.asks = Some(Arc::new(move || asks.load(Ordering::SeqCst)));
        cx.notify();
    });
    cx.run_until_parked();
    (asking, told)
}

fn a_while(cx: &mut VisualTestContext) {
    cx.executor().advance_clock(Duration::from_millis(250));
    cx.run_until_parked();
}

#[gpui::test]
fn the_keyboard_is_guarded_at_a_password_and_nowhere_else(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    let (asking, told) = guarded(&pane, cx);
    let told = || told.lock().unwrap().clone();
    a_while(cx);
    assert_eq!(told(), [false; 0]);
    asking.store(true, Ordering::SeqCst);
    a_while(cx);
    a_while(cx);
    assert_eq!(told(), [true]);
    asking.store(false, Ordering::SeqCst);
    a_while(cx);
    assert_eq!(told(), [true, false]);

    // Another app comes to the front: off at once, and on again after.
    asking.store(true, Ordering::SeqCst);
    a_while(cx);
    cx.deactivate_window();
    assert_eq!(told(), [true, false, true, false]);
    a_while(cx);
    assert_eq!(told().len(), 4);
    cx.update(|window, _| window.activate_window());
    a_while(cx);
    assert_eq!(told(), [true, false, true, false, true]);

    // The keyboard goes to the find bar, and comes back.
    cx.dispatch_action(Find);
    cx.run_until_parked();
    assert_eq!(told().len(), 6);
    cx.simulate_keystrokes("escape");
    a_while(cx);
    assert_eq!(told().len(), 7);

    // The program ends with its question unanswered.
    pane.update(cx, |pane, cx| pane.ended(Ended::Failed("gone".into()), cx));
    a_while(cx);
    assert_eq!(told(), [true, false, true, false, true, false, true, false]);
    pane.update(cx, |pane, _| assert!(!pane.is_guarded()));
}

#[gpui::test]
fn a_pane_that_goes_lets_the_keyboard_go(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    let (asking, told) = guarded(&pane, cx);
    asking.store(true, Ordering::SeqCst);
    a_while(cx);
    assert_eq!(*told.lock().unwrap(), [true]);
    // Even while something still has a hand on the pane.
    cx.update(|window, _| window.remove_window());
    assert_eq!(*told.lock().unwrap(), [true, false]);
}

#[gpui::test]
fn quitting_lets_the_keyboard_go_for_good(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    let (asking, told) = guarded(&pane, cx);
    asking.store(true, Ordering::SeqCst);
    a_while(cx);
    let input = pane.update(cx, |pane, _| pane.guard.input.clone()).unwrap();
    input.end();
    assert_eq!(*told.lock().unwrap(), [true, false]);
    a_while(cx);
    cx.deactivate_window();
    cx.update(|window, _| window.activate_window());
    a_while(cx);
    assert_eq!(*told.lock().unwrap(), [true, false]);
}
