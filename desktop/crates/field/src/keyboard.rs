//! Which signs are on one key of the keyboard in use. On a Mac and on Windows GPUI finds
//! the place of an American sign itself; on Linux it only says which sign was pressed. So
//! there the keyboard's own table is read, from the files that the system has it from.

use std::collections::HashMap;

use gpui::{App, Global};

/// A key by the system's number, without Shift and with it, as GPUI names both.
type Key = (u32, String, String);

/// What a key gives, by the names of the system's table: the sign, where it is one, and
/// what the table calls it.
#[cfg(any(test, target_os = "linux"))]
struct Gives {
    sign: Option<char>,
    called: String,
}

#[derive(Default)]
struct Keyboard {
    /// What the system calls it: `Turkish (F)`.
    name: String,
    /// By the sign that is there without Shift.
    with_shift: HashMap<char, String>,
}

impl Global for Keyboard {}

impl Keyboard {
    fn new(name: &str, keys: impl IntoIterator<Item = Key>) -> Self {
        let mut with_shift = HashMap::new();
        let mut digits = Vec::new();
        let mut others = Vec::new();
        for (code, plain, shifted) in keys {
            if let Some(digit) = only(&shifted).filter(char::is_ascii_digit) {
                digits.push(digit);
            }
            if let Some(sign) = only(&plain) {
                // What Americans have there, where the sign itself is no name of ours.
                if sign.is_ascii_punctuation() && !AMERICAN.contains(sign) {
                    others.extend(american(code).map(|it| (it, shifted.clone())));
                }
                // The key beside the left Shift comes last: some have one of the others there.
                with_shift.entry(sign).or_insert(shifted);
            }
        }
        // On a French keyboard a digit is there only with Shift: with Shift is what it is.
        for digit in digits {
            with_shift.entry(digit).or_insert_with(|| digit.to_string());
        }
        // A German `]` is beside the 0, with AltGr. Its place has `+`, so it is that key.
        for (sign, shifted) in others {
            with_shift.entry(sign).or_insert(shifted);
        }
        Self { name: name.to_owned(), with_shift }
    }
}

/// The signs that Americans have without Shift.
const AMERICAN: &str = "`-=[]\\;',./";

/// The one that they have without Shift on the key with this number.
fn american(code: u32) -> Option<char> {
    in_row(code, 10, "1234567890-=").or_else(|| there(code, false))
}

fn in_row(code: u32, first: u32, signs: &str) -> Option<char> {
    signs.chars().nth(usize::try_from(code.checked_sub(first)?).ok()?)
}

/// What GPUI takes the place of a key for: the rows of letters, and not that of the digits.
fn there(code: u32, shift: bool) -> Option<char> {
    // `,` and `.` have each other's sign with Shift.
    let rows = if shift {
        [(24, "qwertyuiop{}"), (38, "asdfghjkl:\"~"), (51, "|zxcvbnm><?")]
    } else {
        [(24, "qwertyuiop[]"), (38, "asdfghjkl;'`"), (51, "\\zxcvbnm,./")]
    };
    rows.into_iter().find_map(|(first, signs)| in_row(code, first, signs))
}

fn only(name: &str) -> Option<char> {
    let mut letters = name.chars();
    letters.next().filter(|_| letters.next().is_none())
}

/// What GPUI calls the key that has `sign` when it is pressed with Shift, and whether it
/// says Shift as well. None where that isn't known, or the sign isn't on a key of its own:
/// GPUI takes one that isn't ASCII, as Turkish has where Americans have `[`, by its place.
pub(crate) fn with_shift(sign: char, cx: &App) -> Option<(&str, bool)> {
    let name = cx.try_global::<Keyboard>()?.with_shift.get(&sign)?;
    // As GPUI has it: a letter and a named key say it, a sign doesn't.
    Some((name, only(name).is_none_or(|it| it.is_alphabetic())))
}

/// Reads the keyboard in use, where that is another one. The keys have to be bound again.
pub fn learn(cx: &mut App) {
    if cfg!(target_os = "linux") {
        let name = cx.keyboard_layout().name().to_owned();
        learn_named(&name, cx);
    }
}

