//! What an agent hands the simulator's tools, checked before anything
//! reaches `simctl` or the device (Swift's `SimulatorAgentInput`); and the
//! keys that type a text on the device's hardware keyboard.

use serde_json::Value;
use unicode_segmentation::UnicodeSegmentation;

use crate::text;
use crate::verbs;

/// A device's UDID as `simctl list` gives it: a UUID, nothing else — never
/// an option, never `booted`.
pub fn is_udid(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() == 36
        && bytes.iter().enumerate().all(|(at, byte)| match at {
            8 | 13 | 18 | 23 => *byte == b'-',
            _ => byte.is_ascii_hexdigit(),
        })
}

/// A bundle identifier `simctl launch` and `terminate` may be handed:
/// reverse-DNS, two parts at least, letters, digits, `-` and `_` — never one
/// that reads as an option.
pub fn bundle_id(text: &str) -> Option<String> {
    let id = text::trimmed(text);
    if !(3..=255).contains(&text::count(id))
        || id.starts_with('-')
        || id.starts_with('.')
        || id.ends_with('.')
    {
        return None;
    }
    let parts: Vec<&str> = id.split('.').collect();
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_');
    (parts.len() >= 2 && parts.iter().all(|part| !part.is_empty() && part.chars().all(plain)))
        .then(|| id.to_owned())
}

/// Schemes an agent may not open on the device: the Mac's files, and script
/// or data dressed as an address. Sorted.
pub const REFUSED_SCHEMES: [&str; 6] = ["about", "blob", "data", "file", "javascript", "vbscript"];

/// The longest address `sim_open_url` takes.
pub const URL_LIMIT: usize = 4096;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UrlCheck {
    Open(String),
    Refused(String),
}

/// An address for `simctl openurl`: http(s), or an app's own scheme (a deep
/// link, `myapp://orders/1`); a bare `localhost:3000` as http. Never a file,
/// a script or data.
pub fn url(text: &str) -> UrlCheck {
    let typed = text::trimmed(text);
    if typed.is_empty() {
        return UrlCheck::Refused("sim_open_url needs “url”.".to_owned());
    }
    if text::count(typed) > URL_LIMIT {
        return UrlCheck::Refused(format!("The address is longer than {URL_LIMIT} characters."));
    }
    if typed.starts_with('-') {
        return UrlCheck::Refused(format!("“{typed}” isn't an address."));
    }
    let scheme = verbs::openable_url(typed).and_then(|openable| {
        let scheme = overterm_browser::url::Url::parse(&openable)?.scheme_lowercased()?;
        Some((openable, scheme))
    });
    let Some((openable, scheme)) = scheme else {
        return UrlCheck::Refused(format!(
            "“{typed}” isn't an address: give a URL with its scheme (https://…, myapp://…)."
        ));
    };
    let first = scheme.chars().next().is_some_and(char::is_alphabetic);
    let rest =
        |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '+' | '-' | '.');
    if !first || !scheme.chars().all(rest) {
        return UrlCheck::Refused(format!("“{scheme}” isn't a URL scheme."));
    }
    if REFUSED_SCHEMES.contains(&scheme.as_str()) {
        return UrlCheck::Refused(format!(
            "{scheme}: addresses aren't opened on the simulator for agents — http(s) or an app's own scheme only."
        ));
    }
    UrlCheck::Open(openable)
}

/// A tap's place: a fraction of the screen's width and height, from its top
/// left. None outside 0…1 or not a number.
pub fn ratio(value: &Value) -> Option<f64> {
    let number = match value {
        Value::Number(number) => number.as_f64(),
        // Foundation reads a JSON boolean as a number, and Swift takes it.
        Value::Bool(it) => Some(if *it { 1.0 } else { 0.0 }),
        _ => None,
    }?;
    // `-0` is Foundation's integer 0: no sign.
    (number.is_finite() && (0.0..=1.0).contains(&number)).then_some(number + 0.0)
}

