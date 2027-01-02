//! Keys, the mouse, focus and pastes, against the bytes programs know.

mod common;

use common::{fed, terminal};
use ghostty_vt::{
    Key, KeyAction, KeyPress, Modifiers, MouseAction, MouseButton, MouseEvent, OptionAsAlt,
    Terminal, UnsafePaste,
};

fn press(key: Key, modifiers: Modifiers, text: &'static str) -> KeyPress<'static> {
    let unshifted = text.chars().next().map(|char| char.to_ascii_lowercase());
    KeyPress { key, modifiers, text, unshifted, ..KeyPress::default() }
}

#[track_caller]
fn sends(terminal: &mut Terminal, press: KeyPress, expected: &str) {
    let bytes = String::from_utf8(terminal.encode_key(&press)).expect("text");
    assert_eq!(bytes, expected, "{press:?}");
}

const NONE: Modifiers = Modifiers::NONE;
const SHIFT: Modifiers = Modifiers::SHIFT;
const CONTROL: Modifiers = Modifiers::CONTROL;
const ALT: Modifiers = Modifiers::ALT;

#[test]
fn keys_as_they_always_were() {
    let mut terminal = terminal(80, 24);
    let shifted = KeyPress { consumed: SHIFT, ..press(Key::A, SHIFT, "A") };
    for (press, bytes) in [
        (press(Key::A, NONE, "a"), "a"),
        (shifted, "A"),
        (press(Key::A, CONTROL, "a"), "\x01"),
        (press(Key::C, CONTROL, "c"), "\x03"),
        (press(Key::Enter, NONE, ""), "\r"),
        (press(Key::Tab, NONE, ""), "\t"),
        (press(Key::Tab, SHIFT, ""), "\x1b[Z"),
        (press(Key::Escape, NONE, ""), "\x1b"),
        (press(Key::Backspace, NONE, ""), "\x7f"),
        (press(Key::Backspace, CONTROL, ""), "\x08"),
        (press(Key::ArrowUp, NONE, ""), "\x1b[A"),
        (press(Key::ArrowRight, CONTROL, ""), "\x1b[1;5C"),
        (press(Key::ArrowLeft, SHIFT, ""), "\x1b[1;2D"),
        (press(Key::Home, NONE, ""), "\x1b[H"),
        (press(Key::End, NONE, ""), "\x1b[F"),
        (press(Key::PageUp, NONE, ""), "\x1b[5~"),
        (press(Key::Delete, NONE, ""), "\x1b[3~"),
        (press(Key::F1, NONE, ""), "\x1bOP"),
        (press(Key::F5, NONE, ""), "\x1b[15~"),
        (press(Key::F5, SHIFT, ""), "\x1b[15;2~"),
        // What an input method or a layout made goes as it is.
        (press(Key::Unidentified, NONE, "\u{15f}"), "\u{15f}"),
        // Nothing for a key let go, or a character half made.
        (KeyPress { action: KeyAction::Release, ..press(Key::A, NONE, "a") }, ""),
        (KeyPress { composing: true, ..press(Key::E, NONE, "e") }, ""),
    ] {
        sends(&mut terminal, press, bytes);
    }
    terminal.feed(b"\x1b[?1h");
    sends(&mut terminal, press(Key::ArrowUp, NONE, ""), "\x1bOA");
    sends(&mut terminal, press(Key::Home, NONE, ""), "\x1bOH");
}

#[test]
fn keys_with_modify_other_keys() {
    let mut terminal = fed(80, 24, "\x1b[>4;2m");
    sends(&mut terminal, press(Key::A, CONTROL, "a"), "\x1b[27;5;97~");
    sends(&mut terminal, press(Key::A, NONE, "a"), "a");
    terminal.feed(b"\x1b[>4;0m");
    sends(&mut terminal, press(Key::A, CONTROL, "a"), "\x01");
}

#[test]
fn keys_by_the_kitty_protocol() {
    let mut terminal = fed(80, 24, "\x1b[>1u");
    sends(&mut terminal, press(Key::A, NONE, "a"), "a");
    sends(&mut terminal, press(Key::Escape, NONE, ""), "\x1b[27u");
    sends(&mut terminal, press(Key::A, CONTROL, "a"), "\x1b[97;5u");
    sends(&mut terminal, press(Key::Enter, SHIFT, ""), "\x1b[13;2u");
    // Every key as an escape, releases and repeats told, and the text.
    terminal.feed(b"\x1b[=31u");
    sends(&mut terminal, press(Key::A, NONE, "a"), "\x1b[97;;97u");
    let release = KeyPress { action: KeyAction::Release, ..press(Key::A, NONE, "") };
    sends(&mut terminal, KeyPress { unshifted: Some('a'), ..release }, "\x1b[97;1:3u");
    let repeat = KeyPress { action: KeyAction::Repeat, ..press(Key::ArrowUp, NONE, "") };
    sends(&mut terminal, repeat, "\x1b[1;1:2A");
    terminal.feed(b"\x1b[<u");
    sends(&mut terminal, press(Key::Escape, NONE, ""), "\x1b");
}

#[test]
fn alt_is_an_escape_before_the_key() {
    let mut terminal = terminal(80, 24);
    if cfg!(target_os = "macos") {
        // Option types characters until it is asked to be Alt; then the pane
        // gives what the key types without it.
        let right = ALT | Modifiers::RIGHT_ALT;
        let typed = |modifiers| KeyPress {
            consumed: ALT,
            unshifted: Some('a'),
            ..press(Key::A, modifiers, "\u{e5}")
        };
        assert!(!terminal.option_is_alt(ALT));
        sends(&mut terminal, typed(ALT), "\u{e5}");
        terminal.set_option_as_alt(OptionAsAlt::Both);
        assert!(terminal.option_is_alt(right) && !terminal.option_is_alt(NONE));
        sends(&mut terminal, press(Key::A, ALT, "a"), "\x1ba");
        terminal.set_option_as_alt(OptionAsAlt::Left);
        assert!(terminal.option_is_alt(ALT) && !terminal.option_is_alt(right));
        sends(&mut terminal, press(Key::A, ALT, "a"), "\x1ba");
        sends(&mut terminal, typed(right), "\u{e5}");
    } else {
        sends(&mut terminal, press(Key::A, ALT, "a"), "\x1ba");
    }
}

fn mouse(action: MouseAction, button: Option<MouseButton>, x: f32, y: f32) -> MouseEvent {
    MouseEvent { action, button, modifiers: NONE, x, y }
}

#[test]
fn the_mouse_in_every_format() {
    use MouseAction::{Motion, Press, Release};
    let left = Some(MouseButton::Left);
    let mut terminal = terminal(80, 24);
    // The third column of the second row; a cell is 10 by 20.
    let (x, y) = (25.0, 25.0);
    assert_eq!(terminal.encode_mouse(&mouse(Press, left, x, y)), b"", "not asked for");
    terminal.feed(b"\x1b[?1000h");
    assert_eq!(terminal.encode_mouse(&mouse(Press, left, x, y)), b"\x1b[M #\"");
    assert_eq!(terminal.encode_mouse(&mouse(Release, left, x, y)), b"\x1b[M##\"");
    terminal.feed(b"\x1b[?1006h");
    assert_eq!(terminal.encode_mouse(&mouse(Press, left, x, y)), b"\x1b[<0;3;2M");
    assert_eq!(terminal.encode_mouse(&mouse(Motion, left, 95.0, y)), b"", "motion not asked for");
    assert_eq!(terminal.encode_mouse(&mouse(Release, left, x, y)), b"\x1b[<0;3;2m");
    let wheel = Some(MouseButton::WheelUp);
    assert_eq!(terminal.encode_mouse(&mouse(Press, wheel, x, y)), b"\x1b[<64;3;2M");
    let held = MouseEvent { modifiers: SHIFT | CONTROL, ..mouse(Press, left, x, y) };
    assert_eq!(terminal.encode_mouse(&held), b"\x1b[<20;3;2M");

    terminal.feed(b"\x1b[?1003h");
    assert_eq!(terminal.encode_mouse(&mouse(Motion, None, x, y)), b"\x1b[<35;3;2M");
    assert_eq!(terminal.encode_mouse(&mouse(Motion, None, x + 2.0, y)), b"", "the same cell");
    assert_eq!(terminal.encode_mouse(&mouse(Motion, None, x + 10.0, y)), b"\x1b[<35;4;2M");
    terminal.feed(b"\x1b[?1016h");
    assert_eq!(terminal.encode_mouse(&mouse(Press, left, x, y)), b"\x1b[<0;25;25M");
}

#[test]
fn focus_is_told_when_asked() {
    let mut terminal = terminal(80, 24);
    assert_eq!(terminal.encode_focus(true), b"");
    terminal.feed(b"\x1b[?1004h");
    assert_eq!(terminal.encode_focus(true), b"\x1b[I");
    assert_eq!(terminal.encode_focus(false), b"\x1b[O");
}

#[test]
fn a_paste_never_runs_a_command_unasked() {
    let mut terminal = terminal(80, 24);
    assert_eq!(terminal.paste("ls", false).expect("safe"), b"ls");
    assert_eq!(terminal.paste("ls\nrm", false), Err(UnsafePaste));
    assert_eq!(terminal.paste("ls\nrm", true).expect("sure"), b"ls\rrm");
    terminal.feed(b"\x1b[?2004h");
    let wrapped = terminal.paste("ls\nrm \u{15f}", false).expect("in brackets");
    assert_eq!(wrapped, "\x1b[200~ls\nrm \u{15f}\x1b[201~".as_bytes());
    // Text that would end the bracket itself, even when the person is sure.
    let escape = "a\x1b[201~rm\n";
    assert_eq!(terminal.paste(escape, false), Err(UnsafePaste));
    let sure = String::from_utf8(terminal.paste(escape, true).expect("sure")).expect("text");
    assert_eq!(sure.matches("\x1b[201~").count(), 1, "{sure:?}");
    assert!(sure.ends_with("\x1b[201~"));
    assert_eq!(terminal.insert("x", false).expect("safe"), b"\x1b[200~x\x1b[201~");
    // What the terminal says of itself meanwhile is not mixed in.
    terminal.feed(b"\x1b[5n");
    terminal.paste("y", false).expect("safe");
    assert_eq!(terminal.take_output().replies, b"\x1b[0n");
}

#[test]
fn a_long_paste_is_whole() {
    let mut terminal = terminal(80, 24);
    let text = "\u{15f}\u{65e5}x ".repeat(200_000);
    assert_eq!(terminal.paste(&text, false).expect("safe"), text.as_bytes());
}
