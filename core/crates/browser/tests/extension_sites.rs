//! The sites a web extension asks for, against what Swift answered
//! (`Tests/Answers/browser`, `BrowserExtensionSitesAnswerTests`).

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use overterm_answers::{load, text, texts};
use overterm_browser::extension_sites::{self, Choice, Grant, Sites};
use overterm_browser::url::Url;
use serde_json::{Value, json};

fn now() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_800_000_000)
}

#[test]
fn patterns() {
    let patterns = [
        "<all_urls>",
        "*://*/*",
        "https://*/*",
        "http://example.test/*",
        "*://example.test/*",
        "*://*.example.test/*",
        "https://example.test/a/*",
        "*://example.test:443/*",
        "https://*.example.test/path*",
        "*://example.test",
        "file:///*",
        "ws://*/*",
        "example.test",
        "*://[::1]/*",
        "*://example.test/*x=1",
        "https://example.test/Docs",
        "*://*/*.html",
    ];
    load("browser", "extension-patterns").check(|input| {
        let url = Url::parse(input.as_str().unwrap()).unwrap();
        let matching: Vec<&str> =
            patterns.into_iter().filter(|it| extension_sites::matches(it, &url)).collect();
        json!({
            "matches": matching, "pattern": extension_sites::pattern_for(&url),
            "site": extension_sites::site_of(&url),
        })
    });
}

fn record(name: &str) -> Sites {
    let at = |seconds: i64| {
        Some(
            now().checked_add(Duration::from_secs(seconds.max(0) as u64)).unwrap()
                - Duration::from_secs((-seconds).max(0) as u64),
        )
    };
    let grant = |pattern: &str, until| Grant { pattern: pattern.to_owned(), until };
    let denied = |names: &[&str]| names.iter().map(|it| (*it).to_owned()).collect();
    match name {
        "none" => Sites::default(),
        "granted" => Sites {
            grants: vec![grant("*://example.test/*", None), grant("*://old.test/*", at(-1))],
            denied: denied(&["evil.test"]),
        },
        "day" => Sites {
            grants: vec![grant("*://example.test/*", at(3600))],
            denied: denied(&["a.example.test", "example.test"]),
        },
        _ => Sites { grants: vec![grant("<all_urls>", at(0))], denied: Vec::new() },
    }
}

fn sites_json(sites: &Sites) -> Value {
    let grants: Vec<Value> = sites
        .grants
        .iter()
        .map(|it| {
            let until = it.until.map(|until| until.duration_since(UNIX_EPOCH).unwrap().as_secs());
            json!({"pattern": it.pattern, "until": until})
        })
        .collect();
    json!({"grants": grants, "denied": sites.denied})
}

#[test]
fn access_and_answers() {
    load("browser", "extension-access").check(|input| {
        let sites = record(text(input, "record"));
        if input.get("pruned").is_some() {
            return sites_json(&extension_sites::pruned(&sites, now()));
        }
        let url = Url::parse(text(input, "url")).unwrap();
        if let Some(choice) = input.get("choice") {
            let choice = Choice::ALL.into_iter().find(|it| it.name() == choice).unwrap();
            return sites_json(&extension_sites::answering(&sites, choice, &url, now()));
        }
        json!(extension_sites::access(&sites, &texts(input, "requested"), &url, now()).name())
    });
}
