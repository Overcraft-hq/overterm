//! The Model Context Protocol's messages, as far as the bridge speaks it: the
//! versions with a session, over its streamable HTTP. By the texts of
//! 2025-06-18 and 2025-11-25.

use serde_json::{Map, Value, json};

use crate::mask;
use crate::tool::ToolError;

/// The versions spoken, the newest first. Between these two nothing differs
/// that the bridge does.
pub(crate) const VERSIONS: [&str; 2] = ["2025-11-25", "2025-06-18"];

pub(crate) const PARSE_ERROR: i64 = -32700;
pub(crate) const INVALID_REQUEST: i64 = -32600;
pub(crate) const NO_METHOD: i64 = -32601;
pub(crate) const INVALID_PARAMS: i64 = -32602;

/// What a stream carries, and all it ever does.
pub(crate) fn list_changed() -> Value {
    json!({"jsonrpc": "2.0", "method": "notifications/tools/list_changed"})
}

/// One message of a client.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Message {
    /// It waits for an answer to this id: a string or a number.
    Asks { id: Value, method: String, params: Map<String, Value> },
    /// It says something and waits for nothing.
    Tells { method: String, params: Map<String, Value> },
}

/// A body that is no message, and what is said of it: with the status 400.
pub(crate) fn read(body: &[u8]) -> Result<Message, Value> {
    let refused = |code, why| Err(failure(&Value::Null, code, why));
    let Ok(message) = serde_json::from_slice::<Value>(body) else {
        return refused(PARSE_ERROR, "Parse error");
    };
    // Several in one array were allowed until 2025-03-26, which isn't spoken.
    let Value::Object(mut message) = message else {
        return refused(INVALID_REQUEST, "Invalid request: one message, not several");
    };
    let method = match message.remove("method") {
        Some(Value::String(method)) => method,
        _ => String::new(),
    };
    let params = match message.remove("params") {
        Some(Value::Object(params)) => params,
        _ => Map::new(),
    };
    match message.remove("id") {
        None | Some(Value::Null) => Ok(Message::Tells { method, params }),
        // An answer to something the bridge asked, which it never does.
        Some(_)
            if method.is_empty()
                && ["result", "error"].iter().any(|it| message.contains_key(*it)) =>
        {
            Ok(Message::Tells { method, params })
        }
        Some(id @ (Value::String(_) | Value::Number(_))) => {
            Ok(Message::Asks { id, method, params })
        }
        Some(_) => refused(INVALID_REQUEST, "Invalid request: its id is no string or number"),
    }
}

/// The version to speak with a client that asks for `asked`: its own where it
/// is spoken here, else the newest.
pub(crate) fn version(asked: Option<&str>) -> &'static str {
    let spoken = |asked| VERSIONS.into_iter().find(|version| *version == asked);
    asked.and_then(spoken).unwrap_or(VERSIONS[0])
}

pub(crate) fn reply(id: &Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

/// `why` is masked: it may quote what a client or a tool said.
pub(crate) fn failure(id: &Value, code: i64, why: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": mask(why)}})
}

/// A tool's error: a call that is wrong is the protocol's, what the tool itself
/// decided is a result that the agent reads.
pub(crate) fn failed(id: &Value, error: &ToolError) -> Value {
    match error {
        ToolError::Arguments(why) => failure(id, INVALID_PARAMS, why),
        ToolError::Refused(why) => reply(id, crate::tool::Answer::error(why).told()),
    }
}

/// One server-sent event of `message`.
pub(crate) fn event(message: &Value) -> String {
    format!("event: message\ndata: {message}\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refused(body: &str) -> i64 {
        let said = read(body.as_bytes()).expect_err(body);
        assert_eq!(said["id"], Value::Null);
        said["error"]["code"].as_i64().unwrap()
    }

    #[test]
    fn a_body_is_one_message_or_refused() {
        for body in ["", "{", "nonsense", "{\"id\":1,}", "\u{0}"] {
            assert_eq!(refused(body), PARSE_ERROR, "{body}");
        }
        for body in ["[]", "3", "null", r#"[{"jsonrpc":"2.0","id":1,"method":"ping"}]"#] {
            assert_eq!(refused(body), INVALID_REQUEST, "{body}");
        }
        for id in ["true", "[1]", "{}"] {
            let body = format!(r#"{{"jsonrpc":"2.0","id":{id},"method":"ping"}}"#);
            assert_eq!(refused(&body), INVALID_REQUEST, "{id}");
        }
        // As deep as a text can be written.
        assert_eq!(refused(&"[".repeat(1 << 20)), PARSE_ERROR);
    }

    #[test]
    fn who_waits_for_an_answer_has_an_id() {
        let asks = |body: &str| matches!(read(body.as_bytes()), Ok(Message::Asks { .. }));
        assert!(asks(r#"{"id":1,"method":"ping"}"#));
        assert!(asks(r#"{"id":"a","method":"ping","params":[1]}"#));
        assert!(asks(r#"{"id":1}"#), "answered: no such method");
        assert!(!asks(r#"{"method":"notifications/initialized"}"#));
        assert!(!asks(r#"{"id":null,"method":"ping"}"#));
        assert!(!asks(r#"{"id":1,"result":{}}"#), "an answer isn't answered");
    }

    #[test]
    fn a_version_not_spoken_is_answered_with_the_newest() {
        assert_eq!(version(Some("2025-06-18")), "2025-06-18");
        assert_eq!(version(Some("2025-11-25")), "2025-11-25");
        for asked in [None, Some("2024-11-05"), Some("2026-07-28"), Some("")] {
            assert_eq!(version(asked), "2025-11-25", "{asked:?}");
        }
    }
}
