//! `overterm_settings::section_reset` against Swift's `SettingsPageModel`
//! (`Tests/Answers/settings/section-reset*`, `SettingsSectionResetAnswerTests`).

use overterm_answers::{load, text};
use overterm_settings::schema::{Section, Spec};
use overterm_settings::section_reset::{kept, offered, question, resettable};
use serde_json::{Value, json};

fn section(input: &Value) -> Section {
    let id = text(input, "section");
    Section::ALL.into_iter().find(|it| it.id() == id).expect("a section")
}

fn pairs(input: &Value, key: &str) -> Vec<(String, String)> {
    let all = input[key].as_array().expect("a list");
    let pair =
        |it: &Value| (it[0].as_str().unwrap().to_owned(), it[1].as_str().unwrap().to_owned());
    all.iter().map(pair).collect()
}

#[test]
fn which_sections_offer_it() {
    load("settings", "section-reset-offered").check(|input| json!(offered(section(input))));
}

#[test]
fn what_it_takes_back_and_asks() {
    load("settings", "section-reset").check(|input| {
        let set: Vec<&str> =
            input["set"].as_array().expect("a list").iter().filter_map(Value::as_str).collect();
        let is_set = |key: &str| set.contains(&key);
        let section = section(input);
        let (reset, left) = (resettable(section, is_set), kept(section, is_set));
        let named = |all: &[&Spec]| all.iter().map(|it| (it.title, it.key)).collect::<Vec<_>>();
        let asked = question(section.title(), &named(&reset), &named(&left));
        let keys = |all: &[&Spec]| all.iter().map(|it| it.key).collect::<Vec<_>>();
        json!({"reset": keys(&reset), "kept": keys(&left), "title": asked.title, "detail": asked.detail})
    });
}

fn borrow(all: &[(String, String)]) -> Vec<(&str, &str)> {
    all.iter().map(|(title, key)| (title.as_str(), key.as_str())).collect()
}

#[test]
fn the_question() {
    load("settings", "section-reset-question").check(|input| {
        let (settings, left) = (pairs(input, "settings"), pairs(input, "kept"));
        let asked = question(text(input, "section"), &borrow(&settings), &borrow(&left));
        json!({"title": asked.title, "detail": asked.detail})
    });
}
