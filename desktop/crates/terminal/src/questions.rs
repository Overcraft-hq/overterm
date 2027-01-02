//! What the person is asked before text goes into a program, or out to one.

use crate::drops::acts;
use std::fmt::Write as _;

/// The first answer is the refusal, and the one Return gives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub title: &'static str,
    pub detail: String,
    pub refuse: &'static str,
    pub allow: &'static str,
}

/// How much of the text the question shows.
const SHOWN: usize = 2_000;
/// And of the pane's name, which is the program's to say.
const NAME: usize = 40;

pub fn unsafe_paste(name: &str, text: &str) -> Question {
    Question {
        title: "Paste Potentially Unsafe Text?",
        detail: format!(
            "Pasting this into “{}” could run it as commands.\n\n{}",
            short(name),
            preview(text)
        ),
        refuse: "Cancel",
        allow: "Paste",
    }
}

pub fn clipboard_read(name: &str, text: &str) -> Question {
    Question {
        title: "Allow Clipboard Access?",
        detail: format!(
            "A program in “{}” wants to read the clipboard. Allowing hands it the text below.\n\n{}",
            short(name),
            preview(text)
        ),
        refuse: "Deny",
        allow: "Allow",
    }
}

pub fn clipboard_write(name: &str, text: &str) -> Question {
    Question {
        title: "Allow Clipboard Access?",
        detail: format!(
            "A program in “{}” wants to put the text below on the clipboard, in place of what \
             is there.\n\n{}",
            short(name),
            preview(text)
        ),
        refuse: "Deny",
        allow: "Allow",
    }
}

fn short(name: &str) -> String {
    let name: String = name.chars().filter(|char| !acts(*char)).collect();
    if name.chars().count() <= NAME {
        return name;
    }
    name.chars().take(NAME - 1).chain(['…']).collect()
}

/// The text with what can't be seen in it to be seen: control characters, and
/// those that hide or turn around what stands beside them. Said to be longer
/// where it is.
fn preview(text: &str) -> String {
    let mut shown = String::new();
    for char in text.chars().take(SHOWN) {
        match char {
            '\n' | '\t' => shown.push(char),
            '\u{7f}' => shown.push('␡'),
            '\0'..='\x1f' => {
                shown.push(char::from_u32(0x2400 + u32::from(char)).unwrap_or('␀'));
            }
            _ if acts(char) => {
                let _ = write!(shown, "⟨U+{:04X}⟩", u32::from(char));
            }
            _ => shown.push(char),
        }
    }
    let more = text.chars().count().saturating_sub(SHOWN);
    if more > 0 {
        let _ = write!(shown, "\n… {more} more characters");
    }
    shown
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_would_be_pasted_is_to_be_seen() {
        let question = unsafe_paste("zsh", "ls\r\n\x1b[201~\x7f");
        assert!(question.detail.contains("“zsh”"));
        assert!(question.detail.ends_with("ls␍\n␛[201~␡"));
        assert_eq!((question.refuse, question.allow), ("Cancel", "Paste"));
    }

    /// Turned around, a command reads as another one than what would run.
    #[test]
    fn what_hides_or_turns_text_is_to_be_seen() {
        let question = unsafe_paste("a\u{202e}b", "echo \u{202e}hsa.x\u{200b}\u{85}\n");
        assert!(question.detail.ends_with("echo ⟨U+202E⟩hsa.x⟨U+200B⟩⟨U+0085⟩\n"));
        assert!(question.detail.contains("“ab”"));
    }

    #[test]
    fn long_text_and_long_names_are_cut_and_said_to_be() {
        let question = clipboard_read(&"n".repeat(100), &"x".repeat(SHOWN + 7));
        assert!(question.detail.ends_with("\n… 7 more characters"));
        assert!(question.detail.contains(&format!("“{}…”", "n".repeat(39))));
        assert_eq!(short("a\x1b\nb"), "ab");
    }
}
