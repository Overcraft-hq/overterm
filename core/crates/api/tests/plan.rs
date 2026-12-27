//! Variables and a request made into what goes out, against Swift's
//! `APIVariables` and `APIRequestPlan` (`Tests/Answers/api`, `APIPlanAnswerTests`).

use overterm_answers::{load, text, texts};
use overterm_api::bru::{BruFile, Pair};
use overterm_api::plan::{self, Context, MultipartPart};
use overterm_api::url;
use overterm_api::variables::{Layer, Variables};
use serde_json::{Value, json};

fn layer(value: &Value) -> Layer {
    value
        .as_object()
        .map(|it| {
            it.iter().map(|(k, v)| (k.clone(), v.as_str().unwrap_or_default().to_owned())).collect()
        })
        .unwrap_or_default()
}

fn variables(layers: &Value) -> Variables {
    Variables {
        collection: layer(&layers["collection"]),
        environment: layer(&layers["environment"]),
        folders: layers["folders"]
            .as_array()
            .map(|it| it.iter().map(layer).collect())
            .unwrap_or_default(),
        request: layer(&layers["request"]),
        runtime: layer(&layers["runtime"]),
        process_env: layer(&layers["processEnv"]),
    }
}

#[test]
fn variables_filled_in() {
    load("api", "variables").check(|input| {
        let vars = variables(&input["layers"]);
        let text = text(input, "text");
        let filled =
            if text.contains("{{$guid}}") { "dynamic".to_owned() } else { vars.interpolate(text) };
        json!({"filled": filled, "unresolved": vars.unresolved(text)})
    });
}

#[test]
fn pairs_as_a_map() {
    load("api", "variables-map").check(|input| {
        let pairs: Vec<Pair> = input
            .as_array()
            .expect("pairs")
            .iter()
            .map(|it| Pair {
                enabled: it[2].as_bool().expect("enabled"),
                ..Pair::new(it[0].as_str().expect("key"), it[1].as_str().expect("value"))
            })
            .collect();
        json!(Variables::map(&pairs))
    });
}

#[test]
fn pieces() {
    load("api", "plan-pieces").check(|input| match text(input, "piece") {
        "pathParam" => json!(plan::replace_path_param(
            text(input, "name"),
            text(input, "value"),
            text(input, "address")
        )),
        "makeURL" => {
            json!(url::make(text(input, "address"), input["encode"].as_bool().expect("encode")))
        }
        "formEncode" => json!(url::form_encode(text(input, "text"))),
        "fileValue" => {
            let value = text(input, "value");
            let (rest, kind) = plan::split_content_type(value);
            json!({"filePath": plan::file_path(value), "value": rest, "contentType": kind})
        }
        "multipart" => {
            let parts = [
                MultipartPart { name: "a".into(), value: Some("1".into()), ..Default::default() },
                MultipartPart {
                    name: "q\"uote".into(),
                    value: Some("two\nlines".into()),
                    content_type: Some("text/plain".into()),
                    ..Default::default()
                },
                MultipartPart { name: "empty".into(), ..Default::default() },
            ];
            json!(
                String::from_utf8(plan::multipart_body(&parts, text(input, "boundary")))
                    .expect("text")
            )
        }
        other => panic!("no piece {other}"),
    });
}

#[test]
fn requests_made() {
    load("api", "plan").check(|input| {
        let files = texts(input, "files");
        let file = BruFile::parse(text(input, "text"));
        let context = Context {
            collection_file: files.first().map(|it| BruFile::parse(it)),
            folder_files: files.iter().skip(1).map(|it| BruFile::parse(it)).collect(),
            variables: variables(&input["layers"]),
            removed_headers: texts(input, "removedHeaders").into_iter().collect(),
            signed_at: jiff::Timestamp::from_second(1_700_000_000).ok(),
            ..Context::default()
        };
        let mut answer = json!({
            "url": plan::url(&file, &context),
            "unresolved": plan::unresolved(&file, &context),
            "effectiveAuth": plan::effective_auth(&file, &context).1.raw(),
        });
        let graphql = file.body_mode() == overterm_api::request::BodyMode::Graphql;
        match plan::make(&file, &context, "B") {
            Ok(made) => {
                let body = made.body.as_ref().map(|body| {
                    let text = String::from_utf8(body.clone()).expect("text");
                    if graphql { serde_json::from_str(&text).expect("json") } else { json!(text) }
                });
                answer["plan"] = json!({
                    "method": made.method, "url": made.url, "headers": made.headers.iter().map(|(n, v)| json!([n, v])).collect::<Vec<_>>(),
                    "body": body, "unresolved": made.unresolved, "curl": if graphql { "graphql".to_owned() } else { made.curl() },
                });
            }
            Err(problem) => answer["problem"] = json!(problem.to_string()),
        }
        answer
    });
}
