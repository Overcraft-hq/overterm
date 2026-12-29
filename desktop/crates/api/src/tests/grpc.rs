//! A gRPC request against a stand-in server on 127.0.0.1: its methods read by
//! reflection and picked (the skeleton written), Invoke with the metadata and
//! a variable filled in, a stream's replies, production asked.

use gpui::TestAppContext;
use overterm_api::bru::{BruFile, Pair};

use super::Stage;
use super::grpc_server;
use crate::rpc::Schema;

fn stage(port: u16, cx: &mut TestAppContext) -> Stage {
    let mut stage = Stage::new(cx);
    let mut file = BruFile::new_grpc_request("Echo", &format!("grpc://127.0.0.1:{port}"), 3);
    file.set_pairs("metadata", vec![Pair::new("x-who", "{{who}}")], false);
    std::fs::write(stage.path("api/echo.bru"), file.text()).unwrap();
    std::fs::write(stage.path("api/environments/Local.bru"), "vars {\n  who: Ada\n}\n").unwrap();
    stage.shown();
    let root = stage.path("api");
    stage.cx.update(|_, cx| {
        stage.hub.update(cx, |it, cx| it.pick(&root, Some("Local".into()), cx));
    });
    stage
}

fn replies(
    stage: &mut Stage,
    path: &std::path::Path,
) -> Option<(bool, Vec<String>, Option<String>)> {
    stage.cx.update(|_, cx| {
        let call = stage.hub.read(cx).grpc_call(path)?.clone();
        let texts = call
            .received
            .iter()
            .map(|it| match it {
                overterm_api::protobuf::Value::Object(fields) => fields
                    .iter()
                    .find(|(name, _)| name == "text")
                    .and_then(|(_, value)| value.as_str())
                    .unwrap_or_default()
                    .to_owned(),
                _ => String::new(),
            })
            .collect();
        Some((call.running, texts, call.error.or(call.outcome.map(|it| it.status_name()))))
    })
}

#[gpui::test]
fn methods_read_by_reflection_then_invoked(cx: &mut TestAppContext) {
    let server = grpc_server::start();
    let mut stage = stage(server.port, cx);
    let request = stage.open("api/echo.bru");
    let path = stage.path("api/echo.bru");
    // The method button reads the server's methods.
    stage.press("grpc method");
    stage.until("read", |it| {
        it.cx.update(|_, cx| {
            let ask = request.read(cx).ask();
            matches!(it.hub.read(cx).grpc_schema(&ask), Some(Schema::Read(_)))
        })
    });
    let registry = stage.cx.update(|_, cx| {
        let ask = request.read(cx).ask();
        match stage.hub.read(cx).grpc_schema(&ask) {
            Some(Schema::Read(registry)) => registry,
            other => panic!("{other:?}"),
        }
    });
    assert_eq!(registry.paths(), ["/test.Echoer/Say", "/test.Echoer/Many"]);
    // The menu it opened, closed.
    stage.keys("escape");
    // Picked: its path and kind, and the input's skeleton as the message.
    let skeleton = overterm_api::protobuf::skeleton(".test.Echo", &registry).pretty();
    stage.request(&request, |it, window, cx| {
        it.edit(
            |file| crate::form::pick_grpc_method(file, "/test.Echoer/Say", "unary", Some(skeleton)),
            window,
            cx,
        );
    });
    let text = stage.text(&request);
    assert!(text.contains("method: /test.Echoer/Say"), "{text}");
    assert!(text.contains("\"text\""), "{text}");
    stage.request(&request, |it, window, cx| {
        it.edit(|file| crate::form::set_text(file, "body:grpc:0", "{\"text\":\"hi\"}"), window, cx);
    });
    stage.press("grpc invoke");
    stage.until("answered", |it| replies(it, &path).is_some_and(|(running, ..)| !running));
    let (_, texts, said) = replies(&mut stage, &path).unwrap();
    assert_eq!(said.as_deref(), Some("OK"));
    assert_eq!(texts, ["said hi from Ada"]);
    stage.cx.update(|window, _| window.refresh());
    stage.cx.run_until_parked();
    assert!(stage.cx.debug_bounds("grpc replies").is_some());
    // A server stream: every reply.
    stage.request(&request, |it, window, cx| {
        it.edit(|file| file.set_grpc_method("/test.Echoer/Many"), window, cx);
    });
    stage.press("grpc invoke");
    stage.until("streamed", |it| replies(it, &path).is_some_and(|(running, ..)| !running));
    let (_, texts, _) = replies(&mut stage, &path).unwrap();
    assert_eq!(texts, ["hi 1", "hi 2", "hi 3"]);
}

#[gpui::test]
fn production_is_asked_before_invoking(cx: &mut TestAppContext) {
    let server = grpc_server::start();
    let mut stage = stage(server.port, cx);
    let page = stage.page();
    let collection = stage.cx.update(|_, cx| page.read(cx).collections[0].clone());
    stage.cx.update(|_, cx| {
        stage.hub.update(cx, |it, cx| it.mark(true, "Local", &collection, cx));
    });
    stage.open("api/echo.bru");
    let path = stage.path("api/echo.bru");
    stage.press("grpc invoke");
    let asked = stage.confirming().expect("asked");
    assert_eq!(asked.title.as_ref(), "Invoke “Echo” on production?");
    stage.press("say no");
    assert!(replies(&mut stage, &path).is_none(), "nothing called");
}
