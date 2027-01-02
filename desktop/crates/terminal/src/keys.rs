//! A key as the system tells of it, made into the one Ghostty's encoder takes.
//!
//! GPUI says what a key types, not which key it is, nor which Option is held.
//! On a Mac both are read from the event itself ([`native`]); elsewhere the
//! key is guessed from what it types, as if the keyboard were an American one,
//! which matters only to programs that ask for the Kitty protocol.

use ghostty_vt::{Key, KeyAction, KeyPress, Modifiers};
use gpui::Keystroke;

/// A key pressed or let go, before the terminal says what Option is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stroke {
    pub key: Key,
    pub modifiers: Modifiers,
    /// What it types, without Control.
    pub text: String,
    /// The same without Option, for when that is Alt.
    pub plain: String,
    pub unshifted: Option<char>,
    /// It begins an accent: an input method's to handle.
    pub dead: bool,
}

impl Stroke {
    pub fn press(&self, action: KeyAction, option_is_alt: bool) -> KeyPress<'_> {
        // Only a Mac's Option changes what a key types: elsewhere the text is
        // the layout's own, which `plain` can only guess at.
        let mac = cfg!(target_os = "macos");
        let text = if mac && option_is_alt { &self.plain } else { &self.text };
        // As Ghostty has it: Control and Command never make text, and the
        // others are taken to have.
        let mut consumed = Modifiers::NONE;
        for modifier in [Modifiers::SHIFT, Modifiers::CAPS_LOCK, Modifiers::NUM_LOCK] {
            if self.modifiers.contains(modifier) {
                consumed = consumed | modifier;
            }
        }
        // Off a Mac, Alt is Alt: it types nothing of its own.
        let typed_by_option = mac && !option_is_alt;
        if typed_by_option && self.modifiers.contains(Modifiers::ALT) {
            consumed = consumed | Modifiers::ALT;
        }
        KeyPress {
            key: self.key,
            action,
            modifiers: self.modifiers,
            consumed,
            // Of a key let go too: no text comes of it, but the Kitty protocol
            // names the key by what it types with Shift as well.
            text,
            unshifted: self.unshifted,
            composing: false,
        }
    }

    /// From what GPUI says alone.
    pub fn from_gpui(stroke: &Keystroke, caps_lock: bool) -> Self {
        let mut modifiers = modifiers((stroke.modifiers, caps_lock));
        let (key, unshifted, shifted) = named(&stroke.key);
        if shifted {
            modifiers = modifiers | Modifiers::SHIFT;
        }
        let printable = |text: &&str| !text.is_empty() && !text.chars().any(char::is_control);
        // What the key would type were Control or Alt not held.
        let alone = || match unshifted {
            Some(char) if shifted => stroke.key.chars().next().unwrap_or(char).to_string(),
            Some(char) if modifiers.contains(Modifiers::SHIFT) => char.to_uppercase().to_string(),
            Some(char) => char.to_string(),
            None => String::new(),
        };
        let typed = stroke.key_char.as_deref().filter(printable).map(str::to_owned);
        // Control and Alt together with a character is AltGr: neither is meant.
        let graph = stroke.modifiers.control && stroke.modifiers.alt && !cfg!(target_os = "macos");
        if let Some(text) = typed.clone().filter(|text| graph && *text != alone()) {
            let modifiers = without(modifiers, Modifiers::CONTROL | Modifiers::ALT);
            return Self { key, modifiers, plain: text.clone(), text, unshifted, dead: false };
        }
        Self {
            key,
            modifiers,
            text: typed.unwrap_or_else(&alone),
            plain: alone(),
            unshifted,
            dead: false,
        }
    }
}

fn without(modifiers: Modifiers, gone: Modifiers) -> Modifiers {
    let all = [
        Modifiers::SHIFT,
        Modifiers::CONTROL,
        Modifiers::ALT,
        Modifiers::SUPER,
        Modifiers::CAPS_LOCK,
        Modifiers::NUM_LOCK,
        Modifiers::RIGHT_ALT,
    ];
    all.into_iter()
        .filter(|one| modifiers.contains(*one) && !gone.contains(*one))
        .fold(Modifiers::NONE, |sum, one| sum | one)
}

pub fn modifiers((held, caps_lock): Held) -> Modifiers {
    let mut modifiers = Modifiers::NONE;
    for (held, modifier) in [
        (held.shift, Modifiers::SHIFT),
        (held.control, Modifiers::CONTROL),
        (held.alt, Modifiers::ALT),
        (held.platform, Modifiers::SUPER),
        (caps_lock, Modifiers::CAPS_LOCK),
    ] {
        if held {
            modifiers = modifiers | modifier;
        }
    }
    modifiers
}

