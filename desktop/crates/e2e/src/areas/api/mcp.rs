//! Swift's `apiMCPScenario`, its first kept checks (docs/scenarios/176-api.md):
//! the checkout's `.mcp.json` server listed, from the project; pressed, it
//! connects to the MCP server the scenario starts on 127.0.0.1, its tools
//! listed; a tool picked and called, what came back shown; every message in
//! its log; nothing written into the checkout.

use std::path::PathBuf;
use std::time::Duration;

use overterm_fakes::api::{FakeEcho, FakeMcp};

use super::{opened, shop, text};
use crate::{Drive, Given, Run, Scenario, System};

pub fn scenario() -> Scenario {
    Scenario::new("The API client inspects the checkout's MCP server and calls its tool", steps)
        .only(&[System::Mac, System::Linux])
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
    let before: Vec<_> = std::fs::read_dir(&shop.path).map(|it| it.count()).into_iter().collect();
    let read = opened(run, &shop.path);
    let view = run.view();
    run.check("the API client reads the checkout", read, || view.to_string());
    let listed = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        text(&drive.view(), "api.mcp.server.0").starts_with("notes · .mcp.json")
    });
    let view = run.view();
    run.check("the checkout's .mcp.json server is listed, from the project", listed, || {
        view.to_string()
    });

    let _ = run.drive().press("api.mcp.server.0");
    let connected = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        let view = drive.view();
        text(&view, "api.mcp.state") == "Connected" && text(&view, "api.mcp.tool.0") == "echo"
    });
    let view = run.view();
    run.check("pressed, it connects and its tools are listed", connected, || view.to_string());

    let _ = run.drive().press("api.mcp.tool.0");
    let _ = run.drive().press("api.mcp.call");
    let called = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        text(&drive.view(), "api.mcp.outcome").starts_with("said")
    });
    let view = run.view();
    run.check("calling it shows what came back", called, || view.to_string());
    let asked = shop.mcp.asked();
    let call = asked.iter().any(|it| it.body.contains("\"tools/call\""));
    run.check("…which the server was asked", call, || format!("{asked:?}"));
    let logged = text(&view, "api.mcp.log");
    let count: usize = logged.split(' ').next().and_then(|it| it.parse().ok()).unwrap_or(0);
    run.check("every message is in its log", count >= 6, || logged.clone());
    let after: Vec<_> = std::fs::read_dir(&shop.path).map(|it| it.count()).into_iter().collect();
    run.check("nothing written into the checkout", before == after, || format!("{before:?} → {after:?}"));
}
