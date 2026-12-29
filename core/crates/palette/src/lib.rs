//! ⌘K without a window, as the Swift app has it: rows ranked for what is
//! typed ([`rank`]), what a row says ([`words`]), every command with the key
//! bound to it now and every setting a row ([`rows`]), and what this machine
//! has run, kept, ranked and browsed ([`history`]). `Tests/Answers/palette`
//! holds both apps to the same answers.
//!
//! A core crate of its own: the window's palette (`desktop/crates/palette`)
//! draws these; the rules need no window, and are tested without one.

pub mod history;
pub mod history_file;
pub mod rank;
pub mod rows;
pub mod words;

/// Whitespace as Foundation's `.whitespaces` has it: spaces and tabs, never
/// the end of a line.
fn is_space(c: char) -> bool {
    c == '\t'
        || (c.is_whitespace()
            && !matches!(c, '\n' | '\r' | '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{2028}' | '\u{2029}'))
}

/// `text` without [`is_space`] at either end.
fn trim_spaces(text: &str) -> &str {
    text.trim_matches(is_space)
}
