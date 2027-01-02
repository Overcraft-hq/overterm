//! What the database scenarios set up and read alike: `connections.json`
//! written before the app opens, a connection's password put where the app's
//! store reads it — the isolated run's own secrets, in memory —, and a line
//! of the page found by its id.

use std::time::Duration;

use overterm_platform::secrets::{Secret, SecretName};
use overterm_platform::{Folder, Platform};

use crate::{Drive, Given, Run, View};

/// `connections.json` in Overterm's folder, holding `connections`.
pub fn connections(given: &Given, connections: serde_json::Value) -> Result<(), String> {
    let folder = given.platform().folders().path(Folder::Support).join("Database");
    std::fs::create_dir_all(&folder).map_err(|error| format!("the folder: {error}"))?;
    let file = serde_json::json!({ "connections": connections });
    std::fs::write(folder.join("connections.json"), file.to_string())
        .map_err(|error| format!("connections.json: {error}"))
}

/// What `connections.json` holds now, as text.
pub fn file(platform: &Platform) -> String {
    let path = platform.folders().path(Folder::Support).join("Database").join("connections.json");
    std::fs::read_to_string(path).unwrap_or_default()
}

/// The connection's password in the app's store, as the form's Save puts it.
pub fn password(platform: &Platform, id: &str, password: &str) -> Result<(), String> {
    let name = SecretName::new(
        format!("{}.database", platform.app().id),
        format!("{}|password", id.to_uppercase()),
    );
    let secret = Secret::from(password.to_owned());
    platform
        .secrets()
        .write(&name, "Overterm database password", &secret)
        .map_err(|it| it.to_string())
}

/// The words of the node with `id`.
pub fn text(view: &View, id: &str) -> Option<String> {
    view.find(id).map(|it| it.text.clone())
}

/// The page shown, the connection listed, pressed and connected, its console
/// opened: whether each came, checked as it goes.
pub fn opened(run: &mut Run<'_>, id: &str, name: &str) -> bool {
    let connection = format!("database.connection.{id}");
    if run.view().find("page.database").is_none() {
        let _ = run.drive().press("icon.database");
    }
    let listed = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        text(&drive.view(), &connection).is_some_and(|it| it.starts_with(name))
    });
    let view = run.view();
    run.check(&format!("{name} is listed on the page"), listed, || view.to_string());
    let _ = run.drive().press(&connection);
    let connected = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        text(&drive.view(), &connection).is_some_and(|it| it.contains("connected"))
    });
    let view = run.view();
    run.check(&format!("{name} connects"), connected, || view.to_string());
    let _ = run.drive().press(&format!("{connection}.console"));
    let console = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        text(&drive.view(), "database.console").as_deref() == Some(name)
    });
    let view = run.view();
    run.check(&format!("{name}: its console opens"), console, || view.to_string());
    listed && connected && console
}

/// `statement` typed into the console with the keyboard and run; whether its
/// run ended without a problem.
pub fn ran(run: &mut Run<'_>, statement: &str) -> bool {
    run.drive().type_text(statement);
    let _ = run.drive().press("database.console.run");
    run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        let view = drive.view();
        view.find("database.console.status").is_some_and(|it| !it.is("problem"))
            && text(&view, "database.console.status").is_some_and(|it| !it.contains("Running"))
    })
}
