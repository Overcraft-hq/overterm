//! A word as Overterm types it into a shell (Swift's `ShellWord`,
//! `ShellPaths.shellQuoted`): plain where it holds only safe characters,
//! single-quoted where it holds others, and in ANSI-C quotes (`$'…'`) where it
//! holds a character the line would act on rather than read — a control
//! character (`^U` erases what was typed, and the rest would stand outside
//! the quotes), a format character (a bidi override), a line or paragraph
//! separator — each written as its bytes: macOS's bash knows no `\u`. The same
//! answers as Swift's (`Tests/Answers/shell-line/quoted.jsonl`).

use std::fmt::Write as _;

/// Whether `word` holds a character the line would act on.
pub fn has_control(word: &str) -> bool {
    word.chars().any(is_control)
}

/// A control (Cc), format (Cf), line (Zl) or paragraph (Zp) separator.
pub fn is_control(c: char) -> bool {
    c.is_control()
        || c == '\u{2028}'
        || c == '\u{2029}'
        || FORMAT.iter().any(|(from, to)| (*from..=*to).contains(&u32::from(c)))
}

/// `word` as zsh and bash read it back: the one quoting of a word Overterm types.
pub fn quoted(word: &str) -> String {
    if has_control(word) {
        return ansi_c(word);
    }
    let plain = |c: char| c.is_ascii_alphanumeric() || "@%+=:,./-_".contains(c);
    // zsh reads a word's leading `=` as where that program is: `=ls` is /bin/ls.
    if !word.is_empty() && !word.starts_with('=') && word.chars().all(plain) {
        return word.to_owned();
    }
    format!("'{}'", word.replace('\'', r"'\''"))
}

/// A path as typed into a shell: plain where it is made of letters, digits,
/// marks and `/._-+,:@%`, else quoted as [`quoted`] would.
pub fn quoted_path(path: &str) -> String {
    let safe = |c: char| c.is_alphanumeric() || is_mark(c) || "/._-+,:@%".contains(c);
    if path.chars().all(safe) {
        return path.to_owned();
    }
    if has_control(path) {
        return ansi_c(path);
    }
    format!("'{}'", path.replace('\'', r"'\''"))
}

/// `word` in ANSI-C quotes: `\`, `'` and every character the line would act
/// on escaped (its UTF-8 bytes), the rest as it is.
pub fn ansi_c(word: &str) -> String {
    let mut out = String::from("$'");
    for c in word.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\'' => out.push_str("\\'"),
            c if is_control(c) => {
                let mut bytes = [0; 4];
                for byte in c.encode_utf8(&mut bytes).bytes() {
                    let _ = write!(out, "\\x{byte:02X}");
                }
            }
            c => out.push(c),
        }
    }
    out.push('\'');
    out
}

/// A combining mark (Unicode's M categories) of the blocks people write:
/// what Foundation's alphanumerics count and Rust's don't.
fn is_mark(c: char) -> bool {
    MARKS.iter().any(|(from, to)| (*from..=*to).contains(&u32::from(c)))
}

const MARKS: &[(u32, u32)] = &[
    (0x0300, 0x036F),
    (0x0483, 0x0489),
    (0x0591, 0x05BD),
    (0x0610, 0x061A),
    (0x064B, 0x065F),
    (0x0E31, 0x0E31),
    (0x0E34, 0x0E3A),
    (0x0E47, 0x0E4E),
    (0x1AB0, 0x1AFF),
    (0x1DC0, 0x1DFF),
    (0x20D0, 0x20FF),
    (0x3099, 0x309A),
    (0xFE00, 0xFE0F),
    (0xFE20, 0xFE2F),
];

/// Unicode's format characters (general category Cf).
const FORMAT: &[(u32, u32)] = &[
    (0x00AD, 0x00AD),
    (0x0600, 0x0605),
    (0x061C, 0x061C),
    (0x06DD, 0x06DD),
    (0x070F, 0x070F),
    (0x0890, 0x0891),
    (0x08E2, 0x08E2),
    (0x180E, 0x180E),
    (0x200B, 0x200F),
    (0x202A, 0x202E),
    (0x2060, 0x2064),
    (0x2066, 0x206F),
    (0xFEFF, 0xFEFF),
    (0xFFF9, 0xFFFB),
    (0x110BD, 0x110BD),
    (0x110CD, 0x110CD),
    (0x13430, 0x1343F),
    (0x1BCA0, 0x1BCA3),
    (0x1D173, 0x1D17A),
    (0xE0001, 0xE0001),
    (0xE0020, 0xE007F),
];
