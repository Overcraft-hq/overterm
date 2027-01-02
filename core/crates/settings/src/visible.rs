//! Text shown so that nothing in it is out of sight (Swift's `VisibleText`):
//! what a confirmation shows of something an agent may have written.

/// `text` with every character visible: a control or format character (a
/// direction override, a zero-width space) as its code, a long run of blank
/// space said as such, so nothing that takes effect is out of sight.
pub fn displayed(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut blank = String::new();
    let flush = |out: &mut String, blank: &mut String| {
        let count = blank.chars().count();
        if count > 4 {
            let lines = blank.chars().filter(|c| *c == '\n').count();
            match lines {
                0 => out.push_str(&format!(" ⟨{count} spaces⟩ ")),
                lines => {
                    out.push_str(&format!(" ⟨{count} blank characters, {lines} line breaks⟩ "))
                }
            }
        } else {
            out.push_str(blank);
        }
        blank.clear();
    };
    for c in text.chars() {
        if c == ' ' || c == '\n' || c == '\t' {
            blank.push(c);
            continue;
        }
        flush(&mut out, &mut blank);
        if is_hidden(c) {
            out.push_str(&format!("\\u{{{:X}}}", c as u32));
        } else {
            out.push(c);
        }
    }
    flush(&mut out, &mut blank);
    out
}

/// A text of several lines, each kept as a line of its own: what a person reads of a
/// longer text before a yes, and what is sent then. Besides what [`displayed`] shows, every
/// kind of blank is a plain space, and what draws nothing is its code: a wide space, a
/// filler, a run of variation selectors, which can carry a text that nobody sees. Empty
/// lines and a deep indentation are said as a count, so that nothing sits below the fold
/// or past the edge. Shown once more, it says the same.
pub fn displayed_lines(text: &str) -> String {
    let text = text.replace("\r\n", "\n");
    let mut lines: Vec<String> = Vec::new();
    let mut empty = 0;
    for line in text.split('\n') {
        let line = plain(line);
        let rest = line.trim_start_matches(' ');
        if rest.is_empty() {
            empty += 1;
            continue;
        }
        // Before the first words they say nothing.
        if !lines.is_empty() {
            match empty {
                0..=2 => lines.extend(std::iter::repeat_n(String::new(), empty)),
                _ => lines.push(format!("⟨{empty} empty lines⟩")),
            }
        }
        empty = 0;
        let indent = match line.len() - rest.len() {
            deep if deep > DEEPEST => format!("⟨{deep} spaces⟩ "),
            indent => " ".repeat(indent),
        };
        lines.push(indent + displayed(rest).trim_end_matches(' '));
    }
    lines.join("\n")
}

/// An indentation that is shown as it is.
const DEEPEST: usize = 12;

/// One line without what [`displayed`] leaves alone.
fn plain(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut before = None;
    for c in line.chars() {
        // The one that makes an emoji of the character before it is that one's.
        let is_emojis = c == EMOJI && before.is_some_and(|it| it != EMOJI);
        match c {
            '\t' => out.push_str("    "),
            _ if is_blank(c) => out.push(' '),
            _ if draws_nothing(c) && !is_emojis => {
                out.push_str(&format!("\\u{{{:X}}}", c as u32));
            }
            _ => out.push(c),
        }
        before = Some(c);
    }
    out
}

const EMOJI: char = '\u{FE0F}';

/// Unicode's space separators (Zs), and the braille cell with no dot in it.
fn is_blank(c: char) -> bool {
    matches!(
        c,
        ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}' | '\u{2800}'
    )
}

/// Unicode's default ignorable code points.
fn draws_nothing(c: char) -> bool {
    matches!(
        c as u32,
        0x00AD
            | 0x034F
            | 0x061C
            | 0x115F..=0x1160
            | 0x17B4..=0x17B5
            | 0x180B..=0x180F
            | 0x200B..=0x200F
            | 0x202A..=0x202E
            | 0x2060..=0x206F
            | 0x3164
            | 0xFE00..=0xFE0F
            | 0xFEFF
            | 0xFFA0
            | 0xFFF0..=0xFFF8
            | 0x1BCA0..=0x1BCA3
            | 0x1D173..=0x1D17A
            | 0xE0000..=0xE0FFF
    )
}

/// A control character (Cc), a format character (Cf), or a line or
/// paragraph separator.
fn is_hidden(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{2028}' | '\u{2029}')
        || FORMAT.iter().any(|(from, to)| (*from..=*to).contains(&(c as u32)))
}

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
