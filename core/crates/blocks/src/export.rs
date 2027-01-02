//! A pane's whole output, read in the editor or saved to a file (Swift's
//! `PaneOutputExport`): what goes out, scrubbed where the caller says, and
//! refused where the pane printed Terraform's secrets; and the file it is
//! saved to.

use unicode_segmentation::UnicodeSegmentation;

/// Whether a pane's output goes out, and as what.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    Text(String),
    Refused(String),
}

/// `text` as the pane holds it; `scrub` what is done to a selection the
/// pane's kind asks to be scrubbed (a pod's output through the masking rules).
pub fn decide(
    text: Option<&str>,
    terraform_sensitive: bool,
    scrub: impl FnOnce(&str) -> String,
) -> Decision {
    if terraform_sensitive {
        return Decision::Refused("Not opened: this pane printed Terraform's secrets".into());
    }
    let trimmed = trimmed(text.unwrap_or(""));
    if trimmed.is_empty() {
        return Decision::Refused("Nothing in this pane yet".into());
    }
    Decision::Text(scrub(&trimmed))
}

/// Trailing blank lines (the screen below the prompt) and trailing spaces
/// dropped; a newline at the end.
pub fn trimmed(text: &str) -> String {
    let mut lines: Vec<&str> = text.split('\n').map(|line| line.trim_end_matches(' ')).collect();
    while lines.last().is_some_and(|line| line.is_empty()) {
        lines.pop();
    }
    if lines.is_empty() { String::new() } else { lines.join("\n") + "\n" }
}

/// "output-web-20261201-1405.txt": the pane's title as a file name, and when
/// (the computer's own time, as the caller reads it).
///
/// As the Swift app does it: each scalar that isn't a letter, a mark, a digit,
/// `-`, `_` or `.` becomes `-`; a run of `-` (a whole character each, so not
/// one a mark sits on) becomes one; `-` and `.` go from both ends, scalar by
/// scalar; and 40 characters are kept.
pub fn file_name(title: &str, at: jiff::civil::DateTime) -> String {
    let replaced: String = title.chars().map(|c| if is_allowed(c) { c } else { '-' }).collect();
    let mut name = String::new();
    let mut after_dash = false;
    for grapheme in replaced.graphemes(true) {
        let dash = grapheme == "-";
        if !(dash && after_dash) {
            name.push_str(grapheme);
        }
        after_dash = dash;
    }
    let mut name: String = name.trim_matches(['-', '.']).to_owned();
    if name.graphemes(true).count() > 40 {
        name = name.graphemes(true).take(40).collect();
    }
    let when = at.strftime("%Y%m%d-%H%M");
    if name.is_empty() { format!("output-{when}.txt") } else { format!("output-{name}-{when}.txt") }
}

/// Foundation's `CharacterSet.alphanumerics` (letters, marks, digits) and
/// `-_.`. Rust's alphanumerics leave out most combining marks; those of the
/// blocks people write are added.
fn is_allowed(c: char) -> bool {
    c.is_alphanumeric()
        || matches!(c, '-' | '_' | '.')
        || matches!(
            c,
            '\u{300}'..='\u{36F}'
                | '\u{483}'..='\u{489}'
                | '\u{591}'..='\u{5BD}'
                | '\u{610}'..='\u{61A}'
                | '\u{64B}'..='\u{65F}'
                | '\u{1AB0}'..='\u{1AFF}'
                | '\u{1DC0}'..='\u{1DFF}'
                | '\u{20D0}'..='\u{20FF}'
                | '\u{3099}'..='\u{309A}'
                | '\u{FE00}'..='\u{FE0F}'
                | '\u{FE20}'..='\u{FE2F}'
        )
}

/// What a pane printed as text alone, from its text with colours (`TerminalPane::printed`):
/// every escape sequence out — CSI, OSC to its BEL or ST, DCS, APC and PM to their ST, and
/// the two-character ones —, and a line a `\n`.
pub fn plain(styled: &str) -> String {
    let mut out = String::with_capacity(styled.len());
    let mut chars = styled.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => match chars.next() {
                Some('[') => {
                    for c in chars.by_ref() {
                        if ('\u{40}'..='\u{7e}').contains(&c) {
                            break;
                        }
                    }
                }
                Some(']' | 'P' | '_' | '^' | 'X') => {
                    while let Some(c) = chars.next() {
                        if c == '\u{7}' {
                            break;
                        }
                        if c == '\u{1b}' && chars.peek() == Some(&'\\') {
                            chars.next();
                            break;
                        }
                    }
                }
                _ => {}
            },
            '\r' => {
                if chars.peek() != Some(&'\n') {
                    out.push('\n');
                }
            }
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::plain;

    #[test]
    fn colours_and_what_a_terminal_is_told_go() {
        let styled = "\u{1b}]4;0;rgb:1d/1f/21\u{1b}\\\u{1b}]0;title\u{7}$ \u{1b}[1;31mls\u{1b}[0m\r\nout\r\n\u{1b}Pdcs\u{1b}\\end";
        assert_eq!(plain(styled), "$ ls\nout\nend");
        assert_eq!(plain("a\rb"), "a\nb");
        assert_eq!(plain("plain ünïcode"), "plain ünïcode");
    }
}