/// The same of the one that the system calls so. One that it doesn't know is American.
pub fn learn_named(name: &str, cx: &mut App) {
    if cx.try_global::<Keyboard>().is_none_or(|it| it.name != name) {
        cx.set_global(Keyboard::new(name, keys(name)));
    }
}

#[cfg(not(target_os = "linux"))]
fn keys(_: &str) -> Vec<Key> {
    Vec::new()
}

/// Its keys. None where the system has no such keyboard.
#[cfg(target_os = "linux")]
fn keys(name: &str) -> Vec<Key> {
    use xkbcommon::xkb;

    let mut context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
    context.set_log_level(xkb::LogLevel::Critical);
    let lists = context.include_paths().map(|it| it.join("rules/evdev.lst"));
    let mut lists = lists.filter_map(|it| std::fs::read(it).ok());
    let found = lists.find_map(|it| found(&String::from_utf8_lossy(&it), name));
    let Some((layout, variant)) = found else { return Vec::new() };
    let flags = xkb::KEYMAP_COMPILE_NO_FLAGS;
    let (rules, model) = ("evdev", "pc105");
    let made = xkb::Keymap::new_from_names(&context, rules, model, &layout, &variant, None, flags);
    let Some(keymap) = made else { return Vec::new() };
    let gives = |code, level| {
        let [sym] = keymap.key_get_syms_by_level(xkb::Keycode::new(code), 0, level) else {
            return None;
        };
        let sign = char::from_u32(xkb::keysym_to_utf32(*sym)).filter(|it| !it.is_control());
        Some(gpui_name(code, level == 1, &Gives { sign, called: xkb::keysym_get_name(*sym) }))
    };
    // From the one under Escape to the last before the right Shift, and the one beside the
    // left Shift. A German one has nothing on some.
    let codes = [49].into_iter().chain(10..=61).chain([94]);
    codes.filter_map(|code| Some((code, gives(code, 0)?, gives(code, 1)?))).collect()
}

/// Which keyboard and which kind of it the system's list calls so.
#[cfg(any(test, target_os = "linux"))]
fn found(list: &str, name: &str) -> Option<(String, String)> {
    let mut part = "";
    list.lines().find_map(|line| {
        if let Some(begins) = line.strip_prefix('!') {
            part = begins.trim();
            return None;
        }
        let (id, called) = line.trim().split_once(char::is_whitespace)?;
        let called = called.trim_start();
        match part {
            "layout" if called == name => Some((id.to_owned(), String::new())),
            // `f    tr: Turkish (F)`
            "variant" => {
                let (layout, called) = called.split_once(": ")?;
                (called == name).then(|| (layout.to_owned(), id.to_owned()))
            }
            _ => None,
        }
    })
}

