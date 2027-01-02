//! The view in GPUI's test window: a screen that is fed, and what the pane
//! would have written to a program.

use super::*;
use gpui::{TestAppContext, TouchPhase, VisualTestContext};
use overterm_platform::secure_input::SecureInput;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

mod asked;
#[cfg(windows)]
mod cmd;
mod copying;
mod elsewhere;
mod failures;
#[cfg(windows)]
mod git_bash;
#[cfg(windows)]
mod powershell;
mod protocols;
#[cfg(unix)]
mod shells;
mod shown;
mod told;
#[cfg(windows)]
mod windows;

type Pane = Entity<TerminalPane>;

fn open(cx: &mut TestAppContext) -> (Pane, &mut VisualTestContext) {
    let window = cx.add_empty_window();
    let pane = window.update(|window, cx| {
        let settings = TerminalSettings::default();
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
    cx.simulate_keystrokes("cmd-t cmd-k");
    assert_eq!(written(&pane, cx), "");
}

/// Ghostty's defaults do what they do; those the app can't do yet are the
/// program's, as if nothing had bound them.
#[gpui::test]
fn ghosttys_own_keys_are_there_and_none_is_lost(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    // So that every key says something.
    feed(&pane, "\x1b[>1u", cx);
    written(&pane, cx);
    let mac = cfg!(target_os = "macos");
    let keys: &[(&str, &str)] = if mac {
        &[
            ("cmd-left", "\x01"),
            ("cmd-right", "\x05"),
            ("cmd-backspace", "\x15"),
            ("alt-left", "\x1bb"),
            ("cmd-a", ""),
            ("cmd-home", ""),
            // New Tab, New Split and the palette, once they are here.
            ("cmd-t", "\x1b[116;9u"),
            ("cmd-d", "\x1b[100;9u"),
            ("cmd-k", "\x1b[107;9u"),
            ("escape", "\x1b[27u"),
        ]
    } else {
        &[
            ("ctrl-shift-a", ""),
            ("shift-home", ""),
            ("ctrl-shift-t", "\x1b[116;6u"),
            ("ctrl-shift-o", "\x1b[111;6u"),
            ("alt-1", "\x1b[49;3u"),
            ("escape", "\x1b[27u"),
        ]
    };
    for (key, bytes) in keys {
        cx.simulate_keystrokes(key);
        assert_eq!(written(&pane, cx), *bytes, "{key}");
    }
}

#[gpui::test]
fn what_is_selected_has_the_colours_the_other_way_round(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    let colors =
        |cx: &mut VisualTestContext| pane.update(cx, |pane, _| pane.selection_colors(&pane.frame));
    let own = TerminalSettings::default().colors;
    assert_eq!(colors(cx), (own.foreground, own.background));
    // A program's are as good.
    feed(&pane, "\x1b]10;#010203\x07", cx);
    assert_eq!(colors(cx).0, Rgb::new(1, 2, 3));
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
    let room = pane.update(cx, |pane, _| pane.corner.x);
    assert_eq!(first.left(), room + cell * 2.);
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
    apply(&pane, |settings| settings.copy_on_select = CopyOnSelect::Primary, cx);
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
    cx.dispatch_action(edit::Paste);
    assert_eq!(written(&pane, cx), "plain");
    put_on_clipboard(&pane, "rm this\nand that", cx);
    cx.dispatch_action(edit::Paste);
    cx.run_until_parked();
    let (title, detail) = cx.pending_prompt().unwrap();
    assert!(title.starts_with("Paste"), "{title}");
    assert!(detail.contains("rm this\nand that"), "{detail}");
    // No second question on top of it.
    cx.dispatch_action(edit::Paste);
    cx.simulate_prompt_answer("Cancel");
    assert_eq!(written(&pane, cx), "");
    assert!(!cx.has_pending_prompt());
    cx.dispatch_action(edit::Paste);
    cx.run_until_parked();
    cx.simulate_prompt_answer("Paste");
    assert_eq!(written(&pane, cx), "rm this\rand that");
    // A program that says it takes pastes whole is not asked for.
    feed(&pane, "\x1b[?2004h", cx);
    cx.dispatch_action(edit::Paste);
    assert_eq!(written(&pane, cx), "\x1b[200~rm this\nand that\x1b[201~");
}

/// A menu's Copy is grey until something is selected, and again when it isn't.
#[gpui::test]
fn copy_is_there_for_what_is_selected(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    feed(&pane, "one two", cx);
    let can = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|window, cx| {
            let all: [&dyn gpui::Action; 4] =
                [&edit::Copy, &edit::Paste, &edit::SelectAll, &edit::Cut];
            all.map(|it| window.is_action_available(it, cx))
        })
    };
    assert_eq!(can(cx), [false, true, true, false]);
    drag(&pane, (0, 0), (3, 0), cx);
    assert_eq!(can(cx), [true, true, true, false]);
    cx.dispatch_action(edit::Copy);
    let copied = pane.update(cx, |pane, cx| pane.clipboards.read(Clipboard::Standard, cx));
    assert_eq!(copied.as_deref(), Some("one"));
    let at = cell(&pane, 5, 0, cx);
    cx.simulate_click(at, gpui::Modifiers::none());
    assert_eq!(can(cx), [false, true, true, false]);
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

/// What a press on a name says to whoever has the pane.
#[gpui::test]
fn a_file_in_the_text_is_marked_and_said_with_the_key(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("src")).unwrap();
    std::fs::write(root.path().join("src/main.rs"), "").unwrap();
    let main = root.path().join("src/main.rs");
    let (pane, cx) = open(cx);
    let beside = vec![root.path().to_owned()];
    let said = Rc::new(std::cell::RefCell::new(Vec::new()));
    let hears = said.clone();
    cx.update(|_, cx| {
        pane.update(cx, |pane, _| {
            pane.set_folders(move |_| Folders { beside: beside.clone(), home: None });
        });
        let hears = cx.subscribe(&pane, move |_, event, _| {
            if let PaneEvent::Named(named) = event {
                hears.borrow_mut().push(named.clone());
            }
        });
        hears.detach();
    });
    let link = format!("\x1b]8;;file://{}\x1b\\link\x1b]8;;\x1b\\", main.display());
    feed(&pane, &format!("src/main.rs:12:5: error\r\nsrc/none.rs:3\r\n{link}"), cx);
    let key = cx.update(|_, cx| gpui::Modifiers::secondary_key(cx));
    let marked = |cx: &mut VisualTestContext| pane.update(cx, |pane, _| pane.linked(&pane.frame));
    let (name, none) = (cell(&pane, 5, 0, cx), cell(&pane, 5, 1, cx));
    cx.simulate_mouse_move(name, None, gpui::Modifiers::none());
    cx.simulate_click(name, gpui::Modifiers::none());
    assert_eq!((marked(cx), said.borrow().len()), (vec![], 0));
    // Marked once it is found, and let go with the key.
    cx.simulate_modifiers_change(key);
    cx.run_until_parked();
    assert_eq!(marked(cx), [(0, 0..16)]);
    cx.simulate_click(name, key);
    cx.run_until_parked();
    let named = Named { path: main.clone(), line: Some(12), column: Some(5) };
    assert_eq!(said.take(), [named]);
    assert_eq!(cx.opened_url(), None);
    cx.simulate_modifiers_change(gpui::Modifiers::none());
    assert_eq!(marked(cx), []);
    // One that isn't there is text.
    cx.simulate_mouse_move(none, None, key);
    cx.run_until_parked();
    assert_eq!(marked(cx), []);
    cx.simulate_click(none, key);
    cx.run_until_parked();
    assert!(said.borrow().is_empty());
    // A program's own link to a file.
    #[cfg(unix)]
    {
        let own = cell(&pane, 1, 2, cx);
        cx.simulate_click(own, key);
        cx.run_until_parked();
        assert_eq!(said.take(), [Named { path: main, line: None, column: None }]);
    }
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

/// A pane with a shell in an empty home.
fn open_shell(cx: &mut TestAppContext) -> (Shell, &mut VisualTestContext) {
    open_shell_in(None, &[], TerminalSettings::default(), cx)
}

/// A pane with a real shell. GPUI keeps a test's window, and all in it, until
/// the process ends, which drops nothing: the shell and its home, a folder in
/// the temporary one, go with this.
struct Shell {
    pane: Pane,
    cx: TestAppContext,
    steps: protocols::Steps,
    _watching: gpui::Subscription,
}

impl Shell {
    /// What it said of its prompts and commands from its first word on. One
    /// that is quick has said it is at its prompt before the test goes on.
    fn steps(&self) -> protocols::Steps {
        Arc::clone(&self.steps)
    }
}

impl std::ops::Deref for Shell {
    type Target = Pane;

    fn deref(&self) -> &Pane {
        &self.pane
    }
}

impl Drop for Shell {
    fn drop(&mut self) {
        // A test that failed may have the app in its hands still.
        if !std::thread::panicking() {
            self.pane.update(&mut self.cx, |pane, _| {
                pane.session = None;
                (pane.launch, pane._platform) = (None, None);
            });
        }
    }
}

/// The same with a shell of one's own and files in its home.
fn open_shell_in<'a>(
    shell: Option<&str>,
    files: &[(&str, &str)],
    settings: TerminalSettings,
    cx: &'a mut TestAppContext,
) -> (Shell, &'a mut VisualTestContext) {
    use overterm_platform::App as Name;
    use overterm_platform::process::warden::Guard;
    let platform = Platform::isolated(Name::OVERTERM).unwrap();
    let processes = Processes::new(Guard::Nobody).unwrap();
    let home = platform.folders().path(overterm_platform::Folder::Home).to_owned();
    for (name, text) in files {
        let file = home.join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }
    let shell = shell.map(PathBuf::from);
    let started = Arc::default();
    let variables = Vec::new();
    let launch = Launch { platform, processes, directory: None, shell, started, variables };
    open_launch(launch, settings, cx)
}

