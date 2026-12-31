//! Swift's `apiSettingsFormChecks`, their kept checks (docs/scenarios/176-api.md):
//! an environment opens as its table, its variables its rows; a variable
//! added, then marked secret, leaves the file for the isolated run's secret
//! store and ⌘S writes it so; a send fills it in from the store; the eye
//! shows the text; folder.bru opens as Folder Settings with the request's
//! tabs that apply, a header written in its block and the docs left as they
//! were; collection.bru opens as Collection Settings, its headers in the
//! Headers tab and no inherited auth offered.

use std::path::PathBuf;
use std::time::Duration;

use overterm_fakes::api::FakeEcho;
use overterm_platform::secrets::SecretName;

use super::{opened, shop, text};
use crate::{Drive, Given, Run, Scenario, View};

pub fn scenario() -> Scenario {
    Scenario::new("The API client's environment, folder and collection settings are forms", steps)
        .given(given)
}

struct Shop {
    path: PathBuf,
    echo: FakeEcho,
}

const FOLDER: &str =
    "meta {\n  name: Users\n}\n\ndocs {\n  # Users\n  \n  Who can sign in, and **how**.\n}\n";
const COLLECTION: &str = "headers {\n  X-App: overterm\n}\n";
const KEY: &str = "meta {\n  name: Keys\n  type: http\n  seq: 3\n}\n\nget {\n  url: {{baseUrl}}/keys?key={{apiKey}}\n  body: none\n  auth: none\n}\n";
const VALUE: &str = "e2e-not-a-real-key";

fn given(given: &mut Given) -> Result<(), String> {
    let echo = FakeEcho::start().map_err(|error| format!("the echo server: {error}"))?;
    let path = shop(given.root(), &echo.url()).map_err(|error| format!("the checkout: {error}"))?;
    for (file, text) in
        [("api/users/folder.bru", FOLDER), ("api/collection.bru", COLLECTION), ("api/keys.bru", KEY)]
    {
        std::fs::write(path.join(file), text).map_err(|error| format!("{file}: {error}"))?;
    }
    given.keep(Shop { path, echo });
    Ok(())
}

/// The texts of the nodes whose ids start so, in order.
fn texts(view: &View, prefix: &str) -> Vec<String> {
    view.nodes().into_iter().filter(|it| it.id.starts_with(prefix)).map(|it| it.text.clone()).collect()
}

/// The rows of a block: `api.rows.<block>.<n>`, not their presses.
fn rows(view: &View, block: &str) -> Vec<String> {
    let prefix = format!("api.rows.{block}.");
    let lines = view.nodes().into_iter().filter(|it| {
        it.id.strip_prefix(&prefix).is_some_and(|rest| rest.chars().all(|c| c.is_ascii_digit()))
    });
    lines.map(|it| it.text.clone()).collect()
}

/// A line of the tree's menu, pressed, and what it opens awaited by name.
fn from_menu(run: &mut Run<'_>, row: &str, line: &str, opens: &str) -> bool {
    let _ = run.drive().press(&format!("api.menu.{row}"));
    let _ = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| drive.view().find("menu").is_some());
    let _ = run.drive().press(&format!("menu.{line}"));
    let opens = opens.to_owned();
    run.eventually(Duration::from_secs(5), move |drive: &mut dyn Drive| text(&drive.view(), "api.request") == opens)
}

/// Text typed into the field the press focuses.
fn typed(run: &mut Run<'_>, field: &str, words: &str) {
    let _ = run.drive().press(field);
    run.drive().type_text(words);
    run.drive().settle(Duration::from_millis(300));
}

fn saved(run: &mut Run<'_>) -> bool {
    let _ = run.drive().press("api.save");
    run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        drive.view().find("api.request").is_some_and(|it| !it.is("unsaved"))
    })
}

