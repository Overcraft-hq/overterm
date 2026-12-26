//! What a program is started with, as Windows takes it: one line of text in
//! place of the arguments, and the environment as one block.
//!
//! A program cuts its line up itself, most with the C runtime's rules
//! (`CommandLineToArgvW` has the same): a space ends an argument, quotes keep
//! one together, `\"` is a quote, and backslashes mean themselves except
//! before a quote. `cmd.exe` has rules of its own: what goes to it is
//! [`raw`](crate::process::Command::raw), and a script it is to run has its
//! line from [`script_line`].

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use crate::process::{Environment, ProcessError};

const QUOTE: u16 = b'"' as u16;
const BACKSLASH: u16 = b'\\' as u16;
const SPACE: u16 = b' ' as u16;
const PERCENT: u16 = b'%' as u16;

const ZERO: ProcessError =
    ProcessError::Refused("an argument, a variable or a path has a zero byte in it");

/// `text` for a call that reads until a zero.
pub(crate) fn wide(text: &OsStr) -> Result<Vec<u16>, ProcessError> {
    let mut wide: Vec<u16> = text.encode_wide().collect();
    if wide.contains(&0) {
        return Err(ZERO);
    }
    wide.push(0);
    Ok(wide)
}

/// One argument, quoted only if it has to be: some programs look at the line
/// itself, and `/c` is not `"/c"` to them.
fn push_quoted(line: &mut Vec<u16>, argument: &[u16]) {
    let splits = |unit: &u16| [SPACE, 9, 10, 11, QUOTE].contains(unit);
    if !argument.is_empty() && !argument.iter().any(splits) {
        line.extend(argument);
        return;
    }
    line.push(QUOTE);
    let mut backslashes = 0;
    for &unit in argument {
        if unit == BACKSLASH {
            backslashes += 1;
        } else {
            if unit == QUOTE {
                // Those before it are doubled, and one more makes it a letter.
                line.extend(std::iter::repeat_n(BACKSLASH, backslashes + 1));
            }
            backslashes = 0;
        }
        line.push(unit);
    }
    line.extend(std::iter::repeat_n(BACKSLASH, backslashes));
    line.push(QUOTE);
}

/// One argument of a command: to be quoted, or as it is.
#[derive(Clone)]
pub(crate) enum Word {
    Argument(std::ffi::OsString),
    Raw(std::ffi::OsString),
}

/// The whole line, the program's name first. That one is read by simpler
/// rules, and can have no quote in it as no path has one.
pub(crate) fn command_line(program: &Path, words: &[Word]) -> Result<Vec<u16>, ProcessError> {
    let mut line = vec![QUOTE];
    line.extend(program.as_os_str().encode_wide());
    line.push(QUOTE);
    for word in words {
        line.push(SPACE);
        match word {
            Word::Argument(text) => {
                push_quoted(&mut line, &text.encode_wide().collect::<Vec<_>>());
            }
            Word::Raw(text) => line.extend(text.encode_wide()),
        }
    }
    // The system's own limit, whose error says nothing of it.
    finished(line, 32_767, "the arguments are longer than Windows allows")
}

/// The line for `cmd`, which is `cmd.exe`, to run `script`: nothing of the
/// arguments is a command to it, or a variable, and what the script hands on
/// as `%*` is read as [`command_line`]'s is. A script that uses them in any
/// other way (`%1`, `call`) reads them by its own rules.
pub(crate) fn script_line(
    cmd: &Path,
    script: &Path,
    words: &[Word],
) -> Result<Vec<u16>, ProcessError> {
    let mut line = vec![QUOTE];
    line.extend(cmd.as_os_str().encode_wide());
    // With its extensions, which the trick with `%` needs; `!` is a letter;
    // nothing of the person's runs first; only the outer quotes are taken off.
    line.extend("\" /e:ON /v:OFF /d /s /c \"".encode_utf16());
    push_for_cmd(&mut line, &script.as_os_str().encode_wide().collect::<Vec<_>>())?;
    for word in words {
        line.push(SPACE);
        match word {
            Word::Argument(text) => {
                push_for_cmd(&mut line, &text.encode_wide().collect::<Vec<_>>())?;
            }
            Word::Raw(text) => line.extend(text.encode_wide()),
        }
    }
    line.push(QUOTE);
    finished(line, 8_191, "the arguments are longer than cmd.exe allows")
}