/// The modifiers held, and whether Caps Lock is on.
pub type Held = (gpui::Modifiers, bool);

/// The keys whose letting go or pressing is all a change of modifiers says.
/// Caps Lock is told as pressed when it goes on and let go when it goes off,
/// as today's app does: no system says more.
pub fn changed((before, was_on): Held, (now, is_on): Held) -> Vec<(Key, bool)> {
    [
        (was_on, is_on, Key::CapsLock),
        (before.shift, now.shift, Key::ShiftLeft),
        (before.control, now.control, Key::ControlLeft),
        (before.alt, now.alt, Key::AltLeft),
        (before.platform, now.platform, Key::MetaLeft),
    ]
    .into_iter()
    .filter(|(before, now, _)| before != now)
    .map(|(_, now, key)| (key, now))
    .collect()
}

/// The key GPUI calls `name`, what it types with no modifier, and whether the
/// name is what it types with Shift.
fn named(name: &str) -> (Key, Option<char>, bool) {
    let mut chars = name.chars();
    if let (Some(char), None) = (chars.next(), chars.next()) {
        const SHIFTED: &str = "~!@#$%^&*()_+{}|:\"<>?";
        const PLAIN: &str = "`1234567890-=[]\\;',./";
        if let Some(at) = SHIFTED.find(char) {
            let plain = PLAIN.as_bytes()[at] as char;
            return (printed(plain), Some(plain), true);
        }
        let lower = char.to_lowercase().next().unwrap_or(char);
        return (printed(lower), Some(lower), lower != char);
    }
    let key = match name {
        "space" => return (Key::Space, Some(' '), false),
        "enter" => Key::Enter,
        "tab" => Key::Tab,
        "backspace" => Key::Backspace,
        "escape" => Key::Escape,
        "delete" => Key::Delete,
        "insert" => Key::Insert,
        "home" => Key::Home,
        "end" => Key::End,
        "pageup" => Key::PageUp,
        "pagedown" => Key::PageDown,
        "up" => Key::ArrowUp,
        "down" => Key::ArrowDown,
        "left" => Key::ArrowLeft,
        "right" => Key::ArrowRight,
        "menu" => Key::ContextMenu,
        _ => match name.strip_prefix('f').and_then(|number| number.parse::<usize>().ok()) {
            Some(number @ 1..=25) => FUNCTION[number - 1],
            _ => Key::Unidentified,
        },
    };
    (key, None, false)
}

const FUNCTION: [Key; 25] = [
    Key::F1,
    Key::F2,
    Key::F3,
    Key::F4,
    Key::F5,
    Key::F6,
    Key::F7,
    Key::F8,
    Key::F9,
    Key::F10,
    Key::F11,
    Key::F12,
    Key::F13,
    Key::F14,
    Key::F15,
    Key::F16,
    Key::F17,
    Key::F18,
    Key::F19,
    Key::F20,
    Key::F21,
    Key::F22,
    Key::F23,
    Key::F24,
    Key::F25,
];

/// The key that prints `char` on an American keyboard.
pub(crate) fn printed(char: char) -> Key {
    const LETTERS: [Key; 26] = [
        Key::A,
        Key::B,
        Key::C,
        Key::D,
        Key::E,
        Key::F,
        Key::G,
        Key::H,
        Key::I,
        Key::J,
        Key::K,
        Key::L,
        Key::M,
        Key::N,
        Key::O,
        Key::P,
        Key::Q,
        Key::R,
        Key::S,
        Key::T,
        Key::U,
        Key::V,
        Key::W,
        Key::X,
        Key::Y,
        Key::Z,
    ];
    const DIGITS: [Key; 10] = [
        Key::Digit0,
        Key::Digit1,
        Key::Digit2,
        Key::Digit3,
        Key::Digit4,
        Key::Digit5,
        Key::Digit6,
        Key::Digit7,
        Key::Digit8,
        Key::Digit9,
    ];
    match char {
        'a'..='z' => LETTERS[char as usize - 'a' as usize],
        '0'..='9' => DIGITS[char as usize - '0' as usize],
        ' ' => Key::Space,
        '`' => Key::Backquote,
        '\\' => Key::Backslash,
        '[' => Key::BracketLeft,
        ']' => Key::BracketRight,
        ',' => Key::Comma,
        '=' => Key::Equal,
        '-' => Key::Minus,
        '.' => Key::Period,
        '\'' => Key::Quote,
        ';' => Key::Semicolon,
        '/' => Key::Slash,
        _ => Key::Unidentified,
    }
}

