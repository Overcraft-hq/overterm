//! A command line read as a POSIX shell splits it, never run: its words, its
//! commands (split at `|`, `&&`, `;`…), and in each the program behind
//! reserved words (`if`, `then`, `{`, `!`…), assignments and wrappers
//! (`sudo`, `env`, `time`, `watch`, `timeout`, `aws-vault exec`, `op run`,
//! `mise exec`…) — and inside the strings a shell runs (`bash -c '…'`,
//! `env -S '…'`): `aws-vault exec acme -- terraform apply` is an apply.
//!
//! What a pane runs is only known by what its shell says of it. Whatever
//! wants to know (a tab's icon now, Kubernetes and Terraform later) reads it
//! through this one splitter, so that they agree on what a line says.

pub mod quote;
mod tokens;
mod wrappers;

#[cfg(test)]
mod tests;

use wrappers::{COMMANDLESS, LEADING, Positionals, SHELLS, wrapper};

/// A `NAME=value` before the command (`env TF_WORKSPACE=prod terraform …`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Assignment {
    pub name: String,
    pub value: String,
}

/// One command of a line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    /// The assignments before it, in order: before the wrappers and between
    /// them (`env -u FOO TF_WORKSPACE=prod terraform`).
    pub assignments: Vec<Assignment>,
    /// The wrappers it runs behind, outermost first (`sudo`, `env`).
    pub wrappers: Vec<String>,
    /// The command's word as written: `/usr/local/bin/terraform`.
    pub executable: String,
    /// Its last path component, `.exe` taken off: `terraform`.
    pub tool: String,
    /// The words after it.
    pub arguments: Vec<String>,
}

impl Command {
    /// What the line assigns `name`: the last one, which is what the command
    /// sees.
    pub fn assigned(&self, name: &str) -> Option<&str> {
        self.assignments.iter().rev().find(|it| it.name == name).map(|it| it.value.as_str())
    }
}

/// The line's words, as the shell splits them: `'…'` (and the `'\''` that
/// puts a quote in one), `"…"` and `\ ` keep a space in a word, their quotes
/// taken off; `''` is an empty word. Unclosed, the rest is the word.
/// Operators are words here too: for a line's commands, [`segments`].
pub fn words(line: &str) -> Vec<String> {
    tokens::tokens(line, false).into_iter().flatten().collect()
}

/// The line's commands, each its words: split at `|`, `||`, `&&`, `;`, `&`,
/// parentheses and newlines outside quotes.
pub fn segments(line: &str) -> Vec<Vec<String>> {
    tokens::tokens(line, true)
}

/// Every command of the line that has one, in order: those of a `bash -c`
/// string and an `env -S` one among them.
pub fn commands(line: &str) -> Vec<Command> {
    in_line(line, 0)
}

/// The first command of one segment's words, past reserved words, the
/// assignments, the wrappers and the wrappers' own options. None when there
/// is none (only assignments, a wrapper with nothing after it).
pub fn command(words: &[String]) -> Option<Command> {
    of_segment(words.to_vec(), 0).into_iter().next()
}

/// `NAME=value`, a name being letters, digits and `_`.
pub fn assignment(word: &str) -> Option<Assignment> {
    let (name, value) = word.split_once('=')?;
    let named = !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '_');
    named.then(|| Assignment { name: name.into(), value: value.into() })
}

/// How deep strings inside strings are read (`bash -c "env -S '…'"`).
const DEEPEST: usize = 4;

fn in_line(line: &str, depth: usize) -> Vec<Command> {
    if depth > DEEPEST {
        return Vec::new();
    }
    segments(line).into_iter().flat_map(|segment| of_segment(segment, depth)).collect()
}

/// What stands before a command, gathered as its segment is read.
#[derive(Default)]
struct Before {
    assignments: Vec<Assignment>,
    wrappers: Vec<String>,
}

impl Before {
    /// The commands of a line run inside this one, behind what came before.
    fn inner(&self, line: &str, depth: usize) -> Vec<Command> {
        let mut inside = in_line(line, depth + 1);
        for command in &mut inside {
            command.assignments.splice(0..0, self.assignments.iter().cloned());
            command.wrappers.splice(0..0, self.wrappers.iter().cloned());
        }
        inside
    }
}

