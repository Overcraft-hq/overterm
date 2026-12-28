//! A WebSocket request as it is opened, against Swift's `WebSocketPlan`
//! (`Tests/Answers/api/websocket-plan`, `APIWebSocketAnswerTests`).

use overterm_answers::{load, text};
use overterm_api::bru::BruFile;
use overterm_api::plan::Context;
use overterm_api::variables::Variables;
use overterm_api::websocket::WebSocketPlan;
use serde_json::{Value, json};

#[test]
fn websockets_as_they_are_opened() {
    let environment =
        [("host", "chat.test:8080"), ("room", "main room"), ("who", "Ada"), ("token", "t0k")];
    let context = Context {
        variables: Variables {
            environment: environment
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
            ..Variables::default()
        },
        ..Context::default()
    };
    load("api", "websocket-plan").check(|input| match WebSocketPlan::make(&BruFile::parse(text(input, "text")), &context) {
        Ok(plan) => json!({
            "url": plan.url, "headers": plan.headers.iter().map(|(n, v)| json!([n, v])).collect::<Vec<_>>(),
            "messages": plan.messages.iter().map(|it| json!([it.name, it.kind, it.content, it.selected])).collect::<Vec<_>>(),
            "keepAlive": plan.keep_alive.map_or(Value::Null, |it| if it.fract() == 0.0 { json!(it as i64) } else { json!(it) }),
        }),
        Err(error) => json!({ "error": error }),
    });
}
