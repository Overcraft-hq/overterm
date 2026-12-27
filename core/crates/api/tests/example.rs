//! A request's saved response examples, against Swift's `BruExample`
//! (`Tests/Answers/api`, `APIExampleAnswerTests`).

use overterm_answers::{load, text};
use overterm_api::bru::{BruFile, Pair};
use overterm_api::example::{Example, RequestBody, quote_key};
use serde_json::{Value, json};

fn pairs(pairs: &[Pair]) -> Value {
    pairs.iter().map(|it| json!([it.key, it.value, it.enabled])).collect()
}

fn model(it: &Example) -> Value {
    json!({
        "name": it.name, "description": it.description, "url": it.url, "method": it.method, "mode": it.mode,
        "queryParams": pairs(&it.query_params), "pathParams": pairs(&it.path_params), "requestHeaders": pairs(&it.request_headers),
        "requestBody": it.request_body.as_ref().map(|body| json!([body.block, body.text])), "status": it.status,
        "statusText": it.status_text, "responseHeaders": pairs(&it.response_headers), "bodyType": it.body_type, "body": it.body,
    })
}

fn read_pairs(value: &Value) -> Vec<Pair> {
    value
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|it| {
                    let mut pair = Pair::new(
                        it[0].as_str().unwrap_or_default(),
                        it[1].as_str().unwrap_or_default(),
                    );
                    pair.enabled = it[2].as_bool().unwrap_or(true);
                    pair
                })
                .collect()
        })
        .unwrap_or_default()
}

fn built(input: &Value) -> Example {
    let string = |key: &str| input[key].as_str().map(str::to_owned);
    Example {
        name: string("name").unwrap_or_default(),
        description: string("description").unwrap_or_default(),
        url: string("url").unwrap_or_default(),
        method: string("method").unwrap_or_else(|| "get".into()),
        mode: string("mode"),
        query_params: read_pairs(&input["queryParams"]),
        path_params: read_pairs(&input["pathParams"]),
        request_headers: read_pairs(&input["requestHeaders"]),
        request_body: input["requestBody"].as_array().map(|it| RequestBody {
            block: it[0].as_str().unwrap_or_default().into(),
            text: it[1].as_str().unwrap_or_default().into(),
        }),
        status: input["status"].as_i64(),
        status_text: string("statusText"),
        response_headers: read_pairs(&input["responseHeaders"]),
        body_type: string("bodyType"),
        body: string("body"),
    }
}

#[test]
fn examples_read() {
    load("api", "example-read").check(|input| {
        json!(BruFile::parse(text(input, "text")).examples().iter().map(model).collect::<Vec<_>>())
    });
}

#[test]
fn examples_written_and_added() {
    let files = load("api", "example-read");
    let request = text(&files.cases()[0].input, "text").to_owned();
    let bare = text(&files.cases().last().expect("a file").input, "text").to_owned();
    load("api", "example-write").check(|input| {
        if let Some(key) = input["quoteKey"].as_str() {
            return json!(quote_key(key));
        }
        let example = built(&input["example"]);
        let mut file = BruFile::parse(&request);
        file.add_example(&example);
        let mut empty = BruFile::parse(&bare);
        empty.add_example(&example);
        json!({
            "text": example.text(), "readBack": model(&Example::parse(&example.text())), "added": file.text(),
            "addedToBare": empty.text(),
        })
    });
}
