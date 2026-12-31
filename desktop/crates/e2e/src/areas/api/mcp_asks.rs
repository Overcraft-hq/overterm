//! Swift's `mcpArgumentFormChecks` and `mcpServerRequestChecks`, their kept
//! checks (docs/scenarios/176-api.md): a tool's flat arguments as a form, a
//! field typed is what Call sends; the server's elicitation waits in From
//! Server, its schema a form that Accept checks first, then answered; a
//! sampling request's model from the server's hint, the reply by hand; no
//! root offered until one is added. The MCP server is the scenario's own on
//! 127.0.0.1, which asks back on the call's event stream.

use std::path::PathBuf;
use std::time::Duration;

use overterm_fakes::api::{FakeEcho, FakeMcp};

use super::{opened, shop, text};
use crate::{Drive, Given, Run, Scenario};

pub fn scenario() -> Scenario {
    Scenario::new(
        "The API client's MCP inspector fills a tool's form and answers what the server asks",
        steps,
    )
    .given(given)
}

struct Shop {
    path: PathBuf,
    mcp: FakeMcp,
    _echo: FakeEcho,
}

fn given(given: &mut Given) -> Result<(), String> {
    let echo = FakeEcho::start().map_err(|error| format!("the echo server: {error}"))?;
    let mcp = FakeMcp::start().map_err(|error| format!("the MCP server: {error}"))?;
    let path = shop(given.root(), &echo.url()).map_err(|error| format!("the checkout: {error}"))?;
    let config = format!(
        "{{\"mcpServers\": {{\"notes\": {{\"type\": \"http\", \"url\": \"{}\"}}}}}}",
        mcp.url()
    );
    std::fs::write(path.join(".mcp.json"), config).map_err(|error| format!("the config: {error}"))?;
    given.keep(Shop { path, mcp, _echo: echo });
    Ok(())
}

fn steps(run: &mut Run<'_>) {
    let Some(shop) = run.fake::<Shop>() else {
        return run.check("its checkout is there", false, String::new);
    };
    let read = opened(run, &shop.path);
    let view = run.view();
    run.check("the API client reads the checkout", read, || view.to_string());
    let _ = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        drive.view().find("api.mcp.server.0").is_some()
    });
    let _ = run.drive().press("api.mcp.server.0");
    let connected = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        let view = drive.view();
        text(&view, "api.mcp.state") == "Connected" && text(&view, "api.mcp.tool.2") == "sample"
    });
    let view = run.view();
    run.check("the server connects, its tools listed", connected, || view.to_string());

    // A flat schema is a form; a field typed is the arguments' JSON.
    let _ = run.drive().press("api.mcp.tool.0");
    let view = run.view();
    let field = view.find("api.mcp.form.text").cloned();
    run.check("a flat schema is a form, its required field marked", field.as_ref().is_some_and(|it| it.is("required")), || view.to_string());
    let _ = run.drive().press("api.mcp.form.text");
    run.drive().type_text("hi");
    let typed = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        text(&drive.view(), "api.mcp.form.text") == "hi"
    });
    let view = run.view();
    run.check("a field typed is the arguments' JSON", typed, || view.to_string());
    let json = text(&view, "api.mcp.json");
    run.check("the JSON is a click away", json == "JSON", || view.to_string());
    let _ = run.drive().press("api.mcp.call");
    let called = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        text(&drive.view(), "api.mcp.outcome") == "said hi"
    });
    let view = run.view();
    run.check("then it calls, and shows what came back", called, || view.to_string());

    // No root unless one is added.
    let _ = run.drive().press("api.mcp.tab.server");
    let view = run.view();
    let roots = view.find("api.mcp.roots").map(|it| it.text.clone());
    run.check("no root is offered unless one is added", roots.as_deref() == Some(""), || view.to_string());
    let _ = run.drive().press("api.mcp.roots.checkout");
    let rooted = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        text(&drive.view(), "api.mcp.roots").starts_with("file://")
    });
    let view = run.view();
    run.check("the checkout added as a root", rooted, || view.to_string());
    let told = run.eventually(Duration::from_secs(5), |_: &mut dyn Drive| {
        shop.mcp.asked().iter().any(|it| it.body.contains("notifications/roots/list_changed"))
    });
    run.check("…and the server told its list changed", told, || format!("{:?}", shop.mcp.asked()));

    // An elicitation waits in From Server, its schema a form.
    let _ = run.drive().press("api.mcp.tab.tools");
    let _ = run.drive().press("api.mcp.tool.1");
    let _ = run.drive().press("api.mcp.call");
    let waiting = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        let view = drive.view();
        text(&view, "api.mcp.tab") == "server" && text(&view, "api.mcp.elicit") == "Who are you?"
    });
    let view = run.view();
    run.check("an elicitation shows in From Server, waiting", waiting, || view.to_string());
    let listed = view.all("row").iter().any(|it| it.text == "elicitation/create · waiting");
    run.check("…with its request listed", listed, || view.to_string());
    let field = view.find("api.mcp.elicit.field.name").cloned();
    run.check("its schema is a form", field.as_ref().is_some_and(|it| it.is("required")), || view.to_string());
    let _ = run.drive().press("api.mcp.elicit.accept");
    let refused = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        text(&drive.view(), "api.mcp.elicit.problems").contains("“Name” is required.")
    });
    let view = run.view();
    run.check("Accept checks the form first", refused, || view.to_string());
    run.check("…sending nothing", shop.mcp.answers().is_empty(), || format!("{:?}", shop.mcp.answers()));
    let _ = run.drive().press("api.mcp.elicit.field.name");
    run.drive().type_text("Ada");
    let _ = run.drive().press("api.mcp.elicit.accept");
    let answered = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        text(&drive.view(), "api.mcp.outcome").contains("\"name\":\"Ada\"")
    });
    let view = run.view();
    run.check("the answer reaches the server", answered, || view.to_string());
    let said = view.all("row").iter().any(|it| it.text == "elicitation/create · answered");
    run.check("…and the request says it was answered", said, || view.to_string());

    // A sampling request: the model from the server's hint, the reply by hand.
    let _ = run.drive().press("api.mcp.tab.tools");
    let _ = run.drive().press("api.mcp.tool.2");
    let _ = run.drive().press("api.mcp.call");
    let sampling = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        drive.view().find("api.mcp.sampling").is_some()
    });
    let view = run.view();
    run.check("a sampling request shows, waiting", sampling, || view.to_string());
    let model = text(&view, "api.mcp.sampling.model");
    run.check("its model starts from the server's hint", model == "fake-model", || view.to_string());
    let _ = run.drive().press("api.mcp.sampling.text");
    run.drive().type_text("Hello there");
    let _ = run.drive().press("api.mcp.sampling.reply");
    let replied = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        text(&drive.view(), "api.mcp.outcome").contains("Hello there")
    });
    let view = run.view();
    run.check("the hand-written reply reaches the server", replied, || view.to_string());
    let waits = view.all("row").iter().any(|it| it.text.ends_with("· waiting"));
    run.check("nothing waits any more", !waits, || view.to_string());
}
