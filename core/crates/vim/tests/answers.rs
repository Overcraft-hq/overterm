//! The Swift engine's answers to the same keys (`Tests/Answers/vim`, written by
//! `VimAnswerTests`): `engine` the cases of its own tests, `vim` those Vim was
//! asked. Where this engine is as Vim is and the Swift one isn't, the
//! difference is written beside the file, with the group's reason from
//! `tests/cases`.

mod pane;

use pane::Editor;
use serde_json::{Value, json};

fn answer(input: &Value) -> Value {
    let mut editor = Editor::new(overterm_answers::text(input, "text"));
    editor.clipboard = input["clipboard"].as_str().map(str::to_owned);
    editor.keys(overterm_answers::text(input, "keys"));
    json!({"after": editor.shown(), "copied": editor.clipboard})
}

#[test]
fn the_swift_engines_own_cases() {
    overterm_answers::load("vim", "engine").check(answer);
}

#[test]
fn the_cases_vim_was_asked() {
    overterm_answers::load("vim", "vim").check(answer);
}
