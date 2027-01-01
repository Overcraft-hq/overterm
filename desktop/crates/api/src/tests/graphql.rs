//! A GraphQL request: made from the tree, its Schema tab read by introspection
//! from the request's URL, its query sent as GraphQL's JSON — against a
//! stand-in server on 127.0.0.1.

use gpui::TestAppContext;

use super::Stage;
use super::server::Server;
use crate::form::Tab;
use crate::manage::Verb;

#[gpui::test]
fn a_graphql_request_reads_its_schema_and_sends_its_query(cx: &mut TestAppContext) {
    let server = Server::start();
    let mut stage = Stage::new(cx);
    stage.shown();
    let root = stage.path("api");
    stage.update(|it, window, cx| {
        it.act(Verb::Draft(root, crate::drafts::Draft::GraphQl), window, cx)
    });
    let request =
        stage.update(|it, _, _| it.request.and_then(|at| it.requests.get(at).cloned())).unwrap();
    let seen = request.clone();
    stage.until("read", |it| it.cx.update(|_, cx| seen.read(cx).is_read(cx)));
    let text = stage.text(&request);
    assert!(text.contains("type: graphql") && text.contains("body:graphql {"), "{text}");
    let tabs = stage.cx.update(|_, cx| Tab::of(request.read(cx).kind, &request.read(cx).file));
    assert!(tabs.contains(&Tab::Schema), "it has a Schema tab");
    let url = format!("http://127.0.0.1:{}/graphql", server.port);
    stage.request(&request, |it, window, cx| {
        it.edit(|file| crate::form::set_url(file, &url), window, cx)
    });
    stage.request(&request, |it, window, cx| it.show_tab(Tab::Schema, window, cx));
    stage.until("the schema read", |it| it.cx.update(|_, cx| request.read(cx).schema.is_some()));
    let schema = stage
        .cx
        .update(|_, cx| request.read(cx).schema.as_ref().unwrap().read(cx).text().to_string());
    assert!(schema.starts_with("type Query {\n  users(first: Int): [User]!"), "{schema}");
    let asked = server.asked();
    assert_eq!(asked[0].line, "POST /graphql HTTP/1.1", "by introspection, from the request's URL");
    // The query sent as GraphQL's JSON.
    stage.request(&request, |it, window, cx| {
        it.edit(|file| file.set_text("body:graphql", Some("query { users { id } }")), window, cx);
        it.send(window, cx);
    });
    stage.until("answered", |_| server.asked().len() == 2);
    let sent = &server.asked()[1];
    assert!(sent.body.contains("\"query\""), "{}", sent.body);
    assert!(sent.body.contains("users { id }"), "{}", sent.body);
    assert_eq!(sent.header("content-type"), Some("application/json"));
}

/// Its query completes from the schema, read when the list first asks for it:
/// a type's fields, a field's arguments.
#[gpui::test]
fn a_graphql_query_completes_from_its_schema(cx: &mut TestAppContext) {
    let server = Server::start();
    let mut stage = Stage::new(cx);
    stage.shown();
    let root = stage.path("api");
    stage.update(|it, window, cx| {
        it.act(Verb::Draft(root, crate::drafts::Draft::GraphQl), window, cx)
    });
    let request =
        stage.update(|it, _, _| it.request.and_then(|at| it.requests.get(at).cloned())).unwrap();
    let seen = request.clone();
    stage.until("read", |it| it.cx.update(|_, cx| seen.read(cx).is_read(cx)));
    let url = format!("http://127.0.0.1:{}/graphql", server.port);
    stage.request(&request, |it, window, cx| {
        it.edit(|file| crate::form::set_url(file, &url), window, cx);
        it.show_tab(Tab::Body, window, cx);
    });
    let editor = stage.cx.update(|_, cx| {
        request.read(cx).shown.iter().find_map(|shown| match shown {
            crate::request::Shown::Text { block, editor } if block == "body:graphql" => {
                Some(editor.clone())
            }
            _ => None,
        })
    });
    let editor = editor.expect("the query's editor");
    let offered = |stage: &mut Stage, text: &str| {
        let caret = text.len();
        let text = text.to_owned();
        stage.cx.update(|window, cx| {
            editor.update(cx, |it, cx| {
                it.set_text(text, window, cx);
                it.select(std::slice::from_ref(&(caret..caret)), cx);
            });
            let focus = gpui::Focusable::focus_handle(editor.read(cx), cx);
            window.focus(&focus, cx);
        });
        stage.cx.simulate_keystrokes("ctrl-space");
        let mut found = Vec::new();
        stage.until("offered", |it| {
            found = it.cx.update(|_, cx| editor.update(cx, |it, cx| it.offered(cx)));
            !found.is_empty()
        });
        stage.cx.simulate_keystrokes("escape");
        found
    };
    assert_eq!(offered(&mut stage, "query { users { "), ["id", "nick"]);
    assert_eq!(server.asked()[0].line, "POST /graphql HTTP/1.1", "read by introspection");
    assert_eq!(offered(&mut stage, "query { users("), ["first"]);
}
