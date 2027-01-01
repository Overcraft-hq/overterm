//! A checkout's working set (Swift's `TerminalWindowController+WorkingSet`; no Swift
//! scenario asked it): ⌘K's Remember This Checkout's Working Set keeps nothing where the
//! window shows nothing of the checkout; with the API environment picked for its collection
//! and a connection chosen on the Databases page, it keeps both in `working-sets.json` in the
//! support folder; ⌘K's Restore This Checkout's Working Set… says what it puts back first,
//! then chooses the connection on the Databases page again and picks the environment again.
//! The browser's pages and the compose project are kept by the same hooks; their cutting and
//! the file's format are `overterm-saved-layouts`' tests.

use std::path::PathBuf;
use std::time::Duration;

use overterm_platform::Folder;

use crate::areas::api::{opened, shop, text};
use crate::{Drive, Given, Run, Scenario, System, View};

const SOON: Duration = Duration::from_secs(10);
/// The connections' ids, as the file keeps them.
const SHOP: &str = "0A1B2C3D-0000-4000-8000-0000000001A1";
const ORDERS: &str = "0A1B2C3D-0000-4000-8000-0000000001A2";

pub fn scenario() -> Scenario {
    Scenario::new(
        "A checkout's working set is remembered from ⌘K and put back once it is shown",
        steps,
    )
    // The tab goes into the checkout by a typed `cd`, which only bash's integration says.
    .only(&[System::Mac, System::Linux])
    .given(given)
}

struct Checkout(PathBuf);

/// A checkout with a Bruno collection, and two SQLite connections saved where the app keeps
/// them.
fn given(given: &mut Given) -> Result<(), String> {
    let path = shop(given.root(), "http://127.0.0.1:9").map_err(|error| format!("the checkout: {error}"))?;
    given.keep(Checkout(path));
    let folder = given.platform().folders().path(Folder::Support).join("Database");
    std::fs::create_dir_all(&folder).map_err(|error| format!("the folder: {error}"))?;
    let file = serde_json::json!({
        "connections": [
            {"id": SHOP, "name": "Shop", "kind": "sqlite", "filePath": "~/shop.db"},
            {"id": ORDERS, "name": "Orders", "kind": "sqlite", "filePath": "~/orders.db"},
        ]
    });
    std::fs::write(folder.join("connections.json"), file.to_string())
        .map_err(|error| format!("connections.json: {error}"))
}

fn palette(run: &mut Run<'_>, typed: &str) -> bool {
    if !run.perform("palette.show") {
        return false;
    }
    run.drive().type_text(typed);
    run.drive().settle(Duration::from_millis(300));
    run.drive().type_text("\r");
    true
}

/// That page shown over the tabs: its icon pressed where it isn't — a press where it is
/// puts it away.
fn show(run: &mut Run<'_>, page: &str) {
    if run.view().find(&format!("page.{page}")).is_none() {
        let _ = run.drive().press(&format!("icon.{page}"));
    }
}

fn is_chosen(view: &View, id: &str) -> bool {
    view.find(&format!("database.connection.{id}")).is_some_and(|it| it.is("selected"))
}

/// The Databases page shown, the connection pressed: it is the one chosen.
fn choose(run: &mut Run<'_>, id: &str) -> bool {
    show(run, "database");
    let row = format!("database.connection.{id}");
    let listed = run.eventually(SOON, |drive: &mut dyn Drive| drive.view().find(&row).is_some());
    if listed {
        let _ = run.drive().press(&row);
    }
    run.eventually(SOON, |drive: &mut dyn Drive| is_chosen(&drive.view(), id))
}

/// The API client shown, the environment picked from its chip's menu.
fn pick(run: &mut Run<'_>, environment: &str) {
    show(run, "api");
    let _ = run.eventually(SOON, |drive: &mut dyn Drive| drive.view().find("api.environments").is_some());
    let _ = run.drive().press(&format!("api.environment.{environment}"));
}

fn steps(run: &mut Run<'_>) {
    let Some(checkout) = run.fake::<Checkout>().map(|it| it.0.clone()) else {
        return run.check("its checkout is there", false, String::new);
    };
    let file = run.drive().platform().folders().path(Folder::Support).join("working-sets.json");
    let read = opened(run, &checkout);
    let view = run.view();
    run.check("the API client reads the checkout's collection", read, || view.to_string());

    // Nothing of the checkout shows: nothing is kept.
    palette(run, "Remember This Checkout's Working Set");
    run.drive().settle(Duration::from_secs(1));
    run.check("with nothing to remember, nothing is kept", !file.exists(), || {
        std::fs::read_to_string(&file).unwrap_or_default()
    });

    pick(run, "Local");
    let picked = run.eventually(SOON, |drive: &mut dyn Drive| text(&drive.view(), "api.environments").contains("Local"));
    let view = run.view();
    run.check("the collection's environment is picked", picked, || view.to_string());
    let chosen = choose(run, SHOP);
    let view = run.view();
    run.check("a connection is chosen on the Databases page", chosen, || view.to_string());

    palette(run, "Remember This Checkout's Working Set");
    let kept = run.eventually(SOON, |_| {
        std::fs::read_to_string(&file).is_ok_and(|it| it.contains("\"Local\"") && it.contains(SHOP) && it.contains("\"Shop\""))
    });
    run.check("Remember keeps the environment and the connection in working-sets.json", kept, || {
        std::fs::read_to_string(&file).unwrap_or_default()
    });
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(&file).map(|it| it.permissions().mode() & 0o777).unwrap_or(0);
        run.check("readable by its owner alone", mode == 0o600, || format!("{mode:o}"));
    }

    // Something else since: Restore puts the set back.
    let other = choose(run, ORDERS);
    pick(run, "none");
    let moved = run.eventually(SOON, |drive: &mut dyn Drive| !text(&drive.view(), "api.environments").contains("Local"));
    let view = run.view();
    run.check("another connection, and no environment", other && moved, || view.to_string());

    palette(run, "Restore This Checkout's Working Set");
    let asked = run.eventually(SOON, |drive: &mut dyn Drive| {
        drive.view().find("question").is_some_and(|it| it.text.contains("API environment: Local") && it.text.contains("Database: Shop"))
    });
    let view = run.view();
    run.check("Restore says what it puts back first", asked, || view.to_string());
    if asked {
        let _ = run.drive().press("answer.0");
    }
    let back = run.eventually(SOON, |drive: &mut dyn Drive| {
        let view = drive.view();
        view.find("page.database").is_some() && is_chosen(&view, SHOP)
    });
    let view = run.view();
    run.check("the connection is chosen on the Databases page again", back, || view.to_string());
    show(run, "api");
    let again = run.eventually(SOON, |drive: &mut dyn Drive| text(&drive.view(), "api.environments").contains("Local"));
    let view = run.view();
    run.check("and the environment picked again", again, || view.to_string());
}
