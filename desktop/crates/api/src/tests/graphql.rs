//! A GraphQL request: made from the tree, its Schema tab read by introspection
//! from the request's URL, its query sent as GraphQL's JSON — against a
//! stand-in server on 127.0.0.1.

use gpui::TestAppContext;

use super::Stage;
use super::server::Server;
use crate::form::Tab;
use crate::manage::Naming;

#[gpui::test]
fn a_graphql_request_reads_its_schema_and_sends_its_query(cx: &mut TestAppContext) {
    let server = Server::start();
    let mut stage = Stage::new(cx);
    stage.shown();
    let root = stage.path("api");
    stage.update(|it, window, cx| it.ask_name(Naming::Graphql(root), window, cx));
    stage.types("Users query");
    stage.keys("enter");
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
