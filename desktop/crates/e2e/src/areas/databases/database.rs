//! Swift's `database` scenario, the checks a database made without a server
//! can answer (docs/scenarios/173-databases.md, #174): SQLite files in the
//! run's home. The connections list and its groups; a console's run and its
//! result with NULL kept; the history — the person's, searched by every word,
//! one put back in the console —; a saved query put in its console unrun,
//! the keyboard in the editor; a read-only connection refusing a write
//! without asking; production only as marked — its DROP asking for the
//! connection's name typed, Cancel dropping nothing —; and the form: Save
//! refused without a name, then a connection saved with its password in the
//! app's secret store and never in the file; a pasted URL made a connection.

use std::time::Duration;

use overterm_platform::secrets::SecretName;

use super::saved::{connections, file, opened, ran, text};
use crate::{Drive, Given, Run, Scenario, View};

const SHOP: &str = "0A1B2C3D-0000-4000-8000-0000000000E1";
const ARCHIVE: &str = "0A1B2C3D-0000-4000-8000-0000000000E2";
const LIVE: &str = "0A1B2C3D-0000-4000-8000-0000000000E3";
const QUERY: &str = "0A1B2C3D-0000-4000-8000-0000000000F1";
const SECRET: &str = "hunter2-warehouse";

pub fn scenario() -> Scenario {
    Scenario::new(
        "SQLite connections: groups, the console, history, saved queries, read-only, production and the form",
        steps,
    )
    .given(given)
}

fn given(given: &mut Given) -> Result<(), String> {
    connections(
        given,
        serde_json::json!([
            {"id": SHOP, "name": "Shop", "kind": "sqlite", "filePath": "~/shop.db", "group": "Local"},
            {"id": ARCHIVE, "name": "Archive", "kind": "sqlite", "filePath": "~/shop.db",
             "group": "Local", "readOnly": true},
            {"id": LIVE, "name": "Live", "kind": "sqlite", "filePath": "~/live.db",
             "productionClass": "production"},
        ]),
    )?;
    let folder = given.platform().folders().path(overterm_platform::Folder::Support).join("Database");
    let saved = serde_json::json!([{
        "id": QUERY, "connection": SHOP, "name": "Big orders",
        "text": "SELECT id FROM orders WHERE total > 10", "date": 800_000_000.0,
    }]);
    std::fs::write(folder.join("saved.json"), saved.to_string())
        .map_err(|error| format!("saved.json: {error}"))
}

fn soon(run: &mut Run<'_>, holds: impl Fn(&View) -> bool) -> bool {
    run.eventually(Duration::from_secs(10), move |drive: &mut dyn Drive| holds(&drive.view()))
}

fn ids(view: &View) -> Vec<String> {
    view.all("row").iter().map(|it| it.id.clone()).filter(|it| it.starts_with("database.")).collect()
}

/// The console's text put away, so what is typed next is all of it.
fn cleared(run: &mut Run<'_>) {
    let _ = run.drive().press("database.console.editor");
    let _ = run.drive().key("secondary-a");
    let _ = run.drive().key("backspace");
}

fn steps(run: &mut Run<'_>) {
    let _ = run.drive().press("icon.database");
    let group = "database.group.Local".to_owned();
    let listed = soon(run, |view| view.find(&group).is_some());
    let view = run.view();
    let rows = ids(&view);
    let at = rows.iter().position(|it| *it == group);
    let under = at.map(|at| rows[at + 1..].iter().take(2).cloned().collect::<Vec<_>>());
    let grouped = under.is_some_and(|it| {
        it.contains(&format!("database.connection.{SHOP}"))
            && it.contains(&format!("database.connection.{ARCHIVE}"))
    });
    run.check("a group is listed with its connections under it", listed && grouped, || view.to_string());
    let live = text(&view, &format!("database.connection.{LIVE}")).unwrap_or_default();
    let shop = text(&view, &format!("database.connection.{SHOP}")).unwrap_or_default();
    let marked = live.to_lowercase().contains("production") && !shop.to_lowercase().contains("production");
    run.check("production is said only of the one marked so", marked, || view.to_string());

    console(run);
    history(run);
    saved_query(run);
    local_drop(run);
    read_only(run);
    production(run);
    form(run);
    from_url(run);
}

/// A pasted URL made a connection: the form filled in, what wasn't read
/// counted, its password in the secret store and never in the file.
fn from_url(run: &mut Run<'_>) {
    let url = "postgres://shop:url-secret@db.example.com:6543/orders?sslmode=require&application_name=x";
    let _ = run.drive().press(&format!("database.from-url:{url}"));
    let filled = soon(run, |view| {
        text(view, "database.sheet.name").as_deref() == Some("orders on db.example.com")
            && text(view, "database.sheet.host").as_deref() == Some("db.example.com")
            && text(view, "database.sheet.secret.password").as_deref() == Some("••••")
    });
    let view = run.view();
    run.check("a pasted URL fills in the form", filled, || view.to_string());
    let counted = text(&view, "database.sheet.problem")
        .is_some_and(|it| it.starts_with("1 setting of the URL wasn't read: application_name"));
    run.check("…what wasn't read is said by count", counted, || view.to_string());
    let _ = run.drive().press("database.sheet.save");
    let saved = soon(run, |view| view.find("database.sheet.kind").is_none());
    let written = file(run.drive().platform());
    let ok = saved && written.contains("db.example.com") && !written.contains("url-secret");
    run.check("…saved, its password not in the file", ok, || written.clone());
}

