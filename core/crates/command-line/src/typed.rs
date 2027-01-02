//! A whole command as it is typed into a shell that is open: each word so that this
//! shell reads it back as it is, and nothing in one is run, filled in or looked up.

use crate::quote::{has_control, quoted};

/// How a shell takes its words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shell {
    /// zsh and bash.
    Posix,
    Fish,
    PowerShell {
        /// Windows' own, 5.1: it hands a quote on to a program only behind a backslash.
        is_windows_own: bool,
    },
}

impl Shell {
    /// By the name of its program: `zsh`. None for one that nobody here knows how to
    /// write for, and for what is no shell.
    pub fn named(name: &str) -> Option<Self> {
        Some(match name.strip_suffix(".exe").unwrap_or(name) {
            "zsh" | "bash" => Self::Posix,
            "fish" => Self::Fish,
            "pwsh" => Self::PowerShell { is_windows_own: false },
            "powershell" => Self::PowerShell { is_windows_own: true },
            _ => return None,
        })
    }

    /// `program` with its `words`, and `variables` for it alone. In PowerShell, which has
    /// no such thing, they stay set.
    ///
    /// None where a word has a character in it that the line would act on, and this shell
    /// has no way to write it.
    pub fn line(
        self,
        variables: &[(&str, &str)],
        program: &str,
        words: &[String],
    ) -> Option<String> {
        let mut line = String::new();
        for (name, value) in variables {
            let value = self.word(value)?;
            line += &match self {
                Self::Posix | Self::Fish => format!("{name}={value} "),
                Self::PowerShell { .. } => format!("$env:{name} = {value}; "),
            };
        }
        line += program;
        for word in words {
            line.push(' ');
            line += &self.word(word)?;
        }
        Some(line)
    }

    /// One word, so that it stays one and means nothing. None as [`Shell::line`] has it.
    pub fn word(self, word: &str) -> Option<String> {
        if self == Self::Posix {
            return Some(quoted(word));
        }
        if has_control(word) {
            return None;
        }
        let is_plain = |c: char| c.is_ascii_alphanumeric() || "+:./-_".contains(c);
        // PowerShell takes `-c:` and `-a.b` apart, and a number for one.
        if !word.is_empty() && word.chars().all(is_plain) && self == Self::Fish {
            return Some(word.to_owned());
        }
        let inside = match self {
            Self::Posix => unreachable!("done above"),
            Self::Fish => word.replace('\\', r"\\").replace('\'', r"\'"),
            Self::PowerShell { is_windows_own } => {
                let word = if is_windows_own { with_quotes(word) } else { word.to_owned() };
                let mut inside = String::with_capacity(word.len());
                for letter in word.chars() {
                    // It takes the curly ones for the plain one.
                    if matches!(letter, '\'' | '‘' | '’' | '‚' | '‛') {
                        inside.push(letter);
                    }
                    inside.push(letter);
                }
                inside
            }
        };
        Some(format!("'{inside}'"))
    }
}

/// `"` as a program finds it in its line: behind a backslash, and those before it twice.
fn with_quotes(word: &str) -> String {
    let (mut out, mut slashes) = (String::with_capacity(word.len()), 0);
    for letter in word.chars() {
        if letter == '"' {
            out.extend(std::iter::repeat_n('\\', slashes + 1));
        }
        slashes = if letter == '\\' { slashes + 1 } else { 0 };
        out.push(letter);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(shell: &str, words: &[&str]) -> Option<String> {
        let words: Vec<String> = words.iter().map(|it| (*it).to_owned()).collect();
        Shell::named(shell).unwrap().line(&[("NAME", "it's {\"a\": 1}")], "claude", &words)
    }

    #[test]
    fn each_shell_has_its_own_quotes() {
        let words = ["--model", "opus", "Bash(rm -rf *),$HOME", "it's", r#"a="b\""#, ""];
        assert_eq!(
            line("zsh", &words).unwrap(),
            r#"NAME='it'\''s {"a": 1}' claude --model opus 'Bash(rm -rf *),$HOME' 'it'\''s' 'a="b\"' ''"#
        );
        assert_eq!(line("bash", &words), line("zsh", &words));
        assert_eq!(
            line("fish", &words).unwrap(),
            r#"NAME='it\'s {"a": 1}' claude --model opus 'Bash(rm -rf *),$HOME' 'it\'s' 'a="b\\"' ''"#
        );
        assert_eq!(
            line("pwsh", &words).unwrap(),
            r#"$env:NAME = 'it''s {"a": 1}'; claude '--model' 'opus' 'Bash(rm -rf *),$HOME' 'it''s' 'a="b\"' ''"#
        );
        assert_eq!(
            line("powershell.exe", &words).unwrap(),
            r#"$env:NAME = 'it''s {\"a\": 1}'; claude '--model' 'opus' 'Bash(rm -rf *),$HOME' 'it''s' 'a=\"b\\\"' ''"#
        );
        // What it takes for a plain quote too.
        assert!(line("pwsh", &["it’s"]).unwrap().ends_with("'it’’s'"));
    }

    #[test]
    fn a_line_stays_one_line() {
        assert!(line("zsh", &["a\nb"]).unwrap().ends_with(r"$'a\x0Ab'"));
        assert_eq!(line("fish", &["a\nb"]), None);
        assert_eq!(line("pwsh", &["a\u{202e}b"]), None);
    }

    #[test]
    fn nobody_writes_for_a_shell_he_does_not_know() {
        for name in ["sh", "nu", "cmd.exe", "htop", ""] {
            assert_eq!(Shell::named(name), None, "{name}");
        }
    }
}
