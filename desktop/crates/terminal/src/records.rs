//! Keys for a Windows console (`win32-input-mode`, `CSI ? 9001 h`): as the
//! records its programs read, `CSI Vk ; Sc ; Uc ; Kd ; Cs ; Rc _`.
//!
//! A `ConPTY` asks for them as it starts. It takes a terminal's usual bytes
//! too, and makes records of them, but some keys are lost on the way: Escape
//! waits for what comes next and is forgotten, and Enter with Shift, or
//! Control with a digit, have no bytes at all. So what types text goes as
//! text, and the other keys as this. A program that reads bytes on the other
//! side (vim, a shell of WSL's) gets the usual ones: the console makes them.

use crate::keys::Stroke;
use ghostty_vt::{Key, KeyAction, Modifiers};

const ALT: u32 = 0x2;
const CONTROL: u32 = 0x8;
const SHIFT: u32 = 0x10;
const NUM_LOCK: u32 = 0x20;
const CAPS_LOCK: u32 = 0x80;
/// The arrows and their neighbours, as opposed to the number pad's.
const ENHANCED: u32 = 0x100;

/// None for what isn't told so: text, and keys whose number depends on a
/// layout we don't know, which go as bytes do elsewhere.
pub fn encode(stroke: &Stroke, action: KeyAction) -> Option<Vec<u8>> {
    let held = |modifier| stroke.modifiers.contains(modifier);
    let (control, alt) = (held(Modifiers::CONTROL), held(Modifiers::ALT));
    let types = !stroke.text.is_empty();
    if held(Modifiers::SUPER) || (types && !control && !alt) {
        return None;
    }
    let (number, char, enhanced) = match named(stroke.key, control) {
        Some(named) => named,
        None => {
            let char = stroke.unshifted?;
            let number = printed(char)?;
            let typed = match stroke.text.encode_utf16().next() {
                Some(unit) if !control => unit,
                _ if control && !alt => controlled(char),
                _ => 0,
            };
            (number, typed, false)
        }
    };
    let mut state = if enhanced { ENHANCED } else { 0 };
    for (modifier, bit) in [
        (Modifiers::SHIFT, SHIFT),
        (Modifiers::CONTROL, CONTROL),
        (Modifiers::ALT, ALT),
        (Modifiers::CAPS_LOCK, CAPS_LOCK),
        (Modifiers::NUM_LOCK, NUM_LOCK),
    ] {
        if held(modifier) {
            state |= bit;
        }
    }
    let down = u8::from(action != KeyAction::Release);
    Some(format!("\x1b[{number};0;{char};{down};{state};1_").into_bytes())
}

/// The virtual key, what it types and whether it is one of the enhanced.
fn named(key: Key, control: bool) -> Option<(u16, u16, bool)> {
    let either = |with: u16, without: u16| if control { with } else { without };
    Some(match key {
        Key::Backspace => (0x08, either(0x7f, 0x08), false),
        Key::Tab => (0x09, 0x09, false),
        Key::Enter => (0x0d, either(0x0a, 0x0d), false),
        Key::NumpadEnter => (0x0d, either(0x0a, 0x0d), true),
        Key::Escape => (0x1b, 0x1b, false),
        Key::Space => (0x20, 0x20, false),
        Key::PageUp => (0x21, 0, true),
        Key::PageDown => (0x22, 0, true),
        Key::End => (0x23, 0, true),
        Key::Home => (0x24, 0, true),
        Key::ArrowLeft => (0x25, 0, true),
        Key::ArrowUp => (0x26, 0, true),
        Key::ArrowRight => (0x27, 0, true),
        Key::ArrowDown => (0x28, 0, true),
        Key::Insert => (0x2d, 0, true),
        Key::Delete => (0x2e, 0, true),
        Key::ContextMenu => (0x5d, 0, true),
        _ => {
            let first = Key::F1 as i32;
            let at = (key as i32).checked_sub(first).filter(|at| (0..24).contains(at))?;
            (0x70 + u16::try_from(at).ok()?, 0, false)
        }
    })
}

/// The virtual key that types this. The marks are an American keyboard's: on
/// others they are other keys, and only the character is right.
fn printed(char: char) -> Option<u16> {
    Some(match char {
        'a'..='z' | '0'..='9' => char.to_ascii_uppercase() as u16,
        ';' => 0xba,
        '=' => 0xbb,
        ',' => 0xbc,
        '-' => 0xbd,
        '.' => 0xbe,
        '/' => 0xbf,
        '`' => 0xc0,
        '[' => 0xdb,
        '\\' => 0xdc,
        ']' => 0xdd,
        '\'' => 0xde,
        _ => return None,
    })
}

/// What a key types with Control, if anything.
fn controlled(char: char) -> u16 {
    match char {
        'a'..='z' | '[' | '\\' | ']' => char as u16 & 0x1f,
        '-' => 0x1f,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::Keystroke;

    fn told(source: &'static str, key_char: Option<&str>, action: KeyAction) -> Option<String> {
        let mut stroke = Keystroke::parse(source).unwrap();
        stroke.key_char = key_char.map(str::to_owned);
        let bytes = encode(&Stroke::from_gpui(&stroke, false), action)?;
        Some(String::from_utf8(bytes).unwrap())
    }

    #[test]
    fn keys_are_the_records_a_console_would_have_made() {
        for (key, record) in [
            ("escape", "27;0;27;1;0"),
            ("enter", "13;0;13;1;0"),
            ("shift-enter", "13;0;13;1;16"),
            ("ctrl-enter", "13;0;10;1;8"),
            ("shift-tab", "9;0;9;1;16"),
            ("backspace", "8;0;8;1;0"),
            ("ctrl-backspace", "8;0;127;1;8"),
            ("ctrl-c", "67;0;3;1;8"),
            ("ctrl-shift-c", "67;0;3;1;24"),
            ("ctrl-1", "49;0;0;1;8"),
            ("ctrl-[", "219;0;27;1;8"),
            ("ctrl-space", "32;0;32;1;8"),
            ("alt-b", "66;0;98;1;2"),
            ("ctrl-alt-b", "66;0;0;1;10"),
            ("ctrl-left", "37;0;0;1;264"),
            ("delete", "46;0;0;1;256"),
            ("f1", "112;0;0;1;0"),
            ("f24", "135;0;0;1;0"),
        ] {
            let expected = Some(format!("\x1b[{record};1_"));
            assert_eq!(told(key, None, KeyAction::Press), expected, "{key}");
        }
        let release = told("escape", None, KeyAction::Release);
        assert_eq!(release.as_deref(), Some("\x1b[27;0;27;0;0;1_"));
    }

    #[test]
    fn text_and_what_only_a_layout_knows_are_left_to_bytes() {
        for action in [KeyAction::Press, KeyAction::Repeat, KeyAction::Release] {
            assert_eq!(told("a", Some("a"), action), None);
            assert_eq!(told("space", Some(" "), action), None);
            // AltGr, which a Mac doesn't have.
            if !cfg!(target_os = "macos") {
                assert_eq!(told("ctrl-alt-q", Some("@"), action), None);
            }
            assert_eq!(told("alt-ğ", Some("ğ"), action), None);
            assert_eq!(told("cmd-c", None, action), None);
        }
    }
}
