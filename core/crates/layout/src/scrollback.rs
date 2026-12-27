//! What was printed in a pane, as it is kept for the next time: the last of
//! its lines, with the escape sequences of their colours and no others.

use std::borrow::Cow;

/// The text without any escape sequence but those of its letters' styles. A
/// terminal says its palette before its text, which would hold on to the
/// colours of that day's theme; and a title or a clipboard is no text.
fn styled(text: &str) -> Cow<'_, str> {
    if !text.contains('\x1b') {
        return text.into();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('\x1b') {
        out.push_str(&rest[..at]);
        let sequence = sequence(&rest[at..]);
        if sequence.starts_with("\x1b[") && sequence.ends_with('m') {
            out.push_str(sequence);
        }
        rest = &rest[at + sequence.len()..];
    }
    out.push_str(rest);
    out.into()
}

/// The escape sequence that `text` begins with. One that doesn't end is all
/// that is left.
fn sequence(text: &str) -> &str {
    let bytes = text.as_bytes();
    let mut after = 2..bytes.len();
    let end = match bytes.get(1) {
        Some(b'[') => after.find(|it| (b'@'..=b'~').contains(&bytes[*it])),
        // To the bell or the terminator.
        Some(b']' | b'P' | b'_' | b'^' | b'X') => {
            after.find(|it| bytes[*it] == 7 || bytes[*it - 1..=*it] == *b"\x1b\\")
        }
        // Those that choose a character set have signs before their letter.
        _ => (1..bytes.len()).find(|it| !(b' '..=b'/').contains(&bytes[*it])),
    };
    // What ends one is a byte, but for a letter that no sequence has.
    let end = end.map_or(text.len(), |it| it + 1);
    &text[..(end..=text.len()).find(|it| text.is_char_boundary(*it)).unwrap_or(text.len())]
}

/// Whether a line says nothing: blanks, and styles nothing is written in.
pub fn is_blank(line: &str) -> bool {
    let mut characters = line.chars();
    while let Some(character) = characters.next() {
        match character {
            // As far as the byte that ends it, `@` to `~`.
            '\x1b' if characters.next() == Some('[') => {
                characters.find(|it| ('@'..='~').contains(it));
            }
            '\x1b' | ' ' | '\r' | '\t' => {}
            _ => return false,
        }
    }
    true
}

/// The last `most` lines and their styles, but for the blank ones after them.
/// The blanks at a line's end go too: in a narrower pane they would be a line
/// of their own.
pub fn trimmed(text: &str, most: usize) -> String {
    let text = styled(text);
    let line = |line: &str| -> usize {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if is_blank(line) { 0 } else { line.trim_end_matches(' ').len() }
    };
    let mut lines: Vec<&str> = text.split('\n').map(|it| &it[..line(it)]).collect();
    while lines.last().is_some_and(|it| it.is_empty()) {
        lines.pop();
    }
    lines[lines.len().saturating_sub(most)..].join("\n")
}
