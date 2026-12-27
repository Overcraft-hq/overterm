//! A checkpoint as Swift's `Checkpoint` and `CheckpointCap` have it
//! (`Tests/Answers/checkpoints`).

use std::time::Duration;

use jiff::{Timestamp, tz::TimeZone};
use overterm_answers::{load, text, texts};
use overterm_checkpoints::checkpoint::{first_choice, size};
use overterm_checkpoints::{Checkpoint, Limits, Reason};
use serde_json::{Value, json};

const REASONS: [(&str, Reason); 3] = [
    ("turn", Reason::TurnEnded),
    ("prompt", Reason::BeforePrompt),
    ("restore", Reason::BeforeRestore),
];

fn reason(input: &Value) -> Reason {
    REASONS.into_iter().find(|it| it.0 == text(input, "reason")).unwrap().1
}

fn number(input: &Value, name: &str) -> i64 {
    input[name].as_i64().unwrap()
}

fn one(number: u32, tree: &str, after: i64) -> Checkpoint {
    Checkpoint {
        id: format!("c{number}"),
        tree: tree.to_owned(),
        number,
        at: Timestamp::from_second(1_798_000_000 + after).unwrap(),
        reason: Reason::TurnEnded,
        turn: number,
        agent: None,
    }
}

#[test]
fn what_the_store_says() {
    let answers = load("checkpoints", "read");
    answers.check(|input| {
        let found = Checkpoint::read(text(input, "printed"));
        let one = |it: &Checkpoint| {
            json!({
                "id": it.id,
                "tree": it.tree,
                "number": it.number,
                "at": it.at.as_second(),
                "reason": REASONS.into_iter().find(|reason| reason.1 == it.reason).unwrap().0,
                "turn": it.turn,
                "agent": it.agent,
                "title": it.title(),
            })
        };
        json!(found.iter().map(one).collect::<Vec<_>>())
    });
    answers.survives("printed", 64, Checkpoint::read);
    load("checkpoints", "message").check(|input| {
        let turn = u32::try_from(number(input, "turn")).unwrap();
        json!(Checkpoint::message(reason(input), turn, input["agent"].as_str()))
    });
    load("checkpoints", "place")
        .check(|input| json!(Checkpoint::place(u32::try_from(number(input, "number")).unwrap())));
}

#[test]
fn which_is_shown_and_how() {
    load("checkpoints", "first-choice").check(|input| {
        let trees = texts(input, "trees");
        let numbers = (1..=trees.len() as u32).rev();
        let all: Vec<_> = numbers.zip(&trees).map(|(at, tree)| one(at, tree, 0)).collect();
        json!(first_choice(&all, input["now"].as_str()).map(|it| &it.id))
    });
    let zone = TimeZone::get("Europe/Istanbul").unwrap();
    load("checkpoints", "label").check(|input| {
        let agent = input["agent"].as_str().map(str::to_owned);
        let found = Checkpoint { reason: reason(input), agent, ..one(4, "a", 0) };
        let now = Timestamp::from_second(1_798_000_000 + number(input, "after")).unwrap();
        json!(found.label(now, &zone))
    });
    load("checkpoints", "expired").check(|input| {
        let ages = input["ages"].as_array().unwrap();
        let numbers = (1..=ages.len() as u32).rev();
        let old = |(at, age): (u32, &Value)| one(at, "a", -age.as_i64().unwrap());
        let all: Vec<_> = numbers.zip(ages).map(old).collect();
        let limits = Limits {
            kept: usize::try_from(number(input, "keep")).unwrap(),
            age: Duration::from_secs(number(input, "age").unsigned_abs()),
            ..Limits::default()
        };
        let gone = limits.expired(&all, Timestamp::from_second(1_798_000_000).unwrap());
        json!(gone.iter().map(|it| it.number).collect::<Vec<_>>())
    });
}

#[test]
fn what_is_too_much() {
    let limits = Limits { files: 100, bytes: 1000, ..Limits::default() };
    load("checkpoints", "refusal").check(|input| {
        let bytes = number(input, "bytes").unsigned_abs();
        json!(limits.refusal(usize::try_from(number(input, "files")).unwrap(), bytes))
    });
    load("checkpoints", "size").check(|input| json!(size(number(input, "bytes").unsigned_abs())));
}
