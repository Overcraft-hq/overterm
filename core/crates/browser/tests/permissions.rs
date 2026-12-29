//! What a site may use and what a page's request gets, against what Swift
//! answered (`Tests/Answers/browser`, `BrowserSitePermissionsAnswerTests`).

use overterm_answers::load;
use overterm_browser::permissions::{self, Book, Decision, Kind, Outcome};
use overterm_browser::url::Url;
use serde_json::{Value, json};

#[test]
fn outcomes() {
    load("browser", "permission-outcome").check(|input| {
        let decisions: Vec<Decision> = input["decisions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|it| Decision::from_name(it.as_str().unwrap()).unwrap())
            .collect();
        let said = match permissions::outcome(&decisions, input["driving"].as_bool().unwrap()) {
            Outcome::Grant => "grant",
            Outcome::Deny => "deny",
            Outcome::Ask => "ask",
            Outcome::RefusedForAgent => "refusedForAgent",
        };
        json!(said)
    });
}

#[test]
fn sites() {
    load("browser", "permission-site")
        .check(|input| json!(permissions::site_of(Url::parse(input.as_str().unwrap()).as_ref())));
}

#[test]
fn refusals() {
    load("browser", "permission-refusal").check(|input| {
        let kind = Kind::from_name(input.as_str().unwrap()).unwrap();
        json!({"refusal": permissions::agent_refusal(kind, "https://meet.test"), "title": kind.title(), "noun": kind.noun()})
    });
}

#[test]
fn book() {
    let book = std::cell::RefCell::new(Book::default());
    load("browser", "permission-book").check(|input| {
        let step: Vec<&str> =
            input["do"].as_array().unwrap().iter().map(|it| it.as_str().unwrap()).collect();
        let mut book = book.borrow_mut();
        if step[0] == "set" {
            let decision = Decision::from_name(step[1]).unwrap();
            book.set(decision, Kind::from_name(step[2]).unwrap(), step[3], step[4]);
        } else {
            book.forget(step[1], step[2]);
        }
        let entries = |profile: &str| -> Value {
            let all = book.entries(profile).iter();
            json!(
                all.map(|it| [it.site.as_str(), it.kind.name(), it.decision.name()])
                    .collect::<Vec<_>>()
            )
        };
        json!({
            "default": entries("default"), "work": entries("work"),
            "camera a": book.decision(Kind::Camera, "https://a.test", "default").name(),
        })
    });
}

#[test]
fn kept_file() {
    let book = std::cell::RefCell::new(Book::default());
    load("browser", "permission-file").check(|input| {
        let step: Vec<&str> =
            input["do"].as_array().unwrap().iter().map(|it| it.as_str().unwrap()).collect();
        let mut book = book.borrow_mut();
        if step[0] == "set" {
            let decision = Decision::from_name(step[1]).unwrap();
            book.set(decision, Kind::from_name(step[2]).unwrap(), step[3], step[4]);
        } else {
            book.forget_profile(step[1]);
        }
        let file: Value = serde_json::from_str(&book.to_json()).unwrap();
        // Read back, it is the same book.
        assert_eq!(Book::from_json(&book.to_json()).as_ref(), Some(&*book));
        let sites: Vec<Value> = book
            .sites("default")
            .into_iter()
            .map(|(site, entries)| {
                json!([site, entries.iter().map(|it| it.kind.name()).collect::<Vec<_>>()])
            })
            .collect();
        json!({
            "file": file,
            "sites": sites,
            "notifications": book.notification_states("default"),
            "screenBlocked": book.screen_blocked("default"),
            "titles": Decision::ALL.map(Decision::title),
        })
    });
}
