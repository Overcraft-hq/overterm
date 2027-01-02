//! Settings ▸ Themes without a window, as the Swift app has it: a Ghostty
//! theme file read for drawing it ([`theme`], [`color`]), every theme there is
//! to show ([`catalog`]: Ghostty's own, from `ghostty-config`'s table, and the
//! person's folder), a theme edited in place ([`file`]), an iTerm2 or VS Code theme
//! imported ([`import`]), and the gallery's grid, words and Back
//! ([`gallery`]). `Tests/Answers/themes` holds both apps to the same answers.
//!
//! Its own crate, not `ghostty-config`: that one reads a configuration by
//! Ghostty's rules, for the terminal; this is the settings page's, which
//! draws, filters and writes theme files.

pub mod catalog;
pub mod color;
pub mod file;
pub mod gallery;
pub mod import;
pub mod theme;
pub mod yours;

pub use catalog::{Entry, POPULAR, Showing, Source};
pub use color::ThemeColor;
pub use theme::TerminalTheme;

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
