//! What a request file says, its edits and new files, against Swift's
//! `BruFile` request extension (`Tests/Answers/api`, `BruRequestAnswerTests`).

use overterm_answers::{load, text};
use overterm_api::bru::{BruFile, Pair};
use overterm_api::request::{AuthMode, BodyMode, GrpcMessage, WebSocketMessage};
use serde_json::{Map, Value, json};

fn pairs(pairs: &[Pair]) -> Value {
    pairs.iter().map(|it| json!([it.key, it.value, it.enabled])).collect()
}

fn model(file: &BruFile) -> Value {
    let mut bodies = Map::new();
    for mode in BodyMode::ALL {
        bodies.insert(mode.raw().into(), json!(file.body(mode)));
    }
    let mut auths = Map::new();
    for mode in AuthMode::ALL {
        auths.insert(mode.raw().into(), pairs(&file.auth(mode)));
    }
    json!({
        "name": file.name(), "requestType": file.request_type(), "seq": file.seq(), "isRequest": file.is_request(),
        "isGRPC": file.is_grpc(), "isWebSocket": file.is_websocket(), "method": file.method(), "url": file.url(),
        "bodyMode": file.body_mode().raw(), "authMode": file.auth_mode().raw(), "defaultAuthMode": file.default_auth_mode().raw(),
        "queryParams": pairs(&file.pairs("params:query")), "pathParams": pairs(&file.pairs("params:path")),
        "headers": pairs(&file.pairs("headers")), "formFields": pairs(&file.pairs("body:form-urlencoded")),
        "multipartFields": pairs(&file.pairs("body:multipart-form")), "graphQLVariables": file.text_block("body:graphql:vars"),
        "preRequestVars": pairs(&file.pairs("vars:pre-request")), "postResponseVars": pairs(&file.pairs("vars:post-response")),
        "assertions": pairs(&file.pairs("assert")), "preRequestScript": file.text_block("script:pre-request"),
        "postResponseScript": file.text_block("script:post-response"), "tests": file.text_block("tests"), "docs": file.text_block("docs"),
        "encodesURL": file.encodes_url(), "requestTimeout": file.request_timeout(), "followsRedirects": file.follows_redirects(),
        "variables": pairs(&file.pairs("vars")), "secretNames": file.secret_names(), "grpcURL": file.grpc_url(),
        "grpcMethod": file.grpc_method(), "grpcMethodType": file.grpc_method_type(), "protoPath": file.proto_path(),
        "grpcAuthMode": file.grpc_auth_mode().raw(), "metadata": pairs(&file.pairs("metadata")),
        "grpcMessages": file.grpc_messages().iter().map(|it| json!([it.name, it.content])).collect::<Vec<_>>(),
        "webSocketMessages": file.websocket_messages().iter().map(|it| json!([it.name, it.kind, it.content, it.selected])).collect::<Vec<_>>(),
        "keepAliveInterval": file.keep_alive_interval(), "bodies": bodies, "auths": auths,
    })
}

fn one(key: &str, value: &str) -> Vec<Pair> {
    vec![Pair::new(key, value)]
}

fn edit(file: &mut BruFile, name: &str) {
    let message = |name: &str, kind: &str, content: &str, selected: bool| WebSocketMessage {
        name: name.into(),
        kind: kind.into(),
        content: content.into(),
        selected,
    };
    match name {
        "name=Renamed" => file.set_name("Renamed"),
        "seq=nil" => file.set_seq(None),
        "seq=9" => file.set_seq(Some(9)),
        "method=PUT" => file.set_method("PUT"),
        "method=bogus" => file.set_method("bogus"),
        "url=http://new" => file.set_url("http://new"),
        "bodyMode=xml" => file.set_body_mode(BodyMode::Xml),
        "authMode=basic" => file.set_auth_mode(AuthMode::Basic),
        "defaultAuthMode=bearer" => file.set_default_auth_mode(AuthMode::Bearer),
        "queryParams" => file.set_pairs("params:query", one("q", "1"), false),
        "headers=[]" => file.set_pairs("headers", vec![], false),
        "setAuth bearer" => file.set_auth(AuthMode::Bearer, one("token", "t")),
        "setBody json" => file.set_body(BodyMode::Json, Some("{}")),
        "setBody none" => file.set_body(BodyMode::None, Some("x")),
        "graphQLVariables" => file.set_text("body:graphql:vars", Some("{}")),
        "preRequestScript empty" => file.set_text_unless_empty("script:pre-request", Some("")),
        "tests=x" => file.set_text_unless_empty("tests", Some("test()")),
        "docs=nil" => file.set_text_unless_empty("docs", None),
        "encodesURL=false" => file.set_encodes_url(false),
        "requestTimeout=500" => file.set_request_timeout(Some(500)),
        "requestTimeout=nil" => file.set_request_timeout(None),
        "followsRedirects=true" => file.set_follows_redirects(Some(true)),
        "followsRedirects=false" => file.set_follows_redirects(Some(false)),
        "followsRedirects=nil" => file.set_follows_redirects(None),
        "variables" => file.set_pairs("vars", one("a", "b"), false),
        "secretNames" => file.set_list("vars:secret", vec!["token".into()]),
        "grpcURL" => file.set_grpc_url("grpc://y"),
        "grpcMethod empty" => file.set_grpc_method(""),
        "grpcMethodType" => file.set_grpc_method_type("bidi-streaming"),
        "protoPath" => file.set_proto_path("x.proto"),
        "grpcAuthMode" => file.set_grpc_auth_mode(AuthMode::Apikey),
        "metadata" => file.set_pairs("metadata", one("m", "1"), false),
        "grpcMessages" => file.set_grpc_messages(&[
            GrpcMessage { name: "a".into(), content: "{}".into() },
            GrpcMessage { name: "b".into(), content: "x\ny".into() },
        ]),
        "webSocketMessages" => file.set_websocket_messages(&[
            message("a", "", "x", false),
            message("b", "json", "{}", true),
        ]),
        other => panic!("no edit {other}"),
    }
}

#[test]
fn what_a_request_file_says() {
    load("api", "bru-request").check(|input| model(&BruFile::parse(text(input, "text"))));
}

#[test]
fn edits_as_bruno_writes_them() {
    load("api", "bru-request-edit").check(|input| {
        let mut file = BruFile::parse(text(input, "text"));
        edit(&mut file, text(input, "edit"));
        json!(file.text())
    });
}

#[test]
fn new_files() {
    load("api", "bru-new").check(|input| {
        let file = match text(input, "made") {
            "request get" => BruFile::new_request("List", "get", "{{baseUrl}}/users", 1),
            "request POST" => BruFile::new_request("Make", "POST", "", 2),
            "graphql" => BruFile::new_graphql_request("G", "", 3),
            "grpc" => BruFile::new_grpc_request("R", "", 4),
            "ws" => BruFile::new_websocket_request("W", "", 5),
            other => panic!("no file {other}"),
        };
        json!(file.text())
    });
}
