//! What the agents' tools say of dialogs, cookies and stored values, and
//! what `browser_evaluate` masks, against what Swift answered
//! (`Tests/Answers/browser`, `BrowserAgentDataAnswerTests`).

use overterm_answers::load;
use overterm_browser::agent_data::{
    self, Confirmation, Cookie, Dialog, DialogKind, Storage, StorageItem, StorageKind,
};
use overterm_browser::url::Url;
use serde_json::{Value, json};

fn text<'a>(input: &'a Value, name: &str) -> &'a str {
    input[name].as_str().unwrap_or_default()
}

#[test]
fn dialogs() {
    load("browser", "agent-dialog").check(|input| {
        let kind = match text(input, "kind") {
            "alert" => DialogKind::Alert,
            "confirm" => DialogKind::Confirm,
            "prompt" => DialogKind::Prompt,
            _ => DialogKind::PersonOnly,
        };
        let dialog = Dialog::new(
            kind,
            text(input, "message"),
            input["default"].as_str(),
            text(input, "host"),
        );
        json!({"described": dialog.described(), "blocking": dialog.blocking()})
    });
}

fn cookie(input: &Value) -> Cookie {
    Cookie {
        name: input["name"].as_str().unwrap_or("c").to_owned(),
        domain: text(input, "domain").to_owned(),
        path: text(input, "path").to_owned(),
        secure: input["secure"].as_bool().unwrap_or(false),
        http_only: input["httpOnly"].as_bool().unwrap_or(false),
        same_site: input["sameSite"].as_str().map(ToOwned::to_owned),
        expires: input["expires"].as_f64(),
    }
}

#[test]
fn cookie_applies() {
    load("browser", "agent-cookie-applies").check(|input| {
        let url = Url::parse(text(input, "url")).unwrap();
        json!(agent_data::cookie_applies(&cookie(input), &url))
    });
}

#[test]
fn cookies_text() {
    load("browser", "agent-cookies-text").check(|input| {
        let cookies: Vec<Cookie> =
            input["cookies"].as_array().unwrap().iter().map(cookie).collect();
        json!(agent_data::cookies_text(
            &cookies,
            text(input, "page"),
            input["now"].as_f64().unwrap()
        ))
    });
}

#[test]
fn storage_values() {
    load("browser", "agent-storage-value").check(|input| {
        let (key, value) = (text(input, "key"), text(input, "value"));
        json!({"shown": agent_data::shown_value(key, value), "secret": agent_data::is_secret_key(key)})
    });
}

#[test]
fn storage_text() {
    let item = |key: &str, value: Option<&str>, length| StorageItem {
        key: key.into(),
        value: value.map(Into::into),
        length,
    };
    let local = Storage {
        kind: StorageKind::Local,
        items: vec![
            item("theme", Some("dark"), 4),
            item("token", Some("abcdef123456"), 12),
            item("cart", None, 7),
        ],
        count: 205,
        error: None,
    };
    let session = Storage {
        kind: StorageKind::Session,
        items: vec![],
        count: 0,
        error: Some("SecurityError: The operation is insecure.".into()),
    };
    load("browser", "agent-storage-text").check(|input| {
        json!(agent_data::storage_text(
            &[local.clone(), session.clone()],
            "http://localhost:3000",
            input["values"].as_bool().unwrap(),
            input["key"].as_str(),
        ))
    });
}

fn said(question: Confirmation) -> Value {
    json!({
        "title": question.title, "scope": question.scope, "production": question.production,
        "detail": question.detail, "button": question.button, "cancel": question.cancel,
        "destroys": question.destroys,
    })
}

#[test]
fn storage_questions() {
    let origin = "http://localhost:3000";
    load("browser", "agent-storage-questions").check(|input| {
        if let Some(doing) = input["read"].as_str() {
            let production = input["production"].as_bool().unwrap();
            return said(agent_data::read_question(origin, doing, production));
        }
        if let Some(origin) = input["declined"].as_str() {
            return json!(agent_data::storage_declined(origin));
        }
        let kind = StorageKind::from_word(text(input, "kind")).unwrap();
        said(agent_data::write_question(
            origin,
            kind,
            text(input, "key"),
            input["value"].as_str(),
            input["production"].as_bool().unwrap(),
        ))
    });
}

#[test]
fn touches_storage() {
    load("browser", "agent-touches-storage")
        .check(|input| json!(agent_data::touches_storage(input.as_str().unwrap())));
}

#[test]
fn masking() {
    load("browser", "agent-masking").check(|input| {
        let values: Vec<String> = input["values"]
            .as_array()
            .unwrap()
            .iter()
            .map(|it| it.as_str().unwrap().to_owned())
            .collect();
        let (out, count) = agent_data::masking(text(input, "text"), &values);
        json!({"text": out, "count": count, "note": agent_data::masked_note(count)})
    });
}

#[test]
fn origins() {
    load("browser", "agent-origin")
        .check(|input| json!(agent_data::origin(Url::parse(input.as_str().unwrap()).as_ref())));
}
