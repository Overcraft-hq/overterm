//! The names of keys, as Ghostty has them.

/// A key by its place on an American keyboard, whatever the layout types with
/// it. Its number is the one Ghostty's own list of keys has, `ghostty-vt`'s
/// `Key` too.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PhysicalKey(u16);

impl PhysicalKey {
    /// By Ghostty's number; none for a key it doesn't know, 0 with them.
    pub fn from_number(number: u32) -> Option<Self> {
        let number = u16::try_from(number).ok()?;
        (number > 0 && usize::from(number) < NAMES.len()).then_some(Self(number))
    }

    /// `arrow_up`, `key_a`.
    pub fn name(self) -> &'static str {
        NAMES[usize::from(self.0)]
    }

    pub(crate) fn named(name: &str) -> Option<Self> {
        let at = NAMES.iter().skip(1).position(|known| *known == name)?;
        u16::try_from(at + 1).ok().map(Self)
    }

    /// The names of the W3C's `KeyboardEvent.code`: `KeyA`, `ArrowUp`.
    pub(crate) fn of_code(code: &str) -> Option<Self> {
        if let Some(key) = Self::named(&code.to_ascii_lowercase()) {
            return Some(key);
        }
        let mut name = String::new();
        for (at, char) in code.char_indices() {
            match char {
                'a'..='z' => name.push(char),
                'A'..='Z' | '0'..='9' => {
                    if at > 0 {
                        name.push('_');
                    }
                    name.push(char.to_ascii_lowercase());
                }
                _ => return None,
            }
        }
        Self::named(&name)
    }
}

/// What a name of Ghostty 1.1's means, before it took the W3C's.
pub(crate) enum Old {
    Char(char),
    Physical(PhysicalKey),
}

pub(crate) fn old(name: &str) -> Option<Old> {
    let (name, physical) = match name.strip_prefix("physical:") {
        Some(name) => (name, true),
        None => (name, false),
    };
    const DIGITS: [&str; 10] =
        ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine"];
    if let Some(digit) = DIGITS.iter().position(|known| *known == name) {
        return if physical {
            PhysicalKey::named(&format!("digit_{digit}")).map(Old::Physical)
        } else {
            char::from_digit(digit as u32, 10).map(Old::Char)
        };
    }
    let now = match name {
        "plus" if !physical => return Some(Old::Char('+')),
        "apostrophe" if !physical => return Some(Old::Char('\'')),
        "apostrophe" => "quote",
        "grave_accent" => "backquote",
        "left_bracket" => "bracket_left",
        "right_bracket" => "bracket_right",
        "up" => "arrow_up",
        "down" => "arrow_down",
        "left" => "arrow_left",
        "right" => "arrow_right",
        "left_shift" => "shift_left",
        "right_shift" => "shift_right",
        "left_control" => "control_left",
        "right_control" => "control_right",
        "left_alt" => "alt_left",
        "right_alt" => "alt_right",
        "left_super" => "meta_left",
        "right_super" => "meta_right",
        _ => {
            let key = name.strip_prefix("kp_")?;
            return PhysicalKey::named(&format!("numpad_{key}")).map(Old::Physical);
        }
    };
    PhysicalKey::named(now).map(Old::Physical)
}

/// In the order of Ghostty 1.4.0's `input/key.zig`.
#[rustfmt::skip]
const NAMES: [&str; 176] = [
    "unidentified", "backquote", "backslash", "bracket_left", "bracket_right", "comma",
    "digit_0", "digit_1", "digit_2", "digit_3", "digit_4", "digit_5", "digit_6", "digit_7",
    "digit_8", "digit_9", "equal", "intl_backslash", "intl_ro", "intl_yen", "key_a", "key_b",
    "key_c", "key_d", "key_e", "key_f", "key_g", "key_h", "key_i", "key_j", "key_k", "key_l",
    "key_m", "key_n", "key_o", "key_p", "key_q", "key_r", "key_s", "key_t", "key_u", "key_v",
    "key_w", "key_x", "key_y", "key_z", "minus", "period", "quote", "semicolon", "slash",
    "alt_left", "alt_right", "backspace", "caps_lock", "context_menu", "control_left",
    "control_right", "enter", "meta_left", "meta_right", "shift_left", "shift_right", "space",
    "tab", "convert", "kana_mode", "non_convert", "delete", "end", "help", "home", "insert",
    "page_down", "page_up", "arrow_down", "arrow_left", "arrow_right", "arrow_up", "num_lock",
    "numpad_0", "numpad_1", "numpad_2", "numpad_3", "numpad_4", "numpad_5", "numpad_6",
    "numpad_7", "numpad_8", "numpad_9", "numpad_add", "numpad_backspace", "numpad_clear",
    "numpad_clear_entry", "numpad_comma", "numpad_decimal", "numpad_divide", "numpad_enter",
    "numpad_equal", "numpad_memory_add", "numpad_memory_clear", "numpad_memory_recall",
    "numpad_memory_store", "numpad_memory_subtract", "numpad_multiply", "numpad_paren_left",
    "numpad_paren_right", "numpad_subtract", "numpad_separator", "numpad_up", "numpad_down",
    "numpad_right", "numpad_left", "numpad_begin", "numpad_home", "numpad_end", "numpad_insert",
    "numpad_delete", "numpad_page_up", "numpad_page_down", "escape", "f1", "f2", "f3", "f4",
    "f5", "f6", "f7", "f8", "f9", "f10", "f11", "f12", "f13", "f14", "f15", "f16", "f17", "f18",
    "f19", "f20", "f21", "f22", "f23", "f24", "f25", "fn", "fn_lock", "print_screen",
    "scroll_lock", "pause", "browser_back", "browser_favorites", "browser_forward",
    "browser_home", "browser_refresh", "browser_search", "browser_stop", "eject",
    "launch_app_1", "launch_app_2", "launch_mail", "media_play_pause", "media_select",
    "media_stop", "media_track_next", "media_track_previous", "power", "sleep",
    "audio_volume_down", "audio_volume_mute", "audio_volume_up", "wake_up", "copy", "cut",
    "paste",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_has_ghosttys_names_and_the_w3cs() {
        let names = |name| PhysicalKey::of_code(name).map(PhysicalKey::name);
        assert_eq!(names("KeyA"), Some("key_a"));
        assert_eq!(names("Digit1"), Some("digit_1"));
        assert_eq!(names("ArrowUp"), Some("arrow_up"));
        assert_eq!(names("F12"), Some("f12"));
        assert_eq!(names("Unidentified"), None);
        assert_eq!(names("Key-A"), None);
        assert_eq!(PhysicalKey::from_number(0), None);
        assert_eq!(PhysicalKey::from_number(175).map(PhysicalKey::name), Some("paste"));
        assert_eq!(PhysicalKey::from_number(176), None);
    }
}
