//! gRPC's framing and the MCP client's pure pieces, against what Swift's
//! `GRPCConnection`, `GRPCFrameReader` and `MCPClient` answered
//! (`Tests/Answers/api/grpc-*.jsonl`, `mcp-pieces-client.jsonl`,
//! `APIFramingAnswerTests`).

use std::path::Path;

use overterm_answers::{load, text};
use overterm_api_script::grpc::{FrameReader, Reply, endpoint, frame, status_name};
use overterm_api_script::mcp::{Answers, Root, capabilities};
use serde_json::{Value, json};

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|it| format!("{it:02x}")).collect()
}

fn bytes(hex: &str) -> Vec<u8> {
    (0..hex.len()).step_by(2).map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap()).collect()
}

#[test]
fn messages_framed() {
    load("api", "grpc-frame").check(|input| json!(hex(&frame(&bytes(text(input, "message"))))));
}

#[test]
fn answers_read_back() {
    load("api", "grpc-read").check(|input| {
        let mut reader = FrameReader::new(input["encoding"].as_str().map(str::to_owned));
        let mut messages = Vec::new();
        for chunk in input["chunks"].as_array().unwrap() {
            match reader.push(&bytes(chunk.as_str().unwrap())) {
                Ok(read) => messages.extend(read.iter().map(|it| hex(it))),
                Err(failure) => return json!({"error": failure.message}),
            }
        }
        json!({"messages": messages})
    });
}

#[test]
fn status_from_trailers() {
    load("api", "grpc-status").check(|input| {
        let fields: Vec<(String, String)> = input["trailers"]
            .as_array()
            .unwrap()
            .iter()
            .map(|it| (it[0].as_str().unwrap().into(), it[1].as_str().unwrap().into()))
            .collect();
        let mut reply = Reply::default();
        reply.finish(&fields);
        json!({
            "status": reply.status, "message": reply.status_message,
            "trailers": reply.trailers.iter().map(|(n, v)| json!([n, v])).collect::<Vec<_>>(),
        })
    });
}

#[test]
fn status_names() {
    load("api", "grpc-status-names").check(|input| json!(status_name(input.as_i64().unwrap())));
}

#[test]
fn addresses() {
    load("api", "grpc-endpoint").check(|input| {
        let found = endpoint(input.as_str().unwrap());
        found.map_or(Value::Null, |it| json!([it.host, it.port, it.tls, it.prefix]))
    });
}

#[test]
fn mcp_capabilities_and_roots() {
    load("api", "mcp-pieces-client").check(|input| match text(input, "piece") {
        "capabilities" => capabilities(Answers {
            roots: input["roots"].as_bool().unwrap(),
            sampling: input["sampling"].as_bool().unwrap(),
            elicitation: input["elicitation"].as_bool().unwrap(),
        }),
        "root" => {
            Root { uri: text(input, "uri").into(), name: input["name"].as_str().map(str::to_owned) }
                .json()
        }
        _ => {
            let root = Root::folder(Path::new(text(input, "folder")));
            json!([root.uri, root.name])
        }
    });
}
