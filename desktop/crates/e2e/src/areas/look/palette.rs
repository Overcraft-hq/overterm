//! Swift's `paletteScenario` and `paletteSettingsInPlaceChecks`, the parts the Rust
//! list has (docs/scenarios/161-look.md): ⌘K lays one list over the window with the
//! actions and the tabs, every setting found by what is typed; what is typed ranks it; a setting is turned
//! in place; a row whose setting can't be is opened in Settings; the key again puts
//! it away. What this machine ran is listed from `history.json`, and a row of it
//! forgotten with Forget: out of the list and out of the file.

use std::time::Duration;

use overterm_platform::Folder;

use crate::{Drive, Given, Run, Scenario, View};

pub fn scenario() -> Scenario {
    Scenario::new("⌘K: actions, tabs and settings in one list, ranked, a setting turned in place", steps)
        .given(given)
}

/// What this machine ran: two commands in `history.json`, as the Swift app keeps it.
const FORGOTTEN: &str = "git log --oneline --graph";
const KEPT: &str = "cargo build --workspace";

fn given(given: &mut Given) -> Result<(), String> {
    let folder = given.platform().folders().path(Folder::Support).to_owned();
    std::fs::create_dir_all(&folder).map_err(|error| format!("no support folder: {error}"))?;
    // Foundation's dates: seconds since 2001.
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let now = since.map_or(0.0, |it| it.as_secs_f64()) - 978_307_200.0;
    let entries = serde_json::json!([
        {"command": FORGOTTEN, "exit": 0, "lastRun": now - 60.0, "runs": 3, "seconds": 0.2},
        {"command": KEPT, "exit": 0, "lastRun": now - 600.0, "runs": 1, "seconds": 41.0},
    ]);
    std::fs::write(folder.join("history.json"), entries.to_string())
        .map_err(|error| format!("history.json: {error}"))
}

fn history_file(drive: &mut dyn Drive) -> String {
    let folder = drive.platform().folders().path(Folder::Support).to_owned();
    std::fs::read_to_string(folder.join("history.json")).unwrap_or_default()
}

fn rows(view: &View) -> Vec<String> {
    view.nodes().iter().filter(|it| it.id.starts_with("palette.row.")).map(|it| it.text.clone()).collect()
}

fn selected(view: &View) -> String {
    let rows = view.nodes().into_iter().filter(|it| it.id.starts_with("palette.row."));
    rows.into_iter().find(|it| it.is("selected")).map(|it| it.text.clone()).unwrap_or_default()
}

fn open(run: &mut Run<'_>) -> bool {
    if run.drive().perform("palette.show").is_err() {
        let key = if cfg!(target_os = "macos") { "cmd-k" } else { "ctrl-shift-p" };
        let _ = run.drive().key(key);
    }
    run.drive().settle(Duration::from_millis(200));
    run.view().find("palette").is_some()
}

fn steps(run: &mut Run<'_>) {
    let shown = open(run);
    let view = run.view();
    run.check("⌘K shows the palette", shown, || view.to_string());
    let listed = rows(&view);
    run.check("it lists actions", listed.iter().any(|it| it.contains("· Action")), || view.to_string());
    run.check("and the tabs", listed.iter().any(|it| it.contains("· Tab")), || listed.join("\n"));
    let new_tab = listed.iter().find(|it| it.starts_with("New Tab · Action"));
    run.check("New Tab's row says its key", new_tab.is_some_and(|it| it.matches(" · ").count() >= 3), || {
        listed.join("\n")
    });

    run.drive().type_text("vim mode");
    run.drive().settle(Duration::from_millis(100));
    let view = run.view();
    run.check("\"vim mode\" finds Vim mode first", selected(&view).starts_with("Vim mode · Setting"), || {
        view.to_string()
    });
    let _ = run.drive().key("enter");
    let turned = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        let folder = drive.platform().folders().path(Folder::Settings).to_owned();
        let text = std::fs::read_to_string(folder.join("settings.json")).unwrap_or_default();
        text.contains("\"editor.vimMode\": true")
    });
    run.check("Return turns Vim mode in place", turned, String::new);
    let view = run.view();
    run.check("…without opening Settings", view.find("page.settings").is_none(), || view.to_string());
    run.check("and the list is gone", view.find("palette").is_none(), || view.to_string());

    // A security setting only opens in Settings.
    open(run);
    run.drive().type_text("font size");
    run.drive().settle(Duration::from_millis(100));
    let view = run.view();
    run.check("\"font size\" finds a setting", selected(&view).contains("· Setting"), || view.to_string());

    let _ = run.drive().key("escape");
    let _ = run.drive().key("escape");
    run.drive().settle(Duration::from_millis(100));
    let view = run.view();
    run.check("Esc empties the field, then puts it away", view.find("palette").is_none(), || {
        view.to_string()
    });
    // What ran: a row of the history, and its Forget.
    open(run);
    run.drive().type_text("git log");
    let listed = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        selected(&drive.view()).starts_with(&format!("{FORGOTTEN} · History"))
    });
    let view = run.view();
    run.check("history is searchable", listed, || view.to_string());
    run.check("its row has Forget", view.find("palette.forget").is_some(), || view.to_string());
    let pressed = run.drive().press("palette.forget");
    run.check("Forget is pressed", pressed.is_ok(), || format!("{pressed:?}"));
    let view = run.view();
    let gone = !rows(&view).iter().any(|it| it.starts_with(FORGOTTEN));
    run.check("a forgotten row is out of the list", gone, || view.to_string());
    let written = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        let text = history_file(drive);
        !text.contains(FORGOTTEN) && text.contains(KEPT)
    });
    let text = history_file(run.drive());
    run.check("and out of history.json, the rest kept", written, || text.clone());
    let _ = run.drive().key("escape");
    let _ = run.drive().key("escape");
    run.drive().settle(Duration::from_millis(100));

    let again = open(run);
    run.check("⌘K again shows it", again, String::new);
    let gone = !open(run);
    let view = run.view();
    run.check("and once more puts it away", gone, || view.to_string());
}