/// As GPUI names what a key gives: an ASCII sign by itself, another by what Americans have
/// at that place, and one of the row of digits, for which it has no such place, as the
/// system does.
#[cfg(any(test, target_os = "linux"))]
fn gpui_name(code: u32, shift: bool, gives: &Gives) -> String {
    if let Some(sign) = gives.sign.filter(char::is_ascii_graphic) {
        return sign.to_ascii_lowercase().to_string();
    }
    there(code, shift).map_or_else(|| gives.called.to_lowercase(), String::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chosen::heard;

    #[test]
    fn a_keyboard_is_found_by_its_name() {
        let list = "! model\n  pc105  Turkish\n\n! layout\n  us              English (US)\n  \
            tr              Turkish\n\n! variant\n  f               tr: Turkish (F)\n  \
            nodeadkeys      de: German (no dead keys)\n! option\n  grp  Turkish (Q)\n";
        let found = |name| found(list, name).map(|(one, kind)| format!("{one}/{kind}"));
        assert_eq!(found("Turkish").as_deref(), Some("tr/"));
        assert_eq!(found("Turkish (F)").as_deref(), Some("tr/f"));
        assert_eq!(found("German (no dead keys)").as_deref(), Some("de/nodeadkeys"));
        assert_eq!(found("Turkish (Q)"), None);
        assert_eq!(found("unknown"), None);
    }

    #[test]
    fn a_key_is_called_as_gpui_calls_it() {
        let name = |code, shift, sign: Option<char>, called: &str| {
            gpui_name(code, shift, &Gives { sign, called: called.to_owned() })
        };
        assert_eq!(name(11, true, Some('\''), "apostrophe"), "'");
        // Turkish ğ, and French é, which is on the row of digits.
        assert_eq!(name(34, true, Some('Ğ'), "Gbreve"), "{");
        assert_eq!(name(11, false, Some('é'), "eacute"), "eacute");
        assert_eq!(name(12, true, Some('§'), "section"), "section");
        assert_eq!(name(48, true, None, "dead_circumflex"), "\"");
        assert_eq!(name(59, true, Some('·'), "periodcentered"), ">");
        assert_eq!(name(61, true, Some('Ç'), "Ccedilla"), "?");
        assert_eq!(name(24, true, Some('Q'), "Q"), "q");
    }

    #[gpui::test]
    fn shift_is_the_other_sign_of_the_same_key(cx: &mut gpui::TestAppContext) {
        let key = |code, plain: &str, shifted: &str| (code, plain.to_owned(), shifted.to_owned());
        cx.update(|cx| {
            assert_eq!(heard("ctrl-shift-2", cx), "ctrl-@");
            let german = [
                key(11, "2", "\""),
                key(12, "3", "section"),
                key(35, "+", "*"),
                key(61, "-", "_"),
                key(94, "2", "x"),
            ];
            cx.set_global(Keyboard::new("German", german));
            assert_eq!(heard("ctrl-shift-2", cx), "ctrl-\"");
            assert_eq!(heard("ctrl-shift-3", cx), "ctrl-shift-section");
            assert_eq!(heard("ctrl-k ctrl-shift--", cx), "ctrl-k ctrl-_");
            assert_eq!(heard("ctrl-2", cx), "ctrl-2");
            assert_eq!(heard("ctrl-shift-[", cx), "ctrl-{");
            assert_eq!(heard("ctrl-shift-]", cx), "ctrl-*");
            // Not the key of `-`, which is there: that one has its own.
            assert_eq!(heard("ctrl-shift-/", cx), "ctrl-?");
            let french = [key(11, "eacute", "2"), key(60, ":", "/")];
            cx.set_global(Keyboard::new("French", french));
            assert_eq!(heard("ctrl-shift-2", cx), "ctrl-2");
            // With Shift only, so there is no other sign of it.
            assert_eq!(heard("ctrl-shift-/", cx), "ctrl-?");
        });
    }

    /// From the system's own table, as `xkeyboard-config` has it.
    #[cfg(target_os = "linux")]
    #[gpui::test]
    fn the_keyboards_of_the_system_are_read(cx: &mut gpui::TestAppContext) {
        for (name, two, three, minus) in [
            ("English (US)", "ctrl-@", "ctrl-#", "ctrl-_"),
            ("Turkish", "ctrl-'", "ctrl-^", "ctrl-_"),
            ("Turkish (F)", "ctrl-\"", "ctrl-^", "ctrl-_"),
            ("German", "ctrl-\"", "ctrl-shift-section", "ctrl-_"),
            ("French", "ctrl-2", "ctrl-3", "ctrl-6"),
            ("a keyboard that nobody has", "ctrl-@", "ctrl-#", "ctrl-_"),
        ] {
            cx.update(|cx| {
                learn_named(name, cx);
                assert_eq!(heard("ctrl-shift-2", cx), two, "{name}");
                assert_eq!(heard("ctrl-shift-3", cx), three, "{name}");
                assert_eq!(heard("ctrl-shift--", cx), minus, "{name}");
                assert_eq!(heard("ctrl-shift-[", cx), "ctrl-{", "{name}");
                assert_eq!(heard("ctrl-shift-d", cx), "ctrl-shift-d", "{name}");
            });
        }
    }
}
