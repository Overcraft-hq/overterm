//! A mock server's routes and answers, against Swift's `APIMock`
//! (`Tests/Answers/api`, `APIMockAnswerTests`).

use overterm_answers::{load, text, texts};
use overterm_api::bru::Pair;
use overterm_api::import::parse_document;
use overterm_api::mock::{self, Example, Hints, Request, Route, Segment};
use serde_json::{Value, json};

fn hex(data: &[u8]) -> String {
    data.iter().map(|it| format!("{it:02x}")).collect()
}

fn pairs(pairs: &[Pair]) -> Value {
    pairs.iter().map(|it| json!([it.key, it.value, it.enabled])).collect()
}

fn example(it: &Example) -> Value {
    json!({
        "name": it.name, "status": it.status, "headers": it.headers.iter().map(|(n, v)| json!([n, v])).collect::<Vec<_>>(),
        "body": hex(&it.body), "source": it.source.raw(),
        "hints": [it.hints.match_query, it.hints.match_headers, it.hints.match_body, it.hints.delay],
        "query": pairs(&it.query), "requestHeaders": pairs(&it.request_headers), "requestBody": it.request_body,
    })
}

fn route(it: &Route) -> Value {
    json!({
        "method": it.method, "path": it.path, "name": it.name, "file": it.file, "title": it.title(),
        "segments": it.segments.iter().map(|segment| match segment {
            Segment::Literal(text) => json!(text),
            Segment::Wildcard => json!({ "wildcard": true }),
        }).collect::<Vec<_>>(),
        "examples": it.examples.iter().map(example).collect::<Vec<_>>(),
    })
}

#[test]
fn routes() {
    load("api", "mock-routes").check(|input| {
        if let Some(document) = input["openAPI"].as_str() {
            let document = parse_document(document).expect("a document");
            return json!(mock::routes_of_openapi(&document).iter().map(route).collect::<Vec<_>>());
        }
        Route::of_file(text(input, "text"), text(input, "name"), text(input, "relative"))
            .map_or(Value::Null, |it| route(&it))
    });
}

fn all_routes() -> Vec<Route> {
    let answers = load("api", "mock-routes");
    let mut routes: Vec<Route> = answers
        .cases()
        .iter()
        .filter(|case| case.input.get("text").is_some())
        .filter_map(|case| {
            Route::of_file(
                text(&case.input, "text"),
                text(&case.input, "name"),
                text(&case.input, "relative"),
            )
        })
        .collect();
    let first = answers
        .cases()
        .iter()
        .find(|case| case.input.get("openAPI").is_some())
        .expect("a document");
    routes.extend(mock::routes_of_openapi(
        &parse_document(text(&first.input, "openAPI")).expect("a document"),
    ));
    routes
}

#[test]
fn answers() {
    let routes = all_routes();
    load("api", "mock-answer").check(|input| {
        if let Some(url) = input["pathOf"].as_str() {
            return json!(mock::path_of(url));
        }
        if let Some(description) = input["hints"].as_str() {
            let hints = Hints::parse(description);
            return json!([hints.match_query, hints.match_headers, hints.match_body, hints.delay]);
        }
        if let Some(kind) = input["contentType"].as_str() {
            return json!(mock::content_type(Some(kind)));
        }
        if input.get("distance").is_some() {
            let words = texts(input, "distance");
            let chars = |it: &str| it.chars().collect::<Vec<_>>();
            return json!(mock::edit_distance(&chars(&words[0]), &chars(&words[1])));
        }
        let headers = input["headers"]
            .as_array()
            .map(|items| {
                items.iter().map(|it| (it[0].as_str().unwrap_or_default().to_owned(), it[1].as_str().unwrap_or_default().to_owned())).collect()
            })
            .unwrap_or_default();
        let request = Request::new(text(input, "method"), text(input, "target"), headers, text(input, "body").as_bytes().to_vec());
        let answer = mock::answer(&request, &routes);
        json!({
            "status": answer.status, "headers": answer.headers.iter().map(|(n, v)| json!([n, v])).collect::<Vec<_>>(),
            "body": String::from_utf8_lossy(&answer.body), "delay": answer.delay, "route": answer.route, "example": answer.example,
            "reason": answer.reason, "query": request.query().iter().map(|(n, v)| json!([n, v])).collect::<Vec<_>>(),
            "path": request.path(),
        })
    });
}
