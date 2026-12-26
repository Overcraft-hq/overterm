//! What files dropped on a pane type: their paths, as a shell takes them.

use std::path::Path;

/// The paths as words of a command line, a blank after the last so that the
/// next thing typed is a word of its own.
pub fn typed<P: AsRef<Path>>(paths: impl IntoIterator<Item = P>) -> String {
    let mut text = String::new();
    for path in paths {
        text.push_str(&quoted(&path.as_ref().to_string_lossy()));
        text.push(' ');
    }
    text
}

/// One word of a shell's command line, whatever is in it. A name with a line
/// break in it would run what follows: such characters are written out.
fn quoted(word: &str) -> String {
    let plain = |char: char| char.is_alphanumeric() || "/._-+,:@%".contains(char);
    if !word.is_empty() && word.chars().all(plain) {
        word.to_owned()
    } else if word.chars().any(acts) {
        let mut text = String::from("$'");
        for char in word.chars() {
            match char {
                '\\' => text.push_str("\\\\"),
                '\'' => text.push_str("\\'"),
                _ if acts(char) => match u32::from(char) {
                    code @ 0..=0xff => text.push_str(&format!("\\x{code:02x}")),
                    code @ 0x100..=0xffff => text.push_str(&format!("\\u{code:04x}")),
                    code => text.push_str(&format!("\\U{code:08x}")),
                },
                _ => text.push(char),
            }
        }
        text + "'"
    } else {
        format!("'{}'", word.replace('\'', r"'\''"))
    }
}

/// Characters a terminal or a line editor would act on, or that hide what the
/// name is: controls, line separators and the marks that turn text around.
pub(crate) fn acts(char: char) -> bool {
    char.is_control()
        || matches!(char,
            '\u{ad}' | '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}'
            | '\u{e0001}'..='\u{e007f}')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_words_of_a_command_line() {
        assert_eq!(typed(["/tmp/a.txt"]), "/tmp/a.txt ");
        assert_eq!(typed(["/tmp/two words", "/b"]), "'/tmp/two words' /b ");
        assert_eq!(typed(["/tmp/it's"]), r"'/tmp/it'\''s' ");
        assert_eq!(typed(["/tmp/$(id)`id`;&"]), "'/tmp/$(id)`id`;&' ");
        assert_eq!(typed(["/tmp/şğı日本"]), "/tmp/şğı日本 ");
        assert_eq!(typed(Vec::<&str>::new()), "");
    }

    #[test]
    fn a_name_can_neither_run_nor_hide_anything() {
        assert_eq!(typed(["/a\nrm -rf b"]), "$'/a\\x0arm -rf b' ");
        assert_eq!(typed(["/a\x1b[31m'\\"]), "$'/a\\x1b[31m\\'\\\\' ");
        assert_eq!(typed(["/a\u{202e}txt.exe"]), "$'/a\\u202etxt.exe' ");
        assert!(!typed(["/\u{e0041}\r\u{7f}\u{85}"]).chars().any(acts));
    }
}
