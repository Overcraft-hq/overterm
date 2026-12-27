//! What a Windows console wrote, read as a person sees it. The console says how
//! its screen changes, not what a program printed: the blank after a prompt may
//! come as the cursor going one to the right.

/// The text in `written`, which is all that came so far: a cursor's move as the
/// blanks it leaves, and no other sequence. One that isn't whole yet is left out
/// until it is.
pub fn shown(written: &[u8]) -> String {
    let written = String::from_utf8_lossy(written);
    let mut chars = written.chars().peekable();
    let mut text = String::new();
    while let Some(c) = chars.next() {
        if c != '\u{1b}' {
            if !c.is_control() || matches!(c, '\r' | '\n' | '\t') {
                text.push(c);
            }
            continue;
        }
        match chars.next() {
            Some('[') => {
                let mut how = String::new();
                let end = loop {
                    match chars.next() {
                        Some(end @ '@'..='~') => break end,
                        Some(c) => how.push(c),
                        None => return text,
                    }
                };
                match end {
                    // To the right: so many, or one.
                    'C' => {
                        let by = how.parse::<u16>().unwrap_or(1).max(1);
                        text.extend(std::iter::repeat_n(' ', by.into()));
                    }
                    'A' | 'B' | 'D'..='H' | 'd' | 'f' => text.push(' '),
                    _ => {}
                }
            }
            // A title and the like, to its BEL or its ESC \.
            Some(']' | 'P' | 'X' | '^' | '_') => loop {
                match chars.next() {
                    Some('\u{7}') => break,
                    Some('\u{1b}') if chars.next_if_eq(&'\\').is_some() => break,
                    Some(_) => {}
                    None => return text,
                }
            },
            // As ESC ( B: to its end.
            Some(' '..='/') => while matches!(chars.next(), Some(' '..='/')) {},
            _ => {}
        }
    }
    text
}

#[test]
fn a_console_is_read_as_it_is_seen() {
    let cases = [
        // Git's bash at its prompt, as GitHub's machine wrote it.
        (
            "\u{1b}[?9001h\u{1b}[?25l\u{1b}[2J\u{1b}[m\u{1b}[H$\u{1b}[1C\u{1b}]0;C:\\bash.exe\u{7}\u{1b}[?25h",
            " $ ",
        ),
        ("last\u{1b}[Cwords", "last words"),
        ("Columns:\u{1b}[8C100\r\n", "Columns:        100\r\n"),
        ("$\u{1b}[1;3H", "$ "),
        ("a\u{1b}[31mb\u{1b}[0mc\u{8}", "abc"),
        ("a\u{1b}]0;one two\u{1b}\\b\u{1b}(Bc\u{1b}=d", "abcd"),
        // Cut anywhere, it is what is whole.
        ("$\u{1b}", "$"),
        ("$\u{1b}[1", "$"),
        ("$\u{1b}]0;title", "$"),
        ("a\u{1b}[99999999999Cb", "a b"),
    ];
    for (written, expected) in cases {
        assert_eq!(shown(written.as_bytes()), expected, "{written:?}");
    }
}
