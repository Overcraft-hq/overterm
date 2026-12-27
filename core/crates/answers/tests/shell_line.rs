//! `overterm-command-line` against what Swift's `ShellCommandLine` answered
//! (`Tests/Answers/shell-line`, `ShellLineAnswerTests`).

use overterm_command_line::{self as shell, Assignment, Command};
use serde_json::{Value, json};

fn assignment(it: &Assignment) -> Value {
    json!({ "name": it.name, "value": it.value })
}

fn command(it: &Command) -> Value {
    json!({
        "assignments": it.assignments.iter().map(assignment).collect::<Vec<_>>(),
        "wrappers": it.wrappers,
        "executable": it.executable,
        "tool": it.tool,
        "arguments": it.arguments,
    })
}

#[test]
fn a_lines_words_segments_and_commands() {
    overterm_answers::load("shell-line", "lines").check(|input| {
        let line = overterm_answers::text(input, "line");
        json!({
            "words": shell::words(line),
            "segments": shell::segments(line),
            "commands": shell::commands(line).iter().map(command).collect::<Vec<_>>(),
        })
    });
}

#[test]
fn an_assignment() {
    overterm_answers::load("shell-line", "assignments").check(|input| {
        shell::assignment(overterm_answers::text(input, "word"))
            .as_ref()
            .map_or(Value::Null, assignment)
    });
}

#[test]
fn a_garbled_line_is_still_read() {
    overterm_answers::load("shell-line", "lines").survives("line", 64, shell::commands);
    overterm_answers::load("shell-line", "assignments").survives("word", 64, shell::assignment);
}

#[test]
fn a_word_as_it_is_typed() {
    let answers = overterm_answers::load("shell-line", "quoted");
    answers.check(|input| {
        let word = overterm_answers::text(input, "word");
        json!({
            "quoted": shell::quote::quoted(word),
            "ansiC": shell::quote::ansi_c(word),
            "control": shell::quote::has_control(word),
            "path": shell::quote::quoted_path(word),
        })
    });
    answers.survives("word", 256, shell::quote::quoted);
}
