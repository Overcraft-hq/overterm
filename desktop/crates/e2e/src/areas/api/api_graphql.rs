//! Swift's `apiGraphQLScenario`, its kept checks (docs/scenarios/176-api.md):
//! New GraphQL Request opens as a draft of Bruno's GraphQL request, with a
//! Schema tab; a GraphQL request's schema is read by introspection from its
//! own URL, its query sent as GraphQL's JSON and the answer read, and a query
//! completes from the schema (a type's fields, a field's arguments).

use std::path::PathBuf;
use std::time::Duration;

use overterm_fakes::api::FakeEcho;
use overterm_platform::Folder;

use super::{opened, shop, text};
use crate::{Drive, Given, Run, Scenario};

pub fn scenario() -> Scenario {
    Scenario::new("The API client's GraphQL request reads its schema and sends its query", steps)
        .given(given)
}

struct Shop {
    path: PathBuf,
    echo: FakeEcho,
}

const USER: &str = "meta {\n  name: User\n  type: graphql\n  seq: 3\n}\n\npost {\n  url: {{baseUrl}}/graphql\n  body: graphql\n  auth: none\n}\n\nbody:graphql {\n  query {\n    user(id: 1) {\n      name\n      posts { title }\n    }\n  }\n}\n";

fn given(given: &mut Given) -> Result<(), String> {
    let echo = FakeEcho::start().map_err(|error| format!("the echo server: {error}"))?;
    let path = shop(given.root(), &echo.url()).map_err(|error| format!("the checkout: {error}"))?;
    std::fs::write(path.join("api/user.bru"), USER).map_err(|error| format!("user.bru: {error}"))?;
    given.keep(Shop { path, echo });
    Ok(())
}

fn steps(run: &mut Run<'_>) {
    let Some(shop) = run.fake::<Shop>() else {
        return run.check("its checkout is there", false, String::new);
    };
    let read = opened(run, &shop.path);
    let view = run.view();
    run.check("the API client reads the checkout's collection", read, || view.to_string());
    let _ = run.drive().press("api.environment.Local");

    // A draft from the collection's menu.
    let _ = run.drive().press("api.menu.api");
    let _ = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| drive.view().find("menu").is_some());
    let _ = run.drive().press("menu.New GraphQL Request");
    let drafted = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        text(&drive.view(), "api.request") == "New GraphQL Request"
    });
    let view = run.view();
    run.check("New GraphQL Request opens as a request", drafted, || view.to_string());
    let drafts = run.drive().platform().folders().path(Folder::Support).join("api-drafts");
    let draft = std::fs::read_to_string(drafts.join("New GraphQL Request.bru")).unwrap_or_default();
    run.check(
        "it is Bruno's GraphQL request",
        text(&view, "api.kind") == "graphql"
            && draft.contains("  body: graphql\n")
            && draft.contains("body:graphql {"),
        || draft.clone(),
    );
    run.check("it has a Schema tab", view.find("api.tab.Schema").is_some(), || view.to_string());

    // The collection's GraphQL request: its schema, then its query.
    let _ = run.drive().press("api.row.api/user.bru");
    let open = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        text(&drive.view(), "api.request") == "User"
    });
    let view = run.view();
    run.check("the GraphQL request opens", open, || view.to_string());
    let _ = run.drive().press("api.tab.Schema");
    let schema = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        text(&drive.view(), "api.schema").starts_with("type Query {\n  user(id: Int): User\n}")
    });
    let view = run.view();
    let asked = shop.echo.asked();
    let introspected = asked
        .iter()
        .any(|it| it.method == "POST" && it.path == "/graphql" && it.body.contains("IntrospectionQuery"));
    run.check(
        "the schema is read by introspection, from the request's URL",
        schema && introspected,
        || format!("{view}\n{asked:?}"),
    );
    run.check(
        "…its types as a person reads them",
        text(&view, "api.schema").contains("type User {\n  name: String\n  posts: [Post]\n}"),
        || text(&view, "api.schema"),
    );

    let _ = run.drive().press("api.send");
    let answered = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        text(&drive.view(), "api.status") == "200 OK"
    });
    let view = run.view();
    run.check("the query is sent", answered, || view.to_string());
    let asked = shop.echo.asked();
    let sent = asked.iter().rev().find(|it| !it.body.contains("IntrospectionQuery"));
    run.check(
        "as GraphQL's JSON — the query in it",
        sent.is_some_and(|it| {
            it.path == "/graphql" && it.body.contains("\"query\"") && it.body.contains("posts { title }")
        }),
        || format!("{asked:?}"),
    );
    let answer = text(&view, "api.response");
    run.check("and the answer is read", answer.contains("\"Ada\""), || answer.clone());
    completes(run);
}

/// What the query's list shows, once it shows `wanted`.
fn offers(run: &mut Run<'_>, wanted: &'static [&'static str]) -> bool {
    run.eventually(Duration::from_secs(10), move |drive: &mut dyn Drive| {
        text(&drive.view(), "api.text.body:graphql.completions").lines().collect::<Vec<_>>() == wanted
    })
}

/// The query typed over, once it has been sent, and completed from the schema.
fn completes(run: &mut Run<'_>) {
    let _ = run.drive().press("api.tab.Body");
    let _ = run.drive().press("api.text.body:graphql");
    let _ = run.drive().key("secondary-a");
    run.drive().type_text("{ user { ");
    let _ = run.drive().key("ctrl-space");
    let fields = offers(run, &["name", "posts"]);
    let view = run.view();
    run.check("the query completes from it: a type's fields", fields, || view.to_string());
    let _ = run.drive().key("escape");

    let _ = run.drive().key("secondary-a");
    run.drive().type_text("{ user(");
    let _ = run.drive().key("ctrl-space");
    let arguments = offers(run, &["id"]);
    let view = run.view();
    run.check("…and a field's arguments", arguments, || view.to_string());
    let _ = run.drive().key("escape");
}