fn open_launch(
    launch: Launch,
    settings: TerminalSettings,
    cx: &mut TestAppContext,
) -> (Shell, &mut VisualTestContext) {
    // The shell answers when it does, not when the test's clock says.
    cx.executor().allow_parking();
    let cx = cx.add_empty_window();
    let pane = cx.update(|window, cx| {
        let pane = TerminalPane::open(launch, settings, window, cx).unwrap();
        window.replace_root(cx, |_, _| Root(pane.clone()));
        pane
    });
    let (steps, watching) = protocols::steps(&pane, cx);
    cx.run_until_parked();
    (Shell { pane, cx: cx.cx.clone(), steps, _watching: watching }, cx)
}

/// Types a line and Return.
fn run(pane: &Pane, line: &str, cx: &mut VisualTestContext) {
    pane.update(cx, |pane, cx| {
        pane.type_text(line, cx);
        pane.press(Key::Enter, Modifiers::NONE, cx);
    });
}

/// For a shell to answer, on a slow machine that starts four at once.
const PATIENCE: Duration = Duration::from_secs(60);

/// Waits for the pane to be as `wanted`.
#[track_caller]
fn until(pane: &Pane, cx: &mut VisualTestContext, wanted: impl Fn(&TerminalPane) -> bool) {
    let begun = Instant::now();
    loop {
        cx.run_until_parked();
        if pane.update(cx, |pane, _| wanted(pane)) {
            return;
        }
        if begun.elapsed() > PATIENCE {
            let seen = pane.update(cx, |pane, _| {
                let seen = pane.session.as_ref().map_or("No program.".into(), Session::seen);
                format!("{seen}\nThe screen:\n{}", pane.text().trim_end())
            });
            panic!("not so after {} s: {seen}", PATIENCE.as_secs());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[gpui::test]
fn a_pane_starts_the_shell(cx: &mut TestAppContext) {
    let (pane, cx) = open_shell(cx);
    if cfg!(windows) {
        run(&pane, "\"$(40 + 2) $env:TERM_PROGRAM\"", cx);
        until(&pane, cx, |pane| pane.text().contains("\n42 ghostty"));
    } else {
        run(&pane, "echo $((40 + 2)) $TERM", cx);
        until(&pane, cx, |pane| pane.text().contains("42 xterm-ghostty"));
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
    run(&pane, "exit 0", cx);
    until(&pane, cx, |_| closed.get());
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
        let chosen = Rgb::new(0xf2, 0xa5, 0x7e);
        let marks = pane.marks(&pane.frame).into_iter();
        marks.map(|mark| (mark.row, mark.cols, mark.colors.0 == chosen)).collect()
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
    cx.dispatch_action(edit::Find);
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
    cx.dispatch_action(edit::Find);
    cx.simulate_input("ışıklar");
    assert_eq!(counted(&pane, cx).0, 1);
    assert_eq!(marks(&pane, cx), [(0, cols - 3..cols, false), (1, 0..4, false)]);
}

#[gpui::test]
fn a_short_text_waits_for_the_next_letter(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    feed(&pane, "one two one", cx);
    cx.dispatch_action(edit::Find);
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
    cx.dispatch_action(edit::Find);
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
    cx.dispatch_action(edit::Find);
    cx.simulate_input("alp");
    assert_eq!(marks(&pane, cx), [(0, 0..3, false)]);
}

/// A key let go of.
fn release(key: &'static str, cx: &mut VisualTestContext) {
    let keystroke = gpui::Keystroke::parse(key).expect("a key");
    cx.simulate_event(KeyUpEvent { keystroke });
}

#[gpui::test]
fn the_search_is_moved_by_bound_keys_in_the_bar_too(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    feed(&pane, "one two one two one", cx);
    // Ghostty's own, with no search open: the program's.
    cx.simulate_keystrokes("escape");
    assert_eq!(written(&pane, cx), "\x1b");
    let mac = cfg!(target_os = "macos");
    cx.simulate_keystrokes(if mac { "cmd-f" } else { "ctrl-shift-f" });
    cx.simulate_input("one");
    assert_eq!(counted(&pane, cx), (3, None));
    cx.simulate_keystrokes("escape");
    pane.update(cx, |pane, _| assert!(pane.matches().is_none()));
    assert_eq!(written(&pane, cx), "");

    let keys = [
        "performable:ctrl+n=navigate_search:next",
        "performable:ctrl+p=navigate_search:previous",
        "performable:ctrl+q=end_search",
        "performable:ctrl+s=search_selection",
        "performable:ctrl+r=search:",
        "ctrl+t=search:two",
        "ctrl+a=select_all",
        "o=end_search",
    ];
    bind(&pane, &keys, cx);
    cx.simulate_keystrokes("ctrl-n ctrl-p ctrl-q ctrl-s ctrl-r");
    assert_eq!(written(&pane, cx), "\x0e\x10\x11\x13\x12", "nothing to do it to");
    cx.simulate_keystrokes("ctrl-t");
    assert_eq!(counted(&pane, cx), (2, None));
    cx.simulate_keystrokes("ctrl-n");
    assert_eq!(counted(&pane, cx), (2, Some(0)));
    cx.simulate_keystrokes("ctrl-n");
    assert_eq!(counted(&pane, cx), (2, Some(1)));
    cx.simulate_keystrokes("ctrl-p");
    assert_eq!(counted(&pane, cx), (2, Some(0)));
    // The bar opens with what is selected, and a letter is typed in it
    // whatever it is bound to in the terminal.
    drag(&pane, (0, 0), (3, 0), cx);
    assert_eq!(selected(&pane, cx).as_deref(), Some("one"));
    cx.simulate_keystrokes("ctrl-s");
    assert_eq!(counted(&pane, cx), (3, None));
    cx.simulate_input("two o");
    assert_eq!(counted(&pane, cx), (2, None));
    // The keyboard is the terminal's, and the search goes on.
    let place = cell(&pane, 30, 5, cx);
    cx.simulate_click(place, gpui::Modifiers::none());
    cx.simulate_keystrokes("ctrl-n");
    assert_eq!(counted(&pane, cx), (2, Some(0)));
    cx.simulate_keystrokes("ctrl-r");
    pane.update(cx, |pane, _| assert!(pane.matches().is_none()));
    assert_eq!(written(&pane, cx), "");
}

/// A program that hears of keys let go of hears only of those it had.
#[gpui::test]
fn a_key_that_opened_or_closed_the_bar_is_not_the_programs(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    feed(&pane, "\x1b[>11u", cx);
    bind(&pane, &["ctrl+f=start_search", "performable:escape=end_search"], cx);
    cx.simulate_keystrokes("ctrl-f");
    // Let go of in the bar.
    release("ctrl-f", cx);
    cx.simulate_keystrokes("escape");
    pane.update(cx, |pane, _| assert!(pane.matches().is_none()));
    release("escape", cx);
    assert_eq!(written(&pane, cx), "");
    // The same key again is a key like any.
    cx.simulate_keystrokes("f");
    release("f", cx);
    let heard = written(&pane, cx);
    assert!(heard.contains(":3u"), "{heard:?}");
    // The field's own Escape, bound to nothing.
    bind(&pane, &["ctrl+f=start_search"], cx);
    cx.simulate_keystrokes("ctrl-f escape");
    pane.update(cx, |pane, _| assert!(pane.matches().is_none()));
    release("escape", cx);
    assert_eq!(written(&pane, cx), "");
}

#[gpui::test]
fn matches_have_the_persons_colours(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    feed(&pane, "o\x1b[38;2;1;2;3mne\x1b[m one", cx);
    cx.dispatch_action(edit::Find);
    cx.simulate_input("one");
    let colors = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        pane.update(cx, |pane, _| {
            let marks = pane.marks(&pane.frame).into_iter();
            marks.map(|mark| (mark.cols, mark.colors)).collect::<Vec<_>>()
        })
    };
    let (found, black) = (Rgb::new(0xff, 0xe0, 0x82), Rgb::new(0, 0, 0));
    assert_eq!(colors(cx), [(0..3, (found, black)), (4..7, (found, black))]);
    let change = |settings: &mut TerminalSettings| {
        let red = CellColor::Color(ghostty_config::Rgb::new(255, 0, 0));
        settings.found = (CellColor::Foreground, CellColor::Background);
        settings.chosen = (red, CellColor::Foreground);
    };
    apply(&pane, change, cx);
    cx.simulate_keystrokes("enter");
    let screen = pane.update(cx, |pane, _| pane.frame.colors.clone());
    let own = Rgb::new(1, 2, 3);
    let expected = [
        (0..1, (screen.foreground, screen.background)),
        (1..3, (own, screen.background)),
        (4..7, (Rgb::new(255, 0, 0), screen.foreground)),
    ];
    assert_eq!(colors(cx), expected);
}

#[gpui::test]
fn plain_addresses_are_links_only_as_the_person_says(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    feed(&pane, "https://plain.example \x1b]8;;https://own.example\x07own\x1b]8;;\x07", cx);
    let key = cx.update(|_, cx| gpui::Modifiers::secondary_key(cx));
    let place = cell(&pane, 3, 0, cx);
    cx.simulate_mouse_move(place, None, key);
    pane.update(cx, |pane, _| assert!(pane.link.is_some()));
    apply(&pane, |settings| settings.plain_links = false, cx);
    pane.update(cx, |pane, _| assert!(pane.link.is_none(), "at once"));
    cx.simulate_click(place, key);
    assert_eq!(cx.opened_url(), None);
    let own = cell(&pane, 23, 0, cx);
    cx.simulate_click(own, key);
    assert_eq!(cx.opened_url().as_deref(), Some("https://own.example"));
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
    cx.dispatch_action(edit::Find);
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
fn the_guard_is_the_persons_to_turn_off(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    let (asking, told) = guarded(&pane, cx);
    let told = || told.lock().unwrap().clone();
    asking.store(true, Ordering::SeqCst);
    a_while(cx);
    assert_eq!(told(), [true]);
    apply(&pane, |settings| settings.auto_secure_input = false, cx);
    assert_eq!(told(), [true, false], "at once");
    a_while(cx);
    cx.deactivate_window();
    cx.update(|window, _| window.activate_window());
    a_while(cx);
    assert_eq!(told(), [true, false]);
    apply(&pane, |settings| settings.auto_secure_input = true, cx);
    a_while(cx);
    assert_eq!(told(), [true, false, true]);
}

/// By hand it is on without a question, and only while the pane has the keyboard.
#[gpui::test]
fn the_guard_is_the_persons_to_leave_on(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    let (asking, told) = guarded(&pane, cx);
    let told = || told.lock().unwrap().clone();
    let said = Arc::new(Mutex::new(0));
    let counts = said.clone();
    let _subscription = cx.update(|_, cx| {
        cx.subscribe(&pane, move |_, event, _| {
            *counts.lock().unwrap() += usize::from(matches!(event, PaneEvent::Guarded));
        })
    });
    apply(&pane, |settings| settings.secure_input = true, cx);
    assert_eq!(told(), [true], "at once");
    // A question that comes and goes changes nothing.
    for is_asked in [true, false] {
        asking.store(is_asked, Ordering::SeqCst);
        a_while(cx);
        assert_eq!(told(), [true]);
    }
    cx.deactivate_window();
    assert_eq!(told(), [true, false]);
    cx.update(|window, _| window.activate_window());
    a_while(cx);
    assert_eq!(told(), [true, false, true]);
    apply(&pane, |settings| settings.secure_input = false, cx);
    a_while(cx);
    assert_eq!(told(), [true, false, true, false]);
    assert_eq!(*said.lock().unwrap(), 4);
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

fn apply(pane: &Pane, change: impl FnOnce(&mut TerminalSettings), cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        pane.update(cx, |pane, cx| {
            let mut settings = pane.settings().clone();
            change(&mut settings);
            pane.apply(settings, window, cx);
        });
    });
    cx.run_until_parked();
}

fn bind(pane: &Pane, lines: &[&str], cx: &mut VisualTestContext) {
    let keys = ghostty_config::Keybinds::of(lines);
    apply(pane, |settings| settings.keybinds = keys, cx);
    written(pane, cx);
}

#[gpui::test]
fn settings_change_and_the_screen_stays(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    let lines: String = (0..60).map(|line| format!("line {line}\r\n")).collect();
    feed(&pane, &(lines + "\x1b[31mred"), cx);
    drag(&pane, (0, 1), (3, 1), cx);
    let look = |cx: &mut VisualTestContext| {
        pane.update(cx, |pane, _| {
            let red = pane.frame.rows[usize::from(pane.frame.cursor.at.unwrap().1)].content.clone();
            (pane.grid(), pane.corner, pane.frame.cursor.shape, red.style(red.cells[0]).foreground)
        })
    };
    let (grid, corner, ..) = look(cx);
    let held = |cx: &mut VisualTestContext| {
        pane.update(cx, |pane, _| {
            pane.terminal.with(|terminal| {
                let all = terminal.all().unwrap();
                terminal.text(&all, TextFormat::Plain)
            })
        })
    };
    let before = held(cx);
    apply(
        &pane,
        |settings| {
            settings.font_size *= 2.0;
            settings.padding.left = 40.0;
            settings.cursor = CursorShape::Bar;
            settings.cursor_blinks = false;
            settings.colors.palette[1] = Rgb::new(1, 2, 3);
            settings.colors.background = Rgb::new(255, 255, 255);
        },
        cx,
    );
    let (larger, moved, shape, red) = look(cx);
    assert!(larger.cols < grid.cols && larger.rows < grid.rows, "{larger:?} {grid:?}");
    // On a pixel of the screen, which Ghostty's own padding isn't everywhere.
    assert_eq!((moved.x, corner.x > px(0.0)), (px(40.0), true));
    assert_eq!((shape, red), (CursorShape::Bar, Rgb::new(1, 2, 3)));
    assert_eq!(held(cx), before);
    assert_eq!(selected(&pane, cx).as_deref(), Some("lin"));
    let background = pane.update(cx, |pane, _| pane.frame.colors.background);
    assert_eq!(background, Rgb::new(255, 255, 255));
    // The same again draws nothing.
    let frames = pane.update(cx, |pane, _| pane.stats().frames);
    apply(&pane, |_| {}, cx);
    assert_eq!(pane.update(cx, |pane, _| pane.stats().frames), frames);
}

#[gpui::test]
fn bound_keys_write_what_they_say(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    let lines = [
        r"ctrl+a=text:\x15hi\n",
        "ctrl+b=csi:17~",
        "ctrl+c=esc:b",
        "ctrl+d=ignore",
        "unconsumed:ctrl+e=text:+",
        "performable:ctrl+f=copy_to_clipboard",
        "cmd+k=text:k",
    ];
    bind(&pane, &lines, cx);
    for (keys, bytes) in [
        ("ctrl-a", "\x15hi\n"),
        ("ctrl-b", "\x1b[17~"),
        ("ctrl-c", "\x1bb"),
        ("ctrl-d", ""),
        ("ctrl-e", "+\x05"),
        // Nothing is selected: it is the program's.
        ("ctrl-f", "\x06"),
        ("cmd-k", "k"),
        ("ctrl-g", "\x07"),
    ] {
        cx.simulate_keystrokes(keys);
        assert_eq!(written(&pane, cx), bytes, "{keys}");
    }
    // Its letting go is not told of either.
    feed(&pane, "\x1b[>3u", cx);
    for (key, told) in [("ctrl-d", false), ("ctrl-g", true)] {
        let keystroke = gpui::Keystroke::parse(key).unwrap();
        cx.simulate_event(KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: false,
            prefer_character_input: false,
        });
        written(&pane, cx);
        cx.simulate_event(KeyUpEvent { keystroke });
        assert_eq!(!written(&pane, cx).is_empty(), told, "{key}");
    }
}

#[gpui::test]
fn bound_keys_move_the_view_and_the_selection(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    let lines: String = (0..200).map(|line| format!("line {line}\r\n")).collect();
    feed(&pane, &lines, cx);
    let binds = [
        "ctrl+t=scroll_to_top",
        "ctrl+b=scroll_to_bottom",
        "ctrl+r=scroll_to_row:50",
        "ctrl+d=scroll_page_down",
        "ctrl+l=scroll_page_lines:-3",
        "ctrl+a=adjust_selection:right",
        "ctrl+s=select_all",
        "ctrl+c=copy_to_clipboard",
        "ctrl+k=clear_screen",
    ];
    bind(&pane, &binds, cx);
    let first = |cx: &mut VisualTestContext| {
        pane.update(cx, |pane, _| pane.terminal.with(|terminal| terminal.scroll_position().first))
    };
    let rows = u64::from(pane.update(cx, |pane, _| pane.grid().rows));
    for (keys, at) in [
        ("ctrl-t", 0),
        ("ctrl-r", 50),
        ("ctrl-d", 50 + rows),
        ("ctrl-l", 47 + rows),
        ("ctrl-b", 201 - rows),
    ] {
        cx.simulate_keystrokes(keys);
        assert_eq!(first(cx), at, "{keys}");
    }
    drag(&pane, (0, 1), (3, 1), cx);
    cx.simulate_keystrokes("ctrl-a ctrl-c");
    let copied = cx.update(|_, cx| pane.read(cx).clipboards.read(Clipboard::Standard, cx));
    assert_eq!(copied.as_deref(), Some("line"));
    cx.simulate_keystrokes("ctrl-s");
    assert!(selected(&pane, cx).unwrap().lines().count() >= 200);
    cx.simulate_keystrokes("ctrl-k");
    assert_eq!(selected(&pane, cx), None);
    assert_eq!(pane.update(cx, |pane, _| pane.text()).trim(), "");
    assert_eq!(written(&pane, cx), "");
}

#[gpui::test]
fn the_font_grows_by_keys_and_outlives_a_reload(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    let lines = ["ctrl+p=increase_font_size:3", "ctrl+m=decrease_font_size:500"];
    bind(&pane, &[&lines[..], &["ctrl+0=reset_font_size"]].concat(), cx);
    let size = |cx: &mut VisualTestContext| pane.update(cx, |pane, _| pane.font_size());
    let own = size(cx);
    cx.simulate_keystrokes("ctrl-p");
    let larger = size(cx);
    assert!((larger - own - 3.0 * crate::settings::POINT).abs() < 0.01);
    apply(&pane, |settings| settings.font_size = 20.0, cx);
    assert_eq!(size(cx), larger);
    cx.simulate_keystrokes("ctrl-0");
    assert_eq!(size(cx), 20.0);
    cx.simulate_keystrokes("ctrl-m");
    assert_eq!(size(cx), crate::settings::POINT);
}

#[gpui::test]
fn what_the_pane_cant_do_is_the_apps(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    bind(&pane, &["ctrl+n=new_split:right"], cx);
    let asked = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let told = asked.clone();
    cx.update(|_, cx| {
        cx.subscribe(&pane, move |_, event, _| {
            if let PaneEvent::Asked(action) = event {
                told.borrow_mut().push(action.name());
            }
        })
        .detach();
    });
    cx.simulate_keystrokes("ctrl-n");
    assert_eq!(*asked.borrow(), ["new_split"]);
    assert_eq!(written(&pane, cx), "");
}

#[gpui::test]
fn the_clipboard_is_as_open_as_the_person_says(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    let clipboard = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| pane.read(cx).clipboards.read(Clipboard::Standard, cx))
    };
    let (write, read) = ("\x1b]52;c;c2VjcmV0\x07", "\x1b]52;c;?\x07");
    apply(&pane, |settings| settings.clipboard_write = ClipboardAccess::Deny, cx);
    feed(&pane, write, cx);
    assert_eq!(clipboard(cx), None);
    apply(&pane, |settings| settings.clipboard_write = ClipboardAccess::Ask, cx);
    feed(&pane, write, cx);
    assert!(cx.pending_prompt().unwrap().1.contains("secret"));
    cx.simulate_prompt_answer("Deny");
    cx.run_until_parked();
    assert_eq!(clipboard(cx), None);
    feed(&pane, write, cx);
    cx.simulate_prompt_answer("Allow");
    cx.run_until_parked();
    assert_eq!(clipboard(cx).as_deref(), Some("secret"));

    written(&pane, cx);
    apply(&pane, |settings| settings.clipboard_read = ClipboardAccess::Deny, cx);
    feed(&pane, read, cx);
    assert_eq!(written(&pane, cx), "\x1b]52;c;\x1b\\");
    apply(&pane, |settings| settings.clipboard_read = ClipboardAccess::Allow, cx);
    feed(&pane, read, cx);
    assert_eq!(written(&pane, cx), "\x1b]52;c;c2VjcmV0\x1b\\");
    assert!(!cx.has_pending_prompt());
}

