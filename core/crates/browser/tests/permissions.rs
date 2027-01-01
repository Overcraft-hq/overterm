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

#[test]
fn screen_sharing_is_asked_every_time_and_a_block_holds() {
    use Decision::*;
    let screen = |decision| permissions::outcome_of(&[(Kind::Screen, decision)], false);
    assert_eq!(screen(Allow), Outcome::Ask, "never granted by a decision");
    assert_eq!(screen(Ask), Outcome::Ask);
    assert_eq!(screen(Block), Outcome::Deny, "a denied one stays denied");
    assert_eq!(permissions::outcome_of(&[(Kind::Screen, Block)], true), Outcome::RefusedForAgent);
    for kind in [Kind::Notifications, Kind::Location, Kind::Camera] {
        assert_eq!(permissions::outcome_of(&[(kind, Allow)], false), Outcome::Grant, "{kind:?}");
        assert_eq!(permissions::outcome_of(&[(kind, Block)], false), Outcome::Deny, "{kind:?}");
        assert_eq!(
            permissions::outcome_of(&[(kind, Allow)], true),
            Outcome::RefusedForAgent,
            "agents' pages follow the same rule: refused"
        );
        assert!(kind.keeps_allow());
        assert_eq!(kind.decisions(), &Decision::ALL);
    }
    assert!(!Kind::Screen.keeps_allow());
    assert_eq!(Kind::Screen.decisions(), &[Ask, Block]);
}

#[test]
fn the_question_names_the_host_and_what_it_wants() {
    assert_eq!(
        permissions::question(&[Kind::Notifications], "ci.example"),
        "Allow “ci.example” to send notifications?"
    );
    assert_eq!(
        permissions::question(&[Kind::Location], "maps.example"),
        "Allow “maps.example” to use your location?"
    );
    assert_eq!(
        permissions::question(&[Kind::Camera, Kind::Microphone], ""),
        "Allow This page to use your camera and microphone?"
    );
    assert!(permissions::question(&[Kind::Screen], "meet.test").contains("share your screen"));
    assert_eq!(permissions::menu_title(Kind::Screen, Decision::Block), "Screen Sharing: Block");
}

#[test]
fn a_notice_is_capped() {
    let long = "x".repeat(5000);
    let notice = permissions::PageNotice::new("https://ci.example", &long, &long, &long);
    assert_eq!(notice.title.chars().count(), 200);
    assert_eq!(notice.body.chars().count(), 1000);
    assert_eq!(notice.tag.chars().count(), 100);
}

#[test]
fn the_shim_starts_with_the_profiles_states() {
    let mut book = Book::default();
    book.set(Decision::Allow, Kind::Notifications, "https://ci.example", "default");
    book.set(Decision::Block, Kind::Notifications, "http://127.0.0.1:8080", "default");
    let script = permissions::page_script(&book.notification_states("default"));
    assert!(
        script.contains(r#"{"http://127.0.0.1:8080":"denied","https://ci.example":"granted"}"#),
        "{script}"
    );
    assert!(script.contains(permissions::NOTIFY_HANDLER));
    assert!(script.contains("type: 'screen'"), "getDisplayMedia asks first");
    assert!(permissions::state_script(Decision::Ask).contains("('default')"));
}