/// The command of one segment, or the commands of the string it runs.
fn of_segment(mut words: Vec<String>, depth: usize) -> Vec<Command> {
    let mut index = 0;
    let mut before = Before::default();
    while index < words.len() {
        let word = words[index].as_str();
        if before.assignments.is_empty() && before.wrappers.is_empty() {
            if COMMANDLESS.contains(&word) {
                return Vec::new();
            }
            if LEADING.contains(&word) {
                index += 1;
                continue;
            }
        }
        if let Some(found) = assignment(word) {
            before.assignments.push(found);
            index += 1;
            continue;
        }
        let Some(wrapper) = wrapper(word) else { break };
        let mut at = index + 1;
        if !wrapper.subcommands.is_empty() {
            // `op run`: its own options, then the subcommand; with any other
            // it is the command itself.
            while at < words.len() && is_option(&words[at]) {
                at += if wrapper.valued.contains(&words[at].as_str()) { 2 } else { 1 };
            }
            if !words.get(at).is_some_and(|it| wrapper.subcommands.contains(&it.as_str())) {
                break;
            }
            at += 1;
        }
        before.wrappers.push(words[index].clone());
        index = at;
        let mut positionals = wrapper.positionals;
        while index < words.len() {
            let word = words[index].as_str();
            if word == "--" {
                index += 1;
                break;
            }
            if is_option(word) {
                let (name, attached) = option(word, wrapper.lines, wrapper.splits);
                let is_line = wrapper.lines.contains(&name.as_str());
                if is_line || wrapper.splits.contains(&name.as_str()) {
                    let at = if attached.is_none() { index + 1 } else { index };
                    let Some(value) = attached.or_else(|| words.get(at).cloned()) else {
                        return Vec::new();
                    };
                    if is_line {
                        return before.inner(&value, depth);
                    }
                    // `env -S`: its words take its place, read on as env's.
                    words.splice(index..=at, crate::words(&value));
                    continue;
                }
                index += if wrapper.valued.contains(&word) { 2 } else { 1 };
                continue;
            }
            match positionals {
                Positionals::Count(0) => break,
                Positionals::Count(count) => positionals = Positionals::Count(count - 1),
                Positionals::UntilDashes => {}
            }
            index += 1;
        }
        if wrapper.via_shell && index < words.len() {
            return before.inner(&words[index..].join(" "), depth);
        }
    }
    if index >= words.len() {
        return Vec::new();
    }
    let arguments = words.split_off(index + 1);
    let executable = words.swap_remove(index);
    let tool = tool(&executable);
    if SHELLS.contains(&tool.as_str())
        && let Some(line) = shell_string(&arguments)
    {
        before.wrappers.push(tool);
        return before.inner(line, depth);
    }
    let Before { assignments, wrappers } = before;
    vec![Command { assignments, wrappers, executable, tool, arguments }]
}

fn tool(executable: &str) -> String {
    let trimmed = executable.trim_end_matches('/');
    let last = trimmed.rsplit('/').next().unwrap_or(trimmed);
    let stem = last.len().checked_sub(4).and_then(|at| last.split_at_checked(at));
    match stem {
        Some((stem, end)) if end.eq_ignore_ascii_case(".exe") && !stem.is_empty() => stem.into(),
        _ => last.into(),
    }
}

/// `-x`, `--long`, `--long=value`: not `-`, not `--`.
fn is_option(word: &str) -> bool {
    word.len() > 1 && word.starts_with('-') && word != "--"
}

/// An option's name, and its value when attached (`--split-string=…`,
/// `-S'…'`) to one of `lines` or `splits`.
fn option(word: &str, lines: &[&str], splits: &[&str]) -> (String, Option<String>) {
    if word.starts_with("--") {
        if let Some((name, value)) = word.split_once('=') {
            return (name.into(), Some(value.into()));
        }
    } else if let Some((name, value)) = word.split_at_checked(2)
        && !value.is_empty()
        && (lines.contains(&name) || splits.contains(&name))
    {
        return (name.into(), Some(value.into()));
    }
    (word.into(), None)
}

/// The string a shell's `-c` runs: `-c`, or a cluster with `c` in it (`-lc`),
/// makes the first word that is no option the line. None without one (`bash
/// deploy.sh`).
fn shell_string(arguments: &[String]) -> Option<&str> {
    let mut asked = false;
    let mut index = 0;
    while let Some(word) = arguments.get(index).map(String::as_str) {
        if word == "--" {
            index += 1;
            break;
        }
        if matches!(word, "-o" | "+o" | "-O" | "+O") {
            index += 2;
            continue;
        }
        if word.len() > 1 && word.starts_with(['-', '+']) {
            asked |= !word.starts_with("--") && word[1..].contains('c');
            index += 1;
            continue;
        }
        break;
    }
    arguments.get(index).filter(|_| asked).map(String::as_str)
}
