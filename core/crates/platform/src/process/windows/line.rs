//! What a program is started with, as Windows takes it: one line of text in
//! place of the arguments, and the environment as one block.
//!
//! A program cuts its line up itself, most with the C runtime's rules
//! (`CommandLineToArgvW` has the same): a space ends an argument, quotes keep
//! one together, `\"` is a quote, and backslashes mean themselves except
//! before a quote. `cmd.exe` has rules of its own; what goes to it is
//! [`raw`](crate::process::Command::raw).

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use crate::process::{Environment, ProcessError};

const QUOTE: u16 = b'"' as u16;
const BACKSLASH: u16 = b'\\' as u16;
const SPACE: u16 = b' ' as u16;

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
    if line.contains(&0) {
        return Err(ZERO);
    }
    line.push(0);
    // The system's own limit, whose error says nothing of it.
    if line.len() > 32_767 {
        return Err(ProcessError::Refused("the arguments are longer than Windows allows"));
    }
    Ok(line)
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

/// `path` as programs write it. [`Path::canonicalize`] answers `\\?\C:\x` and
/// `\\?\UNC\server\share`, which `cmd.exe` takes for no folder at all.
pub(crate) fn plain(path: &Path) -> PathBuf {
    use std::path::{Component, Prefix};
    let mut parts = path.components();
    let Some(Component::Prefix(prefix)) = parts.next() else { return path.to_owned() };
    let mut start = match prefix.kind() {
        Prefix::VerbatimDisk(letter) => std::ffi::OsString::from(format!("{}:", letter as char)),
        Prefix::VerbatimUNC(server, share) => {
            let mut start = std::ffi::OsString::from(r"\\");
            start.push(server);
            start.push(r"\");
            start.push(share);
            start
        }
        _ => return path.to_owned(),
    };
    start.push(r"\");
    let mut plain = PathBuf::from(start);
    plain.extend(parts.filter(|part| !matches!(part, Component::RootDir)));
    plain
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

    #[test]
    fn a_path_is_written_as_programs_know_it() {
        for (path, is) in [
            (r"\\?\C:\a b\c", r"C:\a b\c"),
            (r"\\?\C:\", r"C:\"),
            (r"\\?\UNC\server\share\x", r"\\server\share\x"),
            (r"\\?\UNC\wsl.localhost\Ubuntu\home", r"\\wsl.localhost\Ubuntu\home"),
            (r"C:\a", r"C:\a"),
            (r"\\wsl$\Ubuntu", r"\\wsl$\Ubuntu"),
            (r"\\?\Volume{1}\x", r"\\?\Volume{1}\x"),
        ] {
            assert_eq!(plain(Path::new(path)).as_os_str(), is, "{path}");
        }
    }
}
