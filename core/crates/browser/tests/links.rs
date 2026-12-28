//! Which links open here, what was typed as a URL and where a link goes
//! among the pages, against what Swift answered (`Tests/Answers/browser`,
//! `BrowserLinksAnswerTests`).

use overterm_answers::{load, text};
use overterm_browser::links::{self, Placement, Policy, SearchEngine};
use overterm_browser::url::Url;
use serde_json::{Map, Value, json};

#[test]
fn which_links_open_inside() {
    load("browser", "links").check(|input| {
        let Some(url) = Url::parse(input.as_str().unwrap()) else { return Value::Null };
        let mut answer = Map::new();
        answer.insert("isLocal".into(), json!(links::is_local(&url)));
        for policy in Policy::ALL {
            answer.insert(policy.name().into(), json!(links::opens_inside(&url, policy)));
        }
        Value::Object(answer)
    });
}

#[test]
fn typed_addresses() {
    load("browser", "typed-url").check(|input| {
        let engine =
            input.get("engine").map(|it| SearchEngine::from_name(it.as_str().unwrap()).unwrap());
        if let Some(name) = input.get("label") {
            return json!(SearchEngine::from_name(name.as_str().unwrap()).unwrap().label());
        }
        if let Some(query) = input.get("search") {
            return json!(
                engine.unwrap().url_for(query.as_str().unwrap()).map(|it| it.as_str().to_owned())
            );
        }
        let url = links::url_from_typed(text(input, "typed"), engine.unwrap_or_default());
        json!(url.map(|it| it.as_str().to_owned()))
    });
}

#[test]
fn placement() {
    load("browser", "placement").check(|input| {
        let pages: Vec<Option<Url>> = input["pages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|it| it.as_str().and_then(Url::parse))
            .collect();
        let link = Url::parse(text(input, "link")).unwrap();
        match links::placement(&link, &pages, input["active"].as_i64().unwrap()) {
            Placement::Load(index) => json!({"load": index}),
            Placement::Show(index) => json!({"show": index}),
            Placement::New => json!("new"),
        }
    });
}
