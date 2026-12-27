//! A response read as Swift's `HTTPResponse` reads it (`Tests/Answers/http`).

use overterm_answers::{load, text};
use overterm_net::Response;
use serde_json::json;

#[test]
fn a_header_by_its_name() {
    load("http", "header").check(|input| {
        let headers = input["headers"]
            .as_array()
            .expect("headers")
            .iter()
            .map(|pair| {
                (
                    pair[0].as_str().expect("a name").to_owned(),
                    pair[1].as_str().expect("a value").to_owned(),
                )
            })
            .collect();
        let response = Response { status: 200, headers, body: Vec::new() };
        json!(response.header(text(input, "name")))
    });
}

#[test]
fn an_errors_message() {
    let answers = load("http", "error-message");
    answers.check(|input| {
        let status = input["status"].as_u64().expect("a status") as u16;
        json!(
            Response { status, headers: Vec::new(), body: text(input, "body").as_bytes().to_vec() }
                .error_message()
        )
    });
    answers.survives("body", 256, |body| {
        Response { status: 500, headers: Vec::new(), body: body.as_bytes().to_vec() }
            .error_message()
    });
}