#[gpui::test]
fn pastes_are_asked_about_as_the_person_says(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    put_on_clipboard(&pane, "one\ntwo", cx);
    apply(&pane, |settings| settings.paste_protection = false, cx);
    cx.dispatch_action(edit::Paste);
    assert_eq!(written(&pane, cx), "one\rtwo");
    feed(&pane, "\x1b[?2004h", cx);
    apply(
        &pane,
        |settings| {
            settings.paste_protection = true;
            settings.paste_bracketed_safe = false;
        },
        cx,
    );
    cx.dispatch_action(edit::Paste);
    assert_eq!(written(&pane, cx), "");
    cx.simulate_prompt_answer("Paste");
    assert_eq!(written(&pane, cx), "\x1b[200~one\ntwo\x1b[201~");
}

#[gpui::test]
fn selecting_and_scrolling_are_the_persons_to_set(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    feed(&pane, &"word\r\n".repeat(200), cx);
    let clipboards = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let clipboards = &pane.read(cx).clipboards;
            [Clipboard::Standard, Clipboard::Primary].map(|one| clipboards.read(one, cx).is_some())
        })
    };
    apply(&pane, |settings| settings.copy_on_select = CopyOnSelect::None, cx);
    drag(&pane, (0, 1), (3, 1), cx);
    assert_eq!(clipboards(cx), [false, false]);
    apply(&pane, |settings| settings.copy_on_select = CopyOnSelect::Clipboard, cx);
    drag(&pane, (0, 2), (3, 2), cx);
    assert_eq!(clipboards(cx), [true, false]);

    let first = |cx: &mut VisualTestContext| {
        pane.update(cx, |pane, _| pane.terminal.with(|terminal| terminal.scroll_position().first))
    };
    let notch = if cfg!(target_os = "macos") { 1.0 } else { 3.0 };
    let last = first(cx);
    wheel(&pane, ScrollDelta::Lines(point(0., notch)), cx);
    assert_eq!(last - first(cx), 3);
    apply(&pane, |settings| settings.scroll.discrete = 10.0, cx);
    wheel(&pane, ScrollDelta::Lines(point(0., notch)), cx);
    assert_eq!(last - first(cx), 13);
}

#[gpui::test]
fn the_cursor_may_have_the_cells_colours(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    feed(&pane, "\x1b[38;2;1;2;3;48;2;4;5;6mx\r", cx);
    let colors =
        |cx: &mut VisualTestContext| pane.update(cx, |pane, _| pane.cursor_colors(&pane.frame));
    let own = pane.update(cx, |pane, _| pane.frame.colors.clone());
    assert_eq!(colors(cx), (own.foreground, own.background));
    apply(
        &pane,
        |settings| {
            settings.cursor_color = Some(CellColor::Foreground);
            settings.cursor_text = Some(CellColor::Background);
        },
        cx,
    );
    assert_eq!(colors(cx), (Rgb::new(1, 2, 3), Rgb::new(4, 5, 6)));
    // A program's own is before it.
    feed(&pane, "\x1b]12;#070809\x07", cx);
    assert_eq!(colors(cx).0, Rgb::new(7, 8, 9));
}
