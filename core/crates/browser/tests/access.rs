//! Whether agents can see a page, and a saved session's pages made locked
//! pages, against what Swift answered (`Tests/Answers/browser`,
//! `BrowserAccessAnswerTests`).

use overterm_answers::{load, text};
use overterm_browser::access::{self, NewPage, Origin, PageMark, PageSession};
use serde_json::{Map, Value, json};

#[test]
fn new_pages_and_words() {
    load("browser", "access").check(|input| {
        if let Value::String(name) = input {
            return json!(match name.as_str() {
                "askTitle" => access::ASK_TITLE,
                "pagesChanged" => access::PAGES_CHANGED,
                _ => access::LOCKED_AT_ASK,
            });
        }
        if let Some(name) = input.get("label") {
            return json!(NewPage::from_name(name.as_str().unwrap()).unwrap().label());
        }
        if let Some(locked) = input.get("chipTip") {
            return json!(access::chip_tip(locked.as_bool().unwrap()));
        }
        if let Some(locked) = input.get("toggleTitle") {
            let agent = input["tabHasAgent"].as_bool().unwrap();
            return json!(access::toggle_title(locked.as_bool().unwrap(), agent));
        }
        if let Some(asker) = input.get("askDetail") {
            return json!(access::ask_detail(asker.as_str().unwrap()));
        }
        let origin = match text(input, "origin") {
            "tab" => Origin::Tab,
            "full" => Origin::Full,
            _ => Origin::Agent,
        };
        json!(access::start(NewPage::from_name(text(input, "setting")).unwrap(), origin).name())
    });
}

fn mark_from(value: &Value) -> PageMark {
    PageMark {
        title: value.get("title").and_then(Value::as_str).map(str::to_owned),
        pinned: value.get("pinned").and_then(Value::as_bool),
        suspended: value.get("suspended").and_then(Value::as_bool),
        profile: value.get("profile").and_then(Value::as_str).map(str::to_owned),
    }
}

fn mark_json(mark: &PageMark) -> Value {
    let mut out = Map::new();
    if let Some(title) = &mark.title {
        out.insert("title".into(), json!(title));
    }
    if let Some(pinned) = mark.pinned {
        out.insert("pinned".into(), json!(pinned));
    }
    if let Some(suspended) = mark.suspended {
        out.insert("suspended".into(), json!(suspended));
    }
    if let Some(profile) = &mark.profile {
        out.insert("profile".into(), json!(profile));
    }
    Value::Object(out)
}

fn session_from(value: &Value) -> Option<PageSession> {
    let object = value.as_object()?;
    Some(PageSession {
        pages: object["pages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|it| it.as_str().unwrap().to_owned())
            .collect(),
        active: object["active"].as_i64().unwrap(),
        open: object["open"].as_bool().unwrap(),
        marks: object["marks"].as_array().map(|it| it.iter().map(mark_from).collect()),
    })
}

fn session_json(session: Option<&PageSession>) -> Value {
    match session {
        None => Value::Null,
        Some(it) => json!({
            "pages": it.pages, "active": it.active, "open": it.open,
            "marks": it.marks.as_ref().map(|marks| marks.iter().map(mark_json).collect::<Vec<_>>()),
        }),
    }
}

#[test]
fn session_migration() {
    load("browser", "migrate").check(|input| {
        let page = session_from(&input["browserPage"]);
        let kept = session_from(&input["kept"]);
        let (locked, full_size) = access::migrate(page.as_ref(), kept.as_ref());
        json!({"locked": session_json(locked.as_ref()), "fullSize": full_size})
    });
}
