//! The agents' questions as the Swift app reads and answers them
//! (`Tests/Answers/agents`, `AgentAnswerTests`).

use overterm_agents::answer::{Answer, Next, Press, Reply};
use overterm_agents::question::{Asks, Choice, Question};
use overterm_agents::screen::Screen;
use overterm_answers::{load, text};
use serde_json::{Value, json};

fn screen(input: &Value, of: &str) -> Screen {
    Screen::new(text(input, of), columns(input))
}

fn columns(input: &Value) -> usize {
    input["columns"].as_u64().expect("columns") as usize
}

fn question(asks: Asks) -> Value {
    let Asks::Question(question) = asks else { return Value::Null };
    let key = |it: &Choice| it.number.to_string();
    let choice = |it: &Choice| json!({ "key": key(it), "label": it.label, "marked": it.is_marked });
    json!({
        "question": question.text,
        "choices": question.choices.iter().map(choice).collect::<Vec<_>>(),
        "about": question.about,
        "above": question.begins_above,
        "deny": question.deny().map(key),
        "always": question.always().map(key),
        "approval": question.is_approval(),
        "summary": question.summary(),
    })
}

#[test]
fn a_question() {
    load("agents", "questions").check(|input| question(screen(input, "screen").asks()));
}

#[test]
fn a_dialog_and_whether_it_takes_words() {
    load("agents", "dialogs").check(|input| {
        let asks = screen(input, "screen").asks();
        json!({ "says": asks.says(), "words": asks.takes_words() })
    });
}

#[test]
fn a_key_and_what_follows_it() {
    load("agents", "presses").check(|input| {
        let now = screen(input, "screen");
        let number = input["number"].as_u64().expect("a number") as u8;
        let asked: Option<Question> = match now.asks() {
            Asks::Question(question) => Some(question),
            _ => None,
        };
        let mut answer: Option<Answer> = asked.and_then(|it| it.answer(number, &now));
        let press = answer.as_ref().map(|it| match it.press() {
            Press::Return => "return".to_owned(),
            Press::Digit(digit) => digit.to_string(),
        });
        let mut next = Next::Look;
        for later in input["later"].as_array().expect("screens") {
            let later = Screen::new(later.as_str().expect("a screen"), columns(input));
            if let (Next::Look, Some(answer)) = (next, &mut answer) {
                next = answer.look(&later);
            }
        }
        json!({ "press": press, "return": next == Next::Return })
    });
}

#[test]
fn words_and_whether_they_have_arrived() {
    load("agents", "replies").check(|input| {
        let line = Reply::one_line(text(input, "text"));
        let reply = Reply::new(text(input, "text"), &screen(input, "before"));
        let arrived = reply.is_some_and(|mut it| it.look(&screen(input, "now")) == Next::Return);
        json!({ "line": line, "arrived": arrived })
    });
}

#[test]
fn a_garbled_screen_is_still_read() {
    for name in ["questions", "dialogs"] {
        for columns in [0, 20, 80] {
            load("agents", name).survives("screen", 32, |text| Screen::new(text, columns).asks());
        }
    }
}