/// The longest text one `sim_type` types.
pub const TYPE_LIMIT: usize = 500;

/// One key of a US keyboard, by AppKit's virtual key code (what
/// SimulatorKit's keyboard builder takes), shifted or not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stroke {
    pub code: u16,
    pub shift: bool,
}

/// Shift's own key code.
pub const SHIFT_CODE: u16 = 56;

/// `<HIToolbox/Events.h>`'s ANSI codes.
const PLAIN: [(char, u16); 50] = [
    ('a', 0),
    ('s', 1),
    ('d', 2),
    ('f', 3),
    ('h', 4),
    ('g', 5),
    ('z', 6),
    ('x', 7),
    ('c', 8),
    ('v', 9),
    ('b', 11),
    ('q', 12),
    ('w', 13),
    ('e', 14),
    ('r', 15),
    ('y', 16),
    ('t', 17),
    ('1', 18),
    ('2', 19),
    ('3', 20),
    ('4', 21),
    ('6', 22),
    ('5', 23),
    ('=', 24),
    ('9', 25),
    ('7', 26),
    ('-', 27),
    ('8', 28),
    ('0', 29),
    (']', 30),
    ('o', 31),
    ('u', 32),
    ('[', 33),
    ('i', 34),
    ('p', 35),
    ('\n', 36),
    ('l', 37),
    ('j', 38),
    ('\'', 39),
    ('k', 40),
    (';', 41),
    ('\\', 42),
    (',', 43),
    ('/', 44),
    ('n', 45),
    ('m', 46),
    ('.', 47),
    ('\t', 48),
    (' ', 49),
    ('`', 50),
];

/// What Shift makes of a key.
const SHIFTED: [(char, char); 21] = [
    ('!', '1'),
    ('@', '2'),
    ('#', '3'),
    ('$', '4'),
    ('%', '5'),
    ('^', '6'),
    ('&', '7'),
    ('*', '8'),
    ('(', '9'),
    (')', '0'),
    ('_', '-'),
    ('+', '='),
    ('{', '['),
    ('}', ']'),
    ('|', '\\'),
    (':', ';'),
    ('"', '\''),
    ('<', ','),
    ('>', '.'),
    ('?', '/'),
    ('~', '`'),
];

/// The key that types `character`, if one does.
pub fn stroke(character: &str) -> Option<Stroke> {
    if character == "\r\n" {
        return Some(Stroke { code: 36, shift: false });
    }
    let mut chars = character.chars();
    let (Some(c), None) = (chars.next(), chars.next()) else { return None };
    let plain = |c: char| PLAIN.iter().find(|it| it.0 == c).map(|it| it.1);
    if let Some(code) = plain(c) {
        return Some(Stroke { code, shift: false });
    }
    if let Some((_, base)) = SHIFTED.iter().find(|it| it.0 == c) {
        return plain(*base).map(|code| Stroke { code, shift: true });
    }
    if c.is_ascii_uppercase() {
        return plain(c.to_ascii_lowercase()).map(|code| Stroke { code, shift: true });
    }
    None
}

/// The keys that type `text` on a US layout — what the device's own keyboard
/// reads, the hardware keyboard's. A refusal names the first character none
/// types (an emoji, an accent).
pub fn strokes(text: &str) -> Result<Vec<Stroke>, String> {
    if text.is_empty() {
        return Err("sim_type needs “text”.".to_owned());
    }
    if text::count(text) > TYPE_LIMIT {
        return Err(format!("sim_type types at most {TYPE_LIMIT} characters at a time."));
    }
    text.graphemes(true)
        .map(|character| {
            stroke(character).ok_or_else(|| {
                format!(
                    "“{character}” has no key on the simulator's US keyboard: only ASCII letters, digits, punctuation, spaces, tabs and newlines are typed."
                )
            })
        })
        .collect()
}
