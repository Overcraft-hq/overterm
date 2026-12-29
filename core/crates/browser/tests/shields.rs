//! Where Shields apply, against what Swift answered (`Tests/Answers/browser`,
//! `BrowserShieldsAnswerTests`).

use overterm_answers::{load, texts};
use overterm_browser::shields;
use overterm_browser::url::Url;
use serde_json::json;

#[test]
fn applies() {
    load("browser", "shields-applies").check(|input| {
        let url = Url::parse(input["url"].as_str().unwrap());
        let applies = shields::applies(
            url.as_ref(),
            input["enabled"].as_bool().unwrap(),
            &texts(input, "off"),
            &texts(input, "agents"),
        );
        json!({"applies": applies, "site": shields::site_of(url.as_ref())})
    });
}

#[test]
fn toggling() {
    load("browser", "shields-toggling").check(|input| {
        let list = texts(input, "list");
        json!(shields::toggling(
            input["site"].as_str().unwrap(),
            &list,
            input["off"].as_bool().unwrap()
        ))
    });
}
