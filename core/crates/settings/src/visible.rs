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
