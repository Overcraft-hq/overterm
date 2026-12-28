//! The page's pure parts against Swift's answers (`Tests/Answers/api/page-*`,
//! `APIRequestFormAnswerTests`).

use overterm_api::bru::{BruFile, Pair};
use serde_json::{Value, json};

use crate::form;

const PLAIN: &str = "meta {\n  name: Users\n  type: http\n  seq: 1\n}\n\nget {\n  url: {{baseUrl}}/users\n  body: none\n  auth: none\n}\n";
const PARAMS: &str = "meta {\n  name: Users\n  type: http\n  seq: 1\n}\n\nget {\n  url: {{baseUrl}}/users?limit=5\n  body: none\n  auth: none\n}\n\nparams:query {\n  limit: 5\n  ~debug: true\n}\n\nparams:path {\n  id: 7\n}\n\ndocs {\n  # Users\n}\n";

fn file(input: &Value) -> BruFile {
    let text = match overterm_answers::text(input, "file") {
        "plain" => PLAIN.to_owned(),
        "params" => PARAMS.to_owned(),
        _ => PLAIN.replace('\n', "\r\n"),
    };
    BruFile::parse(&text)
}

#[test]
fn a_url_typed_is_swifts() {
    overterm_answers::load("api", "page-set-url").check(|input| {
        let mut file = file(input);
        form::set_url(&mut file, overterm_answers::text(input, "url"));
        json!(file.text())
    });
}

#[test]
fn params_edited_are_swifts() {
    overterm_answers::load("api", "page-set-params").check(|input| {
        let mut file = file(input);
        let pairs = input["params"]
            .as_array()
            .expect("params")
            .iter()
            .map(|it| {
                let mut pair = Pair::new(it[0].as_str().unwrap(), it[1].as_str().unwrap());
                pair.enabled = it[2].as_bool().unwrap();
                pair
            })
            .collect();
        form::set_query_params(&mut file, pairs);
        json!(file.text())
    });
}