fn steps(run: &mut Run<'_>) {
    let Some(shop) = run.fake::<Shop>() else {
        return run.check("its checkout is there", false, String::new);
    };
    let read = opened(run, &shop.path);
    let view = run.view();
    run.check("the API client reads the checkout's collection", read, || view.to_string());
    let _ = run.drive().press("api.environment.Local");

    // The environment, its table.
    let open = from_menu(run, "api", "Open Environment “Local”", "Environment “Local”");
    let view = run.view();
    run.check("an environment opens as its table", open && text(&view, "api.kind") == "environment", || view.to_string());
    run.check("…shown over its text", text(&view, "api.source") == "Text", || view.to_string());
    run.check("…its variables its rows", rows(&view, "vars") == ["baseUrl"], || format!("{:?}", rows(&view, "vars")));
    let _ = run.drive().press("api.rows.vars.add");
    typed(run, "api.rows.vars.1.key", "apiKey");
    typed(run, "api.rows.vars.1.value", VALUE);
    let view = run.view();
    run.check(
        "a new variable is in the buffer, unsaved",
        rows(&view, "vars") == ["baseUrl", "apiKey"] && view.find("api.request").is_some_and(|it| it.is("unsaved")),
        || view.to_string(),
    );
    let _ = run.drive().press("api.rows.vars.1.secret");
    let secret = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        drive.view().find("api.secret.apiKey").is_some()
    });
    let view = run.view();
    run.check(
        "marked secret, it is a secret of the environment's, not a row",
        secret && rows(&view, "vars") == ["baseUrl"],
        || view.to_string(),
    );
    let platform = run.drive().platform().clone();
    let name = SecretName::new(
        format!("{}.api-secrets", platform.app().id),
        format!("{}|Local|apiKey", shop.path.join("api").display()),
    );
    let stored = platform.secrets().read(&name).ok().flatten().and_then(|it| it.expose_text().map(str::to_owned));
    run.check("…which is in the secrets store", stored.as_deref() == Some(VALUE), || format!("{stored:?}"));
    let wrote = saved(run);
    let file = std::fs::read_to_string(shop.path.join("api/environments/Local.bru")).unwrap_or_default();
    run.check(
        "⌘S writes it so: the file names it under vars:secret, and holds its value no more",
        wrote && file.contains("vars:secret [\n  apiKey\n]") && !file.contains(VALUE),
        || file.clone(),
    );

    // A send there fills the secret in from the store.
    let _ = run.drive().press("api.row.api/keys.bru");
    let _ = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| text(&drive.view(), "api.request") == "Keys");
    let _ = run.drive().press("api.send");
    let sent = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| text(&drive.view(), "api.status") == "200 OK");
    let asked = shop.echo.asked();
    run.check(
        "a send there fills the secret in from the store",
        sent && asked.iter().any(|it| it.path == format!("/keys?key={VALUE}")),
        || format!("{asked:?}"),
    );

    // The eye: the environment's text.
    let view = run.view();
    let tab = view.nodes().into_iter().find(|it| it.id.starts_with("api.open.") && it.text == "Environment “Local”").map(|it| it.id.clone());
    if let Some(tab) = tab {
        let _ = run.drive().press(&tab);
    }
    let _ = run.drive().press("api.source");
    let source = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| text(&drive.view(), "api.source") == "Form");
    let view = run.view();
    run.check("the eye shows the environment's text", source && text(&view, "api.request") == "Environment “Local”", || view.to_string());
    let _ = run.drive().press("api.source");

    // A folder's settings.
    let open = from_menu(run, "api/users", "Folder Settings", "Folder Settings");
    let view = run.view();
    run.check("folder.bru opens as Folder Settings", open && text(&view, "api.kind") == "folder", || view.to_string());
    let tabs = texts(&view, "api.tab.");
    run.check(
        "…with the request's tabs that apply",
        tabs == ["Headers", "Auth", "Vars", "Script", "Tests", "Docs"],
        || format!("{tabs:?}"),
    );
    let _ = run.drive().press("api.tab.Headers");
    let _ = run.drive().press("api.rows.headers.add");
    typed(run, "api.rows.headers.0.key", "X-Team");
    typed(run, "api.rows.headers.0.value", "users");
    let wrote = saved(run);
    let file = std::fs::read_to_string(shop.path.join("api/users/folder.bru")).unwrap_or_default();
    run.check("a header added is written in its block", wrote && file.contains("headers {\n  X-Team: users\n}"), || file.clone());
    run.check(
        "…leaving the docs as they were",
        file.contains("docs {\n  # Users\n  \n  Who can sign in, and **how**.\n}"),
        || file.clone(),
    );

    // The collection's settings.
    let open = from_menu(run, "api", "Collection Settings", "Collection Settings");
    let view = run.view();
    run.check("collection.bru opens as Collection Settings", open && text(&view, "api.kind") == "collection", || view.to_string());
    let _ = run.drive().press("api.tab.Headers");
    let view = run.view();
    run.check("…its headers in the Headers tab", rows(&view, "headers") == ["X-App"], || view.to_string());
    let _ = run.drive().press("api.tab.Auth");
    let _ = run.drive().press("api.mode");
    let menu = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| drive.view().find("menu").is_some());
    let view = run.view();
    run.check(
        "…and no inherited auth offered",
        menu && view.find("menu.Bearer Token").is_some() && view.find("menu.Inherit").is_none(),
        || view.to_string(),
    );
    let _ = run.drive().key("escape");
}