fn console(run: &mut Run<'_>) {
    if !opened(run, SHOP, "Shop") {
        return;
    }
    let view = run.view();
    let plain = view.find("database.console").is_some_and(|it| !it.is("production"));
    run.check("a console of one not marked isn't labelled production", plain, || view.to_string());
    let made = ran(
        run,
        "CREATE TABLE orders (id INTEGER, total REAL, note TEXT); \
         INSERT INTO orders VALUES (7, 12.5, NULL); INSERT INTO orders VALUES (8, 3.0, 'x');",
    );
    let view = run.view();
    run.check("statements typed in the console run", made, || view.to_string());
    cleared(run);
    let _ = ran(run, "SELECT * FROM orders ORDER BY id;");
    let result = soon(run, |view| {
        text(view, "database.console.result")
            .is_some_and(|it| it.contains("id\ttotal\tnote") && it.contains("7\t12.5\tNULL"))
    });
    let view = run.view();
    run.check("its result's grid, NULL kept as NULL", result, || view.to_string());
}

fn history(run: &mut Run<'_>) {
    let _ = run.drive().press("database.console.history");
    let shown = soon(run, |view| {
        view.find("database.history.0").is_some_and(|it| it.text.starts_with("You · SELECT * FROM orders"))
    });
    let view = run.view();
    run.check("the history lists what ran, newest first, as the person's", shown, || view.to_string());
    let _ = run.drive().press("database.history.search");
    run.drive().type_text("insert 12.5");
    let narrowed = soon(run, |view| {
        view.find("database.history.0").is_some_and(|it| it.text.contains("(7, 12.5, NULL)"))
            && view.find("database.history.1").is_none()
    });
    let view = run.view();
    run.check("a search narrows it by every word", narrowed, || view.to_string());
    let _ = run.drive().press("database.history.0");
    let back = soon(run, |view| {
        view.find("database.history").is_none()
            && text(view, "database.console.editor").is_some_and(|it| it.contains("(7, 12.5, NULL)"))
    });
    let view = run.view();
    run.check("one pressed goes back into the console", back, || view.to_string());
}

fn saved_query(run: &mut Run<'_>) {
    cleared(run);
    let before = text(&run.view(), "database.console.status");
    let saved = format!("database.saved.{SHOP}");
    let _ = soon(run, |view| view.find(&saved).is_some());
    let _ = run.drive().press(&saved);
    let query = format!("database.query.{SHOP}.{QUERY}");
    let listed = soon(run, |view| text(view, &query).is_some_and(|it| it.starts_with("Big orders")));
    let view = run.view();
    run.check("a saved query is listed under its connection", listed, || view.to_string());
    let _ = run.drive().press(&query);
    let put = soon(run, |view| {
        text(view, "database.console.editor").is_some_and(|it| it.contains("WHERE total > 10"))
    });
    let unrun = text(&run.view(), "database.console.status") == before;
    let view = run.view();
    run.check("pressed, it is put in its console, not run", put && unrun, || view.to_string());
    run.drive().type_text(" LIMIT 1");
    let typed = soon(run, |view| {
        text(view, "database.console.editor").is_some_and(|it| it.contains("total > 10 LIMIT 1"))
    });
    let view = run.view();
    run.check("with the keyboard in the editor", typed, || view.to_string());
}

/// A DROP on a connection not marked production: asked as before, with no
/// name to type.
fn local_drop(run: &mut Run<'_>) {
    cleared(run);
    let _ = ran(run, "CREATE TABLE scratch (a INTEGER);");
    cleared(run);
    run.drive().type_text("DROP TABLE scratch;");
    let _ = run.drive().press("database.console.run");
    let asked = soon(run, |view| view.find("confirmation").is_some());
    let view = run.view();
    let plain = view.find("confirmation.yes").is_some_and(|it| !it.is("disabled"));
    run.check("a local DROP is asked as before, no name to type", asked && plain, || view.to_string());
    let _ = run.drive().press("confirmation.yes");
    let dropped = soon(run, |view| {
        view.find("confirmation").is_none()
            && view.find("database.console.status").is_some_and(|it| !it.is("problem"))
            && text(view, "database.console.status").is_some_and(|it| !it.contains("Running"))
    });
    let view = run.view();
    run.check("…and, yes, dropped", dropped, || view.to_string());
}

