//! settings.json and keybindings.json as VS Code has them, and as the Swift
//! app reads and writes them (`SettingsJSON`): JSON that may hold comments
//! and trailing commas, read as JSON5 ([`read`]), and edited by the app in
//! place, a value replaced on its own line ([`edit`]), so that what a person
//! wrote by hand, comments and order included, stays. The two apps live side
//! by side on the same files; `Tests/Answers/settings` holds them to the same
//! answers (docs/rust-answers.md).

pub mod draft;
pub mod edit;
pub mod follow;
pub mod fonts;
pub mod held;
pub mod history;
pub mod keybindings;
pub mod keys;
pub mod read;
pub mod schema;
pub mod search;
pub mod section_reset;
pub mod status_dot;
pub mod store;
pub mod value;
pub mod visible;

/// Whitespace as Foundation's `.whitespaces` has it: spaces and tabs, never
/// the end of a line. A `\r` left by a CRLF file is not trimmed.
pub(crate) fn is_space(c: char) -> bool {
    c == '\t'
        || (c.is_whitespace()
            && !matches!(c, '\n' | '\r' | '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{2028}' | '\u{2029}'))
}

/// `text` without [`is_space`] at either end.
pub(crate) fn trim_spaces(text: &str) -> &str {
    text.trim_matches(is_space)
}
