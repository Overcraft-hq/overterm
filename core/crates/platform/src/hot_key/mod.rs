//! A key taken from every app while Overterm runs: the clipboard history's.
//!
//! - **macOS**: Carbon's `RegisterEventHotKey`, exclusive — a key another app
//!   holds is refused, never shared silently. No Accessibility is needed.
//! - **Windows**: `RegisterHotKey`, on a thread of its own that waits for it.
//! - **Linux** has no one way for X11 and Wayland: refused, said.
//!
//! An isolated run gets none ([`Platform::hot_keys`](crate::Platform::hot_keys)):
//! no key of the person's is ever taken by a test. Registered and given back on
//! the interface's thread, as Carbon wants; each call is short.

#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

use std::fmt;
use std::sync::Arc;

/// One key and the modifiers held with it, as keybindings.json names them: a
/// character of a US keyboard (`a`, `5`, `[`) or a named key (`space`, `f5`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HotKey {
    pub key: String,
    /// ⌘ on the Mac, the Windows key on Windows.
    pub command: bool,
    pub option: bool,
    pub control: bool,
    pub shift: bool,
}

/// Why a key wasn't taken.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Another app holds it: the system's status.
    Taken(i32),
    /// No key code names it.
    Unusable,
    /// This system has no way to take one.
    NotHere,
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refused::Taken(status) => write!(f, "another app holds it ({status})"),
            Refused::Unusable => f.write_str("no key on the keyboard is called that"),
            Refused::NotHere => f.write_str("this system has no way to take a key from every app"),
        }
    }
}

/// What a press does: called on the interface's thread on the Mac, on the
/// key's own elsewhere.
pub type Pressed = Arc<dyn Fn() + Send + Sync>;

/// A key taken, given back when this goes.
pub struct Registration {
    #[cfg(target_os = "macos")]
    _inner: macos::Taken,
    #[cfg(windows)]
    _inner: windows::Taken,
}

/// Who takes keys from every app.
#[derive(Clone, Debug, Default)]
pub struct HotKeys {
    _private: (),
}

impl HotKeys {
    pub(crate) fn system() -> HotKeys {
        HotKeys { _private: () }
    }

    /// `key` taken until the registration goes; `pressed` at each press.
    pub fn register(&self, key: &HotKey, pressed: Pressed) -> Result<Registration, Refused> {
        #[cfg(target_os = "macos")]
        return macos::register(key, pressed).map(|it| Registration { _inner: it });
        #[cfg(windows)]
        return windows::register(key, pressed).map(|it| Registration { _inner: it });
        #[cfg(not(any(target_os = "macos", windows)))]
        {
            let _ = (key, pressed);
            Err(Refused::NotHere)
        }
    }
}

/// The Mac's virtual key code of a key (`kVK_*`), a US keyboard's.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn mac_key_code(key: &str) -> Option<u32> {
    let code = match key {
        "a" => 0,
        "s" => 1,
        "d" => 2,
        "f" => 3,
        "h" => 4,
        "g" => 5,
        "z" => 6,
        "x" => 7,
        "c" => 8,
        "v" => 9,
        "b" => 11,
        "q" => 12,
        "w" => 13,
        "e" => 14,
        "r" => 15,
        "y" => 16,
        "t" => 17,
        "1" => 18,
        "2" => 19,
        "3" => 20,
        "4" => 21,
        "6" => 22,
        "5" => 23,
        "=" => 24,
        "9" => 25,
        "7" => 26,
        "-" => 27,
        "8" => 28,
        "0" => 29,
        "]" => 30,
        "o" => 31,
        "u" => 32,
        "[" => 33,
        "i" => 34,
        "p" => 35,
        "enter" => 36,
        "l" => 37,
        "j" => 38,
        "'" => 39,
        "k" => 40,
        ";" => 41,
        "\\" => 42,
        "," => 43,
        "/" => 44,
        "n" => 45,
        "m" => 46,
        "." => 47,
        "tab" => 48,
        "space" => 49,
        "`" => 50,
        "backspace" => 51,
        "escape" => 53,
        "f5" => 96,
        "f6" => 97,
        "f7" => 98,
        "f3" => 99,
        "f8" => 100,
        "f9" => 101,
        "f11" => 103,
        "f10" => 109,
        "f12" => 111,
        "home" => 115,
        "pageup" => 116,
        "delete" => 117,
        "f4" => 118,
        "end" => 119,
        "f2" => 120,
        "pagedown" => 121,
        "f1" => 122,
        "left" => 123,
        "right" => 124,
        "down" => 125,
        "up" => 126,
        _ => return None,
    };
    Some(code)
}

/// Windows' virtual key code of a key, a US keyboard's.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn windows_key_code(key: &str) -> Option<u32> {
    let mut characters = key.chars();
    if let (Some(character), None) = (characters.next(), characters.next()) {
        return match character {
            'a'..='z' => Some(u32::from(character.to_ascii_uppercase())),
            '0'..='9' => Some(u32::from(character)),
            ';' => Some(0xBA),
            '=' => Some(0xBB),
            ',' => Some(0xBC),
            '-' => Some(0xBD),
            '.' => Some(0xBE),
            '/' => Some(0xBF),
            '`' => Some(0xC0),
            '[' => Some(0xDB),
            '\\' => Some(0xDC),
            ']' => Some(0xDD),
            '\'' => Some(0xDE),
            _ => None,
        };
    }
    let code = match key {
        "backspace" => 0x08,
        "tab" => 0x09,
        "enter" => 0x0D,
        "escape" => 0x1B,
        "space" => 0x20,
        "pageup" => 0x21,
        "pagedown" => 0x22,
        "end" => 0x23,
        "home" => 0x24,
        "left" => 0x25,
        "up" => 0x26,
        "right" => 0x27,
        "down" => 0x28,
        "delete" => 0x2E,
        _ => {
            let number: u32 = key.strip_prefix('f')?.parse().ok()?;
            return (1..=12).contains(&number).then(|| 0x6F + number);
        }
    };
    Some(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_have_their_codes() {
        assert_eq!(mac_key_code("space"), Some(49));
        assert_eq!(mac_key_code("v"), Some(9));
        assert_eq!(mac_key_code("f1"), Some(122));
        assert_eq!(mac_key_code("§"), None);
        assert_eq!(windows_key_code("space"), Some(0x20));
        assert_eq!(windows_key_code("v"), Some(0x56));
        assert_eq!(windows_key_code("7"), Some(0x37));
        assert_eq!(windows_key_code("f1"), Some(0x70));
        assert_eq!(windows_key_code("f12"), Some(0x7B));
        assert_eq!(windows_key_code("f13"), None);
        assert_eq!(windows_key_code("["), Some(0xDB));
        assert_eq!(windows_key_code("§"), None);
    }
}