fn read_only(run: &mut Run<'_>) {
    if !opened(run, ARCHIVE, "Archive") {
        return;
    }
    cleared(run);
    run.drive().type_text("INSERT INTO orders VALUES (9, 1.0, NULL);");
    let _ = run.drive().press("database.console.run");
    let refused = soon(run, |view| view.find("database.console.status").is_some_and(|it| it.is("problem")));
    let view = run.view();
    let unasked = view.find("confirmation").is_none();
    run.check("a read-only connection refuses a write, without asking", refused && unasked, || {
        view.to_string()
    });
    cleared(run);
    let read = ran(run, "SELECT count(*) AS n FROM orders;")
        && soon(run, |view| text(view, "database.console.result").is_some_and(|it| it.ends_with("\n2")));
    let view = run.view();
    run.check("and reads, nothing written", read, || view.to_string());
}

fn production(run: &mut Run<'_>) {
    if !opened(run, LIVE, "Live") {
        return;
    }
    cleared(run);
    let view = run.view();
    let labelled = view.find("database.console").is_some_and(|it| it.is("production"));
    run.check("its console is labelled production", labelled, || view.to_string());
    let made = ran(run, "CREATE TABLE t (a INTEGER);");
    let view = run.view();
    run.check("production: a CREATE runs", made, || view.to_string());
    cleared(run);
    run.drive().type_text("DROP TABLE t;");
    let _ = run.drive().press("database.console.run");
    let asked = soon(run, |view| view.find("confirmation").is_some_and(|it| it.text.contains("Live")));
    let view = run.view();
    let held = view.find("confirmation.yes").is_some_and(|it| it.is("disabled"));
    run.check("a DROP on production asks for the connection's name typed", asked && held, || {
        view.to_string()
    });
    run.drive().type_text("Nope\r");
    run.drive().settle(Duration::from_millis(300));
    let view = run.view();
    let held = view.find("confirmation").is_some();
    run.check("a wrong name typed drops nothing, the question stays", held, || view.to_string());
    let _ = run.drive().press("confirmation.no");
    let _ = soon(run, |view| view.find("confirmation").is_none());
    cleared(run);
    let still = ran(run, "SELECT count(*) FROM t;");
    let view = run.view();
    run.check("Cancel drops nothing", still, || view.to_string());
    cleared(run);
    run.drive().type_text("DROP TABLE t;");
    let _ = run.drive().press("database.console.run");
    let _ = soon(run, |view| view.find("confirmation").is_some());
    run.drive().type_text("Live\r");
    let dropped = soon(run, |view| {
        view.find("confirmation").is_none()
            && view.find("database.console.status").is_some_and(|it| !it.is("problem"))
            && text(view, "database.console.status").is_some_and(|it| !it.contains("Running"))
    });
    cleared(run);
    run.drive().type_text("SELECT count(*) FROM t;");
    let _ = run.drive().press("database.console.run");
    let gone = soon(run, |view| view.find("database.console.status").is_some_and(|it| it.is("problem")));
    let view = run.view();
    run.check("the name typed, it is dropped", dropped && gone, || view.to_string());
}

fn form(run: &mut Run<'_>) {
    let _ = run.drive().press("database.new");
    let shown = soon(run, |view| view.find("database.sheet.kind").is_some());
    let view = run.view();
    run.check("New Connection… opens the form", shown, || view.to_string());
    let _ = run.drive().press("database.sheet.save");
    let refused = soon(run, |view| view.find("database.sheet.problem").is_some());
    let view = run.view();
    let unsaved = !file(run.drive().platform()).contains("\"kind\":\"postgres\"");
    run.check("Save without a name is refused, said, nothing written", refused && unsaved, || {
        view.to_string()
    });
    let _ = run.drive().press("database.sheet.name");
    run.drive().type_text("Warehouse");
    let _ = run.drive().press("database.sheet.secret.password");
    run.drive().type_text(SECRET);
    let dots = soon(run, |view| text(view, "database.sheet.secret.password").as_deref() == Some("••••"));
    let view = run.view();
    let unseen = !view.to_string().contains(SECRET);
    run.check("a password typed is dots, never its text", dots && unseen, || view.to_string());
    let _ = run.drive().press("database.sheet.save");
    let saved = soon(run, |view| view.find("database.sheet.kind").is_none() && view.shows("Warehouse"));
    let written = file(run.drive().platform());
    let view = run.view();
    run.check("Save writes the connection and lists it", saved && written.contains("Warehouse"), || {
        format!("{view}\n{written}")
    });
    run.check("its password is never in the file", !written.contains(SECRET), || written.clone());
    let id = serde_json::from_str::<serde_json::Value>(&written).ok().and_then(|it| {
        it["connections"].as_array()?.iter().find(|it| it["name"] == "Warehouse")?["id"]
            .as_str()
            .map(str::to_owned)
    });
    let platform = run.drive().platform().clone();
    let kept = id.is_some_and(|id| {
        let name = SecretName::new(
            format!("{}.database", platform.app().id),
            format!("{}|password", id.to_uppercase()),
        );
        platform
            .secrets()
            .read(&name)
            .ok()
            .flatten()
            .is_some_and(|it| it.expose_text() == Some(SECRET))
    });
    run.check("it is in the app's secret store", kept, String::new);
}