/// The key event a Mac is handing out now.
#[cfg(target_os = "macos")]
pub mod native {
    use super::Stroke;
    use ghostty_vt::{Key, Modifiers};
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSEvent, NSEventModifierFlags, NSEventType};

    /// The right Option, among the bits that tell the sides apart.
    const RIGHT_OPTION: usize = 0x40;

    /// None when what is being handled is no key event of the system's: the
    /// app types into itself in its checks.
    pub fn stroke() -> Option<Stroke> {
        let event = current()?;
        let kind = event.r#type();
        if kind != NSEventType::KeyDown && kind != NSEventType::KeyUp {
            return None;
        }
        let flags = event.modifierFlags();
        let with = |flags| event.charactersByApplyingModifiers(flags).map(|text| text.to_string());
        let typed = event.characters().map(|text| text.to_string()).unwrap_or_default();
        let unshifted = with(NSEventModifierFlags::empty()).and_then(|text| text.chars().next());
        let no_control = flags.difference(NSEventModifierFlags::Control);
        let control = typed.chars().count() == 1 && typed.chars().all(|char| char < ' ');
        let text = if control { with(no_control).unwrap_or_default() } else { typed.clone() };
        let plain = with(no_control.difference(NSEventModifierFlags::Option)).unwrap_or_default();
        Some(Stroke {
            key: key(event.keyCode()),
            modifiers: modifiers(flags),
            text: printable(text),
            plain: printable(plain),
            unshifted: unshifted.filter(|char| !is_function(*char) && !char.is_control()),
            dead: kind == NSEventType::KeyDown && typed.is_empty() && unshifted.is_some(),
        })
    }

    /// The modifier key pressed or let go, by its side.
    pub fn modifier() -> Option<(Key, Modifiers)> {
        let event = current()?;
        (event.r#type() == NSEventType::FlagsChanged)
            .then(|| (key(event.keyCode()), modifiers(event.modifierFlags())))
    }

    fn current() -> Option<objc2::rc::Retained<NSEvent>> {
        NSApplication::sharedApplication(MainThreadMarker::new()?).currentEvent()
    }

    /// AppKit gives arrows and the like as characters of the private area.
    fn is_function(char: char) -> bool {
        matches!(char, '\u{f700}'..='\u{f8ff}')
    }

    fn printable(text: String) -> String {
        if text.chars().any(|char| char.is_control() || is_function(char)) {
            String::new()
        } else {
            text
        }
    }

    fn modifiers(flags: NSEventModifierFlags) -> Modifiers {
        let mut modifiers = Modifiers::NONE;
        for (flag, modifier) in [
            (NSEventModifierFlags::Shift, Modifiers::SHIFT),
            (NSEventModifierFlags::Control, Modifiers::CONTROL),
            (NSEventModifierFlags::Option, Modifiers::ALT),
            (NSEventModifierFlags::Command, Modifiers::SUPER),
            (NSEventModifierFlags::CapsLock, Modifiers::CAPS_LOCK),
        ] {
            if flags.contains(flag) {
                modifiers = modifiers | modifier;
            }
        }
        if flags.0 & RIGHT_OPTION != 0 {
            modifiers = modifiers | Modifiers::RIGHT_ALT;
        }
        modifiers
    }

    /// The `kVK_` codes of Carbon's `Events.h`, which are places.
    pub fn key(code: u16) -> Key {
        match code {
            0 => Key::A,
            1 => Key::S,
            2 => Key::D,
            3 => Key::F,
            4 => Key::H,
            5 => Key::G,
            6 => Key::Z,
            7 => Key::X,
            8 => Key::C,
            9 => Key::V,
            10 => Key::IntlBackslash,
            11 => Key::B,
            12 => Key::Q,
            13 => Key::W,
            14 => Key::E,
            15 => Key::R,
            16 => Key::Y,
            17 => Key::T,
            18 => Key::Digit1,
            19 => Key::Digit2,
            20 => Key::Digit3,
            21 => Key::Digit4,
            22 => Key::Digit6,
            23 => Key::Digit5,
            24 => Key::Equal,
            25 => Key::Digit9,
            26 => Key::Digit7,
            27 => Key::Minus,
            28 => Key::Digit8,
            29 => Key::Digit0,
            30 => Key::BracketRight,
            31 => Key::O,
            32 => Key::U,
            33 => Key::BracketLeft,
            34 => Key::I,
            35 => Key::P,
            36 => Key::Enter,
            37 => Key::L,
            38 => Key::J,
            39 => Key::Quote,
            40 => Key::K,
            41 => Key::Semicolon,
            42 => Key::Backslash,
            43 => Key::Comma,
            44 => Key::Slash,
            45 => Key::N,
            46 => Key::M,
            47 => Key::Period,
            48 => Key::Tab,
            49 => Key::Space,
            50 => Key::Backquote,
            51 => Key::Backspace,
            53 => Key::Escape,
            54 => Key::MetaRight,
            55 => Key::MetaLeft,
            56 => Key::ShiftLeft,
            57 => Key::CapsLock,
            58 => Key::AltLeft,
            59 => Key::ControlLeft,
            60 => Key::ShiftRight,
            61 => Key::AltRight,
            62 => Key::ControlRight,
            63 => Key::Fn,
            64 => Key::F17,
            65 => Key::NumpadDecimal,
            67 => Key::NumpadMultiply,
            69 => Key::NumpadAdd,
            71 => Key::NumLock,
            72 => Key::AudioVolumeUp,
            73 => Key::AudioVolumeDown,
            74 => Key::AudioVolumeMute,
            75 => Key::NumpadDivide,
            76 => Key::NumpadEnter,
            78 => Key::NumpadSubtract,
            79 => Key::F18,
            80 => Key::F19,
            81 => Key::NumpadEqual,
            82 => Key::Numpad0,
            83 => Key::Numpad1,
            84 => Key::Numpad2,
            85 => Key::Numpad3,
            86 => Key::Numpad4,
            87 => Key::Numpad5,
            88 => Key::Numpad6,
            89 => Key::Numpad7,
            90 => Key::F20,
            91 => Key::Numpad8,
            92 => Key::Numpad9,
            93 => Key::IntlYen,
            94 => Key::IntlRo,
            95 => Key::NumpadComma,
            96 => Key::F5,
            97 => Key::F6,
            98 => Key::F7,
            99 => Key::F3,
            100 => Key::F8,
            101 => Key::F9,
            103 => Key::F11,
            105 => Key::F13,
            106 => Key::F16,
            107 => Key::F14,
            109 => Key::F10,
            110 => Key::ContextMenu,
            111 => Key::F12,
            113 => Key::F15,
            114 => Key::Insert,
            115 => Key::Home,
            116 => Key::PageUp,
            117 => Key::Delete,
            118 => Key::F4,
            119 => Key::End,
            120 => Key::F2,
            121 => Key::PageDown,
            122 => Key::F1,
            123 => Key::ArrowLeft,
            124 => Key::ArrowRight,
            125 => Key::ArrowDown,
            126 => Key::ArrowUp,
            _ => Key::Unidentified,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ghostty_vt::{OptionAsAlt, Options, Terminal};

    fn stroke(source: &'static str, key_char: Option<&str>) -> Stroke {
        let mut stroke = Keystroke::parse(source).unwrap();
        stroke.key_char = key_char.map(str::to_owned);
        Stroke::from_gpui(&stroke, false)
    }

    fn bytes(terminal: &mut Terminal, stroke: &Stroke, action: KeyAction) -> String {
        let alt = !cfg!(target_os = "macos") || terminal.option_is_alt(stroke.modifiers);
        String::from_utf8(terminal.encode_key(&stroke.press(action, alt))).unwrap()
    }

    fn typed(source: &'static str, key_char: Option<&str>) -> String {
        let mut terminal = Terminal::new(&Options::default()).unwrap();
        bytes(&mut terminal, &stroke(source, key_char), KeyAction::Press)
    }

    #[test]
    fn text_is_itself_whatever_the_layout() {
        assert_eq!(typed("a", Some("a")), "a");
        assert_eq!(typed("shift-a", Some("A")), "A");
        assert_eq!(typed("ş", Some("ş")), "ş");
        assert_eq!(typed("shift-ğ", Some("Ğ")), "Ğ");
        // The Turkish dotted and dotless ones.
        assert_eq!(typed("ı", Some("ı")), "ı");
        assert_eq!(typed("shift-i", Some("İ")), "İ");
        assert_eq!(typed("ф", Some("ф")), "ф");
        assert_eq!(typed("space", Some(" ")), " ");
    }

    #[test]
    fn keys_that_type_nothing_send_what_they_always_did() {
        assert_eq!(typed("enter", Some("\n")), "\r");
        assert_eq!(typed("tab", Some("\t")), "\t");
        assert_eq!(typed("shift-tab", None), "\x1b[Z");
        assert_eq!(typed("backspace", None), "\x7f");
        assert_eq!(typed("escape", None), "\x1b");
        assert_eq!(typed("up", None), "\x1b[A");
        assert_eq!(typed("ctrl-right", None), "\x1b[1;5C");
        assert_eq!(typed("f5", None), "\x1b[15~");
        assert_eq!(typed("delete", None), "\x1b[3~");
    }

    #[test]
    fn control_makes_control_characters() {
        assert_eq!(typed("ctrl-c", None), "\x03");
        assert_eq!(typed("ctrl-d", None), "\x04");
        // Ghostty tells it from Escape on purpose, in fixterms' way.
        assert_eq!(typed("ctrl-[", Some("[")), "\x1b[91;5u");
        assert_eq!(typed("ctrl-space", Some(" ")), "\0");
        assert_eq!(typed("ctrl-_", None), "\x1f");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn option_types_or_is_alt_as_it_is_set() {
        let mut terminal = Terminal::new(&Options::default()).unwrap();
        let at = Stroke {
            key: Key::Q,
            modifiers: Modifiers::ALT | Modifiers::RIGHT_ALT,
            text: "@".into(),
            plain: "q".into(),
            unshifted: Some('q'),
            dead: false,
        };
        assert_eq!(bytes(&mut terminal, &at, KeyAction::Press), "@");
        terminal.set_option_as_alt(OptionAsAlt::Left);
        assert_eq!(bytes(&mut terminal, &at, KeyAction::Press), "@");
        terminal.set_option_as_alt(OptionAsAlt::Right);
        assert_eq!(bytes(&mut terminal, &at, KeyAction::Press), "\x1bq");
        let left = Stroke { modifiers: Modifiers::ALT, ..at };
        assert_eq!(bytes(&mut terminal, &left, KeyAction::Press), "@");
        let _ = OptionAsAlt::Both;
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn alt_is_an_escape_before_the_key_and_altgr_is_not() {
        let _ = OptionAsAlt::Both;
        assert_eq!(typed("alt-q", Some("q")), "\x1bq");
        assert_eq!(typed("ctrl-alt-q", Some("@")), "@");
        assert_eq!(typed("ctrl-alt-q", Some("q")), "\x1b\x11");
    }

    #[test]
    fn the_kitty_protocol_hears_repeats_and_releases() {
        let mut terminal = Terminal::new(&Options::default()).unwrap();
        let a = stroke("a", Some("a"));
        assert_eq!(bytes(&mut terminal, &a, KeyAction::Repeat), "a");
        assert_eq!(bytes(&mut terminal, &a, KeyAction::Release), "");
        // Everything as escapes, with what happened to the key.
        terminal.feed(b"\x1b[>11u");
        assert_eq!(bytes(&mut terminal, &a, KeyAction::Press), "\x1b[97u");
        assert_eq!(bytes(&mut terminal, &a, KeyAction::Repeat), "\x1b[97;1:2u");
        assert_eq!(bytes(&mut terminal, &a, KeyAction::Release), "\x1b[97;1:3u");
        let shifted = stroke("shift-a", Some("A"));
        assert_eq!(bytes(&mut terminal, &shifted, KeyAction::Press), "\x1b[97;2u");
        // Where the key is on an American keyboard, for shortcuts that are
        // places: Turkish ş is on the semicolon's.
        terminal.feed(b"\x1b[=15u");
        let turkish = Stroke { key: Key::Semicolon, ..stroke("shift-ş", Some("Ş")) };
        assert_eq!(bytes(&mut terminal, &turkish, KeyAction::Press), "\x1b[351:350:59;2u");
        assert_eq!(bytes(&mut terminal, &turkish, KeyAction::Release), "\x1b[351:350:59;2:3u");
    }

    #[test]
    fn a_shifted_name_is_the_key_below_it() {
        let bang = stroke("!", Some("!"));
        assert_eq!((bang.key, bang.unshifted), (Key::Digit1, Some('1')));
        assert_eq!(bang.modifiers, Modifiers::SHIFT);
        assert_eq!(named("f25").0, Key::F25);
        assert_eq!(named("f26").0, Key::Unidentified);
        assert_eq!(named("fn").0, Key::Unidentified);
    }

    #[test]
    fn a_modifier_alone_is_the_one_that_changed() {
        let none = gpui::Modifiers::default();
        let shift = gpui::Modifiers { shift: true, ..none };
        let both = gpui::Modifiers { alt: true, ..shift };
        assert_eq!(changed((none, false), (shift, false)), [(Key::ShiftLeft, true)]);
        assert_eq!(changed((both, true), (shift, true)), [(Key::AltLeft, false)]);
        assert_eq!(changed((both, true), (both, false)), [(Key::CapsLock, false)]);
        assert!(changed((both, true), (both, true)).is_empty());
    }
}
