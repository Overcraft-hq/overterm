//! The command's runs against a bridge that answers what it is given, as
//! Swift's (`Tests/Answers/cli/runs.jsonl`, `CLIAnswerTests`): each stream,
//! the exit status, every message sent.

use std::cell::RefCell;

use overterm_cli::bridge::{Bridge, Transport, Unanswered};
use serde_json::{Value, json};

struct Fake {
    answers: Vec<(u16, Vec<u8>)>,
    sent: RefCell<Vec<Value>>,
}

impl Transport for Fake {
    fn post(&self, body: &[u8], _: &Bridge) -> Result<(u16, Vec<u8>), Unanswered> {
        let mut sent = self.sent.borrow_mut();
        sent.push(serde_json::from_slice(body).unwrap_or(Value::Null));
        self.answers.get(sent.len() - 1).cloned().ok_or(Unanswered)
    }
}

fn run(input: &Value) -> (overterm_cli::Outcome, Vec<Value>) {
    let words = overterm_answers::texts(input, "words");
    let environment = input["environment"].as_object().cloned().unwrap_or_default();
    let stdin = input["stdin"].as_str().unwrap_or("").as_bytes().to_vec();
    let answers = input["answers"]
        .as_array()
        .expect("answers")
        .iter()
        .map(|it| {
            (
                it["status"].as_u64().expect("a status") as u16,
                it["body"].as_str().expect("a body").as_bytes().to_vec(),
            )
        })
        .collect();
    let fake = Fake { answers, sent: RefCell::new(Vec::new()) };
    let lookup = |name: &str| environment.get(name).and_then(Value::as_str).map(str::to_owned);
    let outcome = overterm_cli::run(&words, &lookup, &fake, &|| stdin.clone());
    (outcome, fake.sent.into_inner())
}

#[test]
fn the_commands_runs() {
    overterm_answers::load("cli", "runs").check(|input| {
        let (outcome, sent) = run(input);
        json!({"out": outcome.out, "err": outcome.err, "code": outcome.code, "sent": sent})
    });
}

#[test]
fn garbled_words_never_take_it_down() {
    for case in overterm_answers::load("cli", "runs").cases() {
        let joined = overterm_answers::texts(&case.input, "words").join("\u{1F}");
        for seed in 0..32 {
            let garbled = overterm_answers::garble(&joined, seed ^ ((case.line as u64) << 32));
            let mut input = case.input.clone();
            input["words"] = json!(garbled.split('\u{1F}').collect::<Vec<_>>());
            assert!(
                std::panic::catch_unwind(|| run(&input)).is_ok(),
                "line {} seed {seed}: {garbled:?}",
                case.line
            );
        }
    }
}
