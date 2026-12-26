//! One key, as the pane got it.

use std::fmt;

use overterm_text::{Rope, position};

/// A key the engine may take. What has ⌘ (or Super, or Alt with a key that
/// types nothing) is never one: it is the app's.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Key {
    /// What a person sees as one letter, as the layout, Option or an input
    /// method gave it: a Turkish layout types `{` with Option, and that is
    /// `{`. [`Key::typed`] cuts a longer text.
    Letter(String),
    /// Control with a key, said as the key types without it, in lower case.
    Control(char),
    Escape,
    Enter,
    Tab,
    Backspace,
    Delete,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
}

impl Key {
    /// A text typed at once (an input method's, a dead key's) as the keys it
    /// is. Each is given to the engine after what the one before asked for is
    /// done.
    pub fn typed(text: &str) -> Vec<Self> {
        let text = Rope::from_str(text);
        let mut keys = Vec::new();
        let mut at = 0;
        while at < text.len() {
            let end = position::letter_after(&text, at);
            let letter = text.slice(at..end).to_string();
            keys.push(match letter.as_str() {
                "\n" | "\r" | "\r\n" => Self::Enter,
                "\t" => Self::Tab,
                "\u{1b}" => Self::Escape,
                "\u{7f}" => Self::Backspace,
                _ => Self::Letter(letter),
            });
            at = end;
        }
        keys
    }

    /// Esc, by any of its names.
    pub(crate) fn is_escape(&self) -> bool {
        matches!(self, Self::Escape | Self::Control('[' | 'c'))
    }

    /// What `f` looks for and `r` puts in.
    pub(crate) fn as_text(&self) -> Option<&str> {
        match self {
            Self::Letter(letter) => Some(letter),
            Self::Tab => Some("\t"),
            Self::Enter => Some("\n"),
            _ => None,
        }
    }
}

/// As Vim writes one: `d`, `<c-r>`, `<esc>`.
impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Letter(letter) => letter,
            Self::Control(char) => return write!(f, "<c-{char}>"),
            Self::Escape => "<esc>",
            Self::Enter => "<cr>",
            Self::Tab => "<tab>",
            Self::Backspace => "<bs>",
            Self::Delete => "<del>",
            Self::Left => "<left>",
            Self::Right => "<right>",
            Self::Up => "<up>",
            Self::Down => "<down>",
            Self::Home => "<home>",
            Self::End => "<end>",
            Self::PageUp => "<pageup>",
            Self::PageDown => "<pagedown>",
        })
    }
}
