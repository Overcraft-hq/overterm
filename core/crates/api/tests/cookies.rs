//! The API client's cookies, against a session's `HTTPCookieStorage`
//! (`Tests/Answers/api/cookies`, `APICookieAnswerTests`).

use overterm_answers::{load, texts};
use overterm_api::cookies::Jar;
use serde_json::{Value, json};

#[test]
fn cookies_kept_and_sent() {
    let now = 1_800_000_000.0;
    load("api", "cookies").check(|input| {
        let mut jar = Jar::default();
        for response in input["responses"].as_array().expect("responses") {
            let address = response[0].as_str().unwrap_or_default();
            for line in response[1].as_array().expect("lines") {
                jar.take(address, line.as_str().unwrap_or_default(), now);
            }
        }
        let sent: Vec<Value> =
            texts(input, "asked").iter().map(|it| json!(jar.header(it, now))).collect();
        json!({ "sent": sent, "kept": jar.cookies(now).len() })
    });
}