fn finished(
    mut line: Vec<u16>,
    most: usize,
    longer: &'static str,
) -> Result<Vec<u16>, ProcessError> {
    if line.contains(&0) {
        return Err(ZERO);
    }
    line.push(0);
    if line.len() > most {
        return Err(ProcessError::Refused(longer));
    }
    Ok(line)
}

/// One argument, for `cmd.exe` to see letters in and the program after it the
/// same argument. In quotes only `%` and a quote mean anything to `cmd`.
fn push_for_cmd(line: &mut Vec<u16>, argument: &[u16]) -> Result<(), ProcessError> {
    const LINES: ProcessError =
        ProcessError::Refused("a .cmd file can't be given an argument of more than one line");
    let is_plain = |unit: &u16| match u8::try_from(*unit) {
        Ok(byte) if byte.is_ascii() => {
            byte.is_ascii_alphanumeric() || b"-_./\\:@+#".contains(&byte)
        }
        // Some control characters are between those.
        Ok(byte) => byte >= 0xA0,
        Err(_) => true,
    };
    if argument.iter().any(|unit| [0x0A, 0x0D].contains(unit)) {
        return Err(LINES);
    }
    // One that ends with a backslash too: a script may put quotes around it.
    let is_quoted =
        argument.last().is_none_or(|last| *last == BACKSLASH) || !argument.iter().all(is_plain);
    if is_quoted {
        line.push(QUOTE);
    }
    let mut backslashes = 0;
    for &unit in argument {
        match unit {
            QUOTE => {
                // Two are one to the program, and to `cmd` the end of a quoted
                // part and the beginning of the next.
                line.extend(std::iter::repeat_n(BACKSLASH, backslashes));
                line.push(QUOTE);
            }
            // A `%` alone is one, but the next would make a variable's name of
            // what is between. So the name of one comes after each, of which
            // no letter is asked for.
            PERCENT => line.extend("%%cd:~,".encode_utf16()),
            _ => {}
        }
        backslashes = if unit == BACKSLASH { backslashes + 1 } else { 0 };
        line.push(unit);
    }
    if is_quoted {
        line.extend(std::iter::repeat_n(BACKSLASH, backslashes));
        line.push(QUOTE);
    }
    Ok(())
}

