use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use overterm_bridge::{Reply, Request, Trial};
use serde_json::json;

use super::*;

mod computer;
mod git;
mod task;

/// An app that has one pane.
#[derive(Default)]
struct App {
    shows: AtomicBool,
    said: Mutex<Vec<Option<String>>>,
}

impl Host for App {
    fn shows_lines(&self) -> bool {
        self.shows.load(Ordering::SeqCst)
    }

    fn says(&self, pane: &str, line: Option<Line>) -> bool {
        self.said.lock().unwrap().push(line.map(|it| it.text));
        pane == "trial"
    }
}

fn app(shows: bool) -> Arc<App> {
    Arc::new(App { shows: AtomicBool::new(shows), ..App::default() })
}

fn trial(app: &Arc<App>, person: impl Fn(&Request) -> Reply + Send + Sync + 'static) -> Trial {
    Trial::new(vec![feature(app.clone(), || true)], person).unwrap()
}

/// Swift's names, words and arguments.
#[test]
fn both_tools_are_the_ones_that_swift_has() {
    let feature = feature(app(true), || true);
    let swift = overterm_answers::load("bridge", "tools");
    for tool in feature.tools() {
        let own = tool.described();
        let theirs = swift.cases().iter().find(|case| case.answer["name"] == own["name"]);
        assert_eq!(theirs.map(|it| &it.answer), Some(&own));
    }
    assert_eq!(feature.tools().len(), 2);
}

#[test]
fn a_status_is_a_line_until_it_is_cleared() {
    let app = app(true);
    let trial = trial(&app, |_| panic!("nobody is asked about a line"));
    let sets = |text: &str| trial.call("set_status", json!({"text": text}));
    assert_eq!(sets("Running\nthe  tests"), Ok("Status set: “Running the tests”.".into()));
    assert_eq!(sets("  "), Ok("Status cleared.".into()));
    assert!(trial.call("set_status", json!({})).unwrap_err().contains("needs “text”"));
    assert_eq!(*app.said.lock().unwrap(), [Some("Running the tests".to_owned()), None]);
}

/// It would tell the agent that the person sees it.
#[test]
fn no_status_where_nobody_sees_it() {
    let app = app(false);
    let trial = trial(&app, |_| Reply::No);
    assert_eq!(trial.call("set_status", json!({"text": "a"})), Err(UNSEEN.into()));
    assert!(app.said.lock().unwrap().is_empty());
}

const QUESTION: &str = "Which database may I use?";

fn asks(person: impl Fn(&Request) -> Reply + Send + Sync + 'static) -> Result<String, String> {
    let choices = json!(["Staging", "Local", "None"]);
    trial(&app(false), person).call("ask_user", json!({"question": QUESTION, "choices": choices}))
}

#[test]
fn a_question_comes_back_with_the_button_that_was_pressed() {
    let chosen = |reply: Reply| asks(move |_| reply.clone());
    let said = |choice: &str| Ok(format!("The person chose: “{choice}”."));
    assert_eq!(chosen(Reply::Yes(String::new())), said("Staging"));
    assert_eq!(chosen(Reply::Choice(0)), said("Local"));
    assert_eq!(chosen(Reply::Choice(1)), said("None"));
    assert_eq!(chosen(Reply::No), Ok(DISMISSED.into()), "an answer, and no failure");
}

/// Nobody takes an agent's words for the app's.
#[test]
fn whose_words_they_are_is_said() {
    let answer = asks(|request| {
        let question = &request.question;
        assert_eq!(question.kind, Kind::Question);
        assert!(!question.title.contains("database") && question.detail.is_empty());
        assert_eq!(question.words.as_deref(), Some(QUESTION));
        assert_eq!((question.button.as_str(), question.cancel.as_str()), ("Staging", "Not Now"));
        assert_eq!(question.choices, ["Local", "None"]);
        Reply::Choice(1)
    });
    assert!(answer.is_ok());
}

#[test]
fn what_is_no_question_is_asked_of_nobody() {
    let trial = trial(&app(false), |_| panic!("it isn't one"));
    for arguments in [
        json!({"question": "", "choices": ["a", "b"]}),
        json!({"question": "Which?", "choices": ["a"]}),
        json!({"question": "Which?", "choices": ["a", "A"]}),
        json!({"question": "Which?", "choices": ["a", "Not Now"]}),
        json!({"question": "Which?"}),
    ] {
        assert!(trial.call("ask_user", arguments.clone()).is_err(), "{arguments}");
    }
}
