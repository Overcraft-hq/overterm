//! Swift's `mcpOAuthChecks`, their kept checks (docs/scenarios/176-api.md):
//! a protected MCP server listed, its 401 a sign-in; signed in — the
//! scenario's own authorization server on 127.0.0.1, its page fetched by an
//! isolated run rather than opened —, it connects; the sign-in said in the
//! header; the token in no file of Overterm's; Sign Out forgets it.

use std::path::{Path, PathBuf};
use std::time::Duration;

use overterm_fakes::api::{FakeEcho, FakeMcp};

use super::{opened, shop, text};
use crate::{Drive, Given, Run, Scenario};

pub fn scenario() -> Scenario {
    Scenario::new("The API client signs in to an MCP server that wants OAuth, and out", steps)
        .given(given)
}

struct Shop {
    path: PathBuf,
    mcp: FakeMcp,
    _echo: FakeEcho,
}

fn given(given: &mut Given) -> Result<(), String> {
    let echo = FakeEcho::start().map_err(|error| format!("the echo server: {error}"))?;
    let mcp = FakeMcp::protected().map_err(|error| format!("the MCP server: {error}"))?;
    let path = shop(given.root(), &echo.url()).map_err(|error| format!("the checkout: {error}"))?;
    let config = format!(
        "{{\"mcpServers\": {{\"guarded\": {{\"type\": \"http\", \"url\": \"{}\"}}}}}}",
        mcp.url()
    );
    std::fs::write(path.join(".mcp.json"), config).map_err(|error| format!("the config: {error}"))?;
    given.keep(Shop { path, mcp, _echo: echo });
    Ok(())
}

/// Whether any file under `folder` holds `text`.
fn holds(folder: &Path, text: &str) -> Option<PathBuf> {
    for entry in std::fs::read_dir(folder).ok()?.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if let Some(found) = holds(&path, text) {
                return Some(found);
            }
        } else if std::fs::read(&path).is_ok_and(|it| String::from_utf8_lossy(&it).contains(text)) {
            return Some(path);
        }
    }
    None
}

fn steps(run: &mut Run<'_>) {
    let Some(shop) = run.fake::<Shop>() else {
        return run.check("its checkout is there", false, String::new);
    };
    let read = opened(run, &shop.path);
    let view = run.view();
    run.check("the API client reads the checkout", read, || view.to_string());
    let listed = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        text(&drive.view(), "api.mcp.server.0").starts_with("guarded · .mcp.json")
    });
    let view = run.view();
    run.check("the protected server is listed", listed, || view.to_string());

    let _ = run.drive().press("api.mcp.server.0");
    let wanted = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        let view = drive.view();
        text(&view, "api.mcp.state").starts_with("Sign-in wanted") && view.find("api.mcp.signin").is_some()
    });
    let view = run.view();
    run.check("a 401 asks for a sign-in", wanted, || view.to_string());

    let _ = run.drive().press("api.mcp.signin");
    let connected = run.eventually(Duration::from_secs(20), |drive: &mut dyn Drive| {
        text(&drive.view(), "api.mcp.state") == "Connected"
    });
    let view = run.view();
    run.check("signed in, it connects", connected, || view.to_string());
    let asked = shop.mcp.asked();
    let registered = asked.iter().any(|it| it.method == "POST" && it.path == "/auth/register");
    run.check("registered itself", registered, || format!("{asked:?}"));
    let sign_ins = shop.mcp.sign_ins();
    let pkce = sign_ins.iter().any(|it| {
        it.contains("code_challenge_method=S256") && it.contains("resource=") && it.contains("code_challenge=")
    });
    run.check("PKCE S256 and the resource asked for", pkce, || format!("{sign_ins:?}"));
    let said = text(&view, "api.mcp.signed");
    run.check("its sign-in is said in the header", said.starts_with("Signed in with OAuth at http://127.0.0.1:"), || view.to_string());
    let support = run.drive().platform().folders().path(overterm_platform::Folder::Support).to_owned();
    let kept = holds(&support, overterm_fakes::api::MCP_TOKEN);
    run.check("the token is in no file of Overterm's", kept.is_none(), || format!("{kept:?}"));

    let _ = run.drive().press("api.mcp.signout");
    let out = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        let view = drive.view();
        text(&view, "api.mcp.state") == "Not connected" && view.find("api.mcp.signed").is_none()
    });
    let view = run.view();
    run.check("Sign Out forgets it", out, || view.to_string());
}