/// `NAME=value`, each ended by a zero, and one more at the end. In the order
/// an [`Environment`] has here, which is the one the system asks for.
pub(crate) fn environment_block(environment: &Environment) -> Result<Vec<u16>, ProcessError> {
    let mut block = Vec::new();
    for (name, value) in environment.iter() {
        let start = block.len();
        block.extend(name.encode_wide());
        // One may begin with it: `=C:` is how cmd keeps a drive's folder.
        if block.len() == start || block[start + 1..].contains(&u16::from(b'=')) {
            return Err(ProcessError::Refused("a variable's name is empty or has a = in it"));
        }
        block.push(u16::from(b'='));
        block.extend(value.encode_wide());
        if block[start..].contains(&0) {
            return Err(ZERO);
        }
        block.push(0);
    }
    if block.is_empty() {
        block.push(0);
    }
    block.push(0);
    Ok(block)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(line: &[u16]) -> String {
        String::from_utf16(line).unwrap()
    }

    #[test]
    fn an_argument_is_quoted_as_the_c_runtime_reads_it() {
        for (argument, quoted) in [
            ("plain", "plain"),
            ("/c", "/c"),
            (r"C:\a\", r"C:\a\"),
            ("", r#""""#),
            ("two words", r#""two words""#),
            (r"C:\two words\", r#""C:\two words\\""#),
            (r#"say "hi""#, r#""say \"hi\"""#),
            (r#"a\"b"#, r#""a\\\"b""#),
            (r"a\\b c", r#""a\\b c""#),
            ("tab\there", "\"tab\there\""),
            ("%PATH%&echo", "%PATH%&echo"),
        ] {
            let mut line = Vec::new();
            push_quoted(&mut line, &argument.encode_utf16().collect::<Vec<_>>());
            assert_eq!(text(&line), quoted, "{argument}");
        }
    }

    #[test]
    fn an_argument_is_quoted_as_cmd_reads_it() {
        for (argument, quoted) in [
            ("plain", "plain"),
            ("--a=b", r#""--a=b""#),
            (r"C:\a\b.txt", r"C:\a\b.txt"),
            (r"C:\a\", r#""C:\a\\""#),
            ("", r#""""#),
            ("ığ日", "ığ日"),
            ("a&b|c", r#""a&b|c""#),
            (r#"say "hi" & x"#, r#""say ""hi"" & x""#),
            (r#"a\"b"#, r#""a\\""b""#),
            ("%PATH%", r#""%%cd:~,%PATH%%cd:~,%""#),
        ] {
            let mut line = Vec::new();
            push_for_cmd(&mut line, &argument.encode_utf16().collect::<Vec<_>>()).unwrap();
            assert_eq!(text(&line), quoted, "{argument}");
        }
        for refused in ["two\nlines", "two\r"] {
            let refused = refused.encode_utf16().collect::<Vec<_>>();
            assert!(push_for_cmd(&mut Vec::new(), &refused).is_err());
        }
    }

    #[test]
    fn a_script_is_cmds_to_run() {
        let (cmd, script) = (Path::new(r"C:\W\cmd.exe"), Path::new(r"C:\a b\x.cmd"));
        let words = [Word::Argument("a b".into()), Word::Raw("-l".into())];
        let line = script_line(cmd, script, &words).unwrap();
        let expected = r#""C:\W\cmd.exe" /e:ON /v:OFF /d /s /c ""C:\a b\x.cmd" "a b" -l""#;
        assert_eq!(text(&line), format!("{expected}\0"));
        let long = script_line(cmd, script, &[Word::Argument("x".repeat(9_000).into())]);
        assert!(matches!(long, Err(ProcessError::Refused(_))));
    }

    #[test]
    fn a_line_has_the_program_quoted_and_what_is_raw_as_it_is() {
        let words = [Word::Argument("a b".into()), Word::Raw("/c \"dir \"x\"\"".into())];
        let line = command_line(Path::new(r"C:\Program Files\x.exe"), &words).unwrap();
        assert_eq!(text(&line), "\"C:\\Program Files\\x.exe\" \"a b\" /c \"dir \"x\"\"\0");
        for refused in ["a\0b".to_owned(), "x".repeat(40_000)] {
            let line = command_line(Path::new("x"), &[Word::Argument(refused.into())]);
            assert!(matches!(line, Err(ProcessError::Refused(_))));
        }
    }

    #[test]
    fn the_environment_is_one_block() {
        let block = |pairs: &[(&str, &str)]| {
            environment_block(&pairs.iter().copied().collect()).map(|block| text(&block))
        };
        let given = [("b", "2"), ("A", "1"), ("=C:", r"C:\x")];
        assert_eq!(block(&given).unwrap(), "=C:=C:\\x\0A=1\0b=2\0\0");
        assert_eq!(block(&[]).unwrap(), "\0\0");
        for refused in [("", "x"), ("a=b", "x"), ("a", "x\0y")] {
            assert!(matches!(block(&[refused]), Err(ProcessError::Refused(_))));
        }
    }
}
