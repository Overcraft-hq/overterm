//! Swift's `clipboardHistoryScenario` and the panel's part of `panelChecks`
//! (docs/scenarios/189-rest-of-the-window.md): an isolated run's history watches its own
//! clipboard — a stand-in in its folder, which this scenario copies into as another app
//! would — and its key is a recorder. Off by default, nothing watched and no file; turned on
//! from Settings, its key taken and its 0600 file made; a copy kept, Overterm's own secret
//! and a token's not, the token's said; a pick goes back on the run's own clipboard and the
//! panel goes; the marked one's detail, ⇥ to the snippets; turned off, deleting the history is offered and does it; a key another app
//! holds is said as a notice. What is kept and how, the marks and the pane's paste are
//! `overterm-clipboard`'s and `overterm-clipboard-view`'s own tests; the panel floating over
//! other apps needs a real window.

use std::path::{Path, PathBuf};
use std::time::Duration;

use overterm_platform::Folder;
use serde_json::json;

use crate::{Run, Scenario, View};

const SOON: Duration = Duration::from_secs(10);
const COPIED: &str = "clipboard-copied.json";
const WRITTEN: &str = "clipboard-written.json";
const FILE: &str = "clipboard-history.sqlite";
const SECRET: &str = "io.github.overcraft-hq.overterm.secret";

pub fn scenario() -> Scenario {
    Scenario::new("The clipboard history keeps the run's own copies, never a secret", steps)
}

fn text(view: &View, id: &str) -> String {
    view.find(id).map(|it| it.text.clone()).unwrap_or_default()
}

fn rows(view: &View) -> Vec<String> {
    let rows = view.nodes().into_iter().filter(|it| it.id.starts_with("clipboard.row."));
    rows.map(|it| it.text.clone()).collect()
}

/// A copy made in another app, onto the run's own clipboard.
fn copy(support: &Path, count: i64, text: &str, types: &[&str], key: Option<&str>) {
    let mut types: Vec<&str> = types.to_vec();
    types.push("public.utf8-plain-text");
    let mut copied = json!({
        "count": count, "types": types, "text": text,
        "app": "com.example.editor", "appName": "Editor",
    });
    if let Some(key) = key {
        copied["key"] = key.into();
    }
    let _ = std::fs::create_dir_all(support);
    let _ = std::fs::write(support.join(COPIED), copied.to_string());
}

/// The panel opened again: what it says now.
fn panel(run: &mut Run<'_>) -> View {
    if run.view().find("clipboard").is_none() {
        run.perform("clipboard.history");
    }
    run.view()
}

fn close(run: &mut Run<'_>) {
    if run.view().find("clipboard").is_some() {
        let _ = run.drive().key("escape");
    }
}

/// Settings ▸ Clipboard's first switch, pressed on the page.
fn switch(run: &mut Run<'_>) -> bool {
    close(run);
    let _ = run.drive().press("icon.settings");
    run.drive().settle(Duration::from_millis(200));
    run.drive().type_text("Keep a history");
    run.drive().settle(Duration::from_millis(200));
    let pressed = run.drive().press("setting.clipboard.history").is_ok();
    let _ = run.drive().press("icon.settings");
    run.drive().settle(Duration::from_millis(200));
    pressed
}

fn answer(run: &mut Run<'_>, button: &str) -> bool {
    let asked = run.eventually(SOON, |drive| drive.view().find("question").is_some());
    if !asked {
        return false;
    }
    let view = run.view();
    let Some(question) = view.find("question") else { return false };
    let Some(id) = question.children.iter().find(|it| it.text == button).map(|it| it.id.clone())
    else {
        return false;
    };
    run.drive().press(&id).is_ok()
}

fn steps(run: &mut Run<'_>) {
    let support: PathBuf = run.drive().platform().folders().path(Folder::Support).to_owned();
    let file = support.join(FILE);

    let view = panel(run);
    run.check("an isolated run's history watches its own clipboard", text(&view, "clipboard.board") == "own", || view.to_string());
    let key = text(&view, "clipboard.key");
    run.check("an isolated run's key is a recorder, never the system's", key.ends_with("(recorded)"), || key.clone());
    let off = text(&view, "clipboard.state") == "off" && key.contains(" off ");
    run.check("off by default: nothing watched, no key taken", off, || view.to_string());
    run.check("and no file made", !file.exists(), || file.display().to_string());

    let pressed = switch(run);
    let seen = run_view(run);
    run.check("Settings ▸ Clipboard turns it on", pressed, || seen);
    let made = run.eventually(SOON, |_| file.exists());
    let view = panel(run);
    let key = text(&view, "clipboard.key");
    let on = text(&view, "clipboard.state") == "on" && key.contains("registered");
    run.check("on: watched, its key taken", on, || view.to_string());
    run.check("its file is made", made, || file.display().to_string());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(&file).map(|it| it.permissions().mode() & 0o777).unwrap_or(0);
        run.check("0600: no other user reads it", mode == 0o600, || format!("{mode:o}"));
    }

    copy(&support, 1, "hello from another app", &[], None);
    let kept = run.eventually(SOON, |drive| rows(&drive.view()).iter().any(|it| it == "hello from another app"));
    let view = run.view();
    run.check("a copy is kept", kept, || view.to_string());
    let detail = text(&view, "clipboard.detail") == "hello from another app";
    run.check("the marked one's detail says the whole of it", detail, || view.to_string());
    let _ = run.drive().key("tab");
    let view = run.view();
    let snippets = text(&view, "clipboard.mode") == "snippets" && rows(&view).is_empty();
    run.check("⇥ lists the snippets instead", snippets, || view.to_string());
    let _ = run.drive().key("tab");
    copy(&support, 2, "a secret of Overterm's", &[SECRET], None);
    run.drive().settle(Duration::from_millis(1_200));
    copy(&support, 3, "ghp_0123456789abcdefghijABCDEFGHIJ012345", &[], None);
    let said = run.eventually(SOON, |drive| text(&drive.view(), "clipboard.note").starts_with("Not kept: it looks like a password"));
    let view = run.view();
    run.check("a token's copy is said not kept", said, || view.to_string());
    let only = rows(&view) == ["hello from another app"];
    run.check("Overterm's own secret isn't kept, nor the token", only, || view.to_string());

    // Over the window, the pick goes back onto the run's own clipboard and the panel goes.
    let target = text(&view, "clipboard.target");
    let _ = run.drive().key("enter");
    let written = run.eventually(SOON, |_| {
        std::fs::read_to_string(support.join(WRITTEN)).is_ok_and(|it| it.contains("hello from another app"))
    });
    let seen = run_view(run);
    let gone = run.view().find("clipboard").is_none();
    run.check("a pick is put back on the run's own clipboard, never the system's", written, || target.clone());
    run.check("and the panel goes", gone, || seen);

    let pressed = switch(run);
    let asked = pressed && answer(run, "Delete History");
    let seen = run_view(run);
    run.check("turning it off offers to delete the history", asked, || seen);
    let deleted = run.eventually(SOON, |_| !file.exists());
    run.check("and deletes the file", deleted, || file.display().to_string());
    let view = panel(run);
    let off = text(&view, "clipboard.state") == "off" && text(&view, "clipboard.key").contains(" off ");
    run.check("off: nothing watched, the key given back", off, || view.to_string());

    // Another app holds the key.
    copy(&support, 4, "later", &[], Some("taken"));
    switch(run);
    let noticed = run.eventually(SOON, |drive| text(&drive.view(), "notice.clipboard.key").ends_with("is taken by another app"));
    let view = run.view();
    run.check("a key another app holds is said, as a notice", noticed, || view.to_string());
    let key = text(&panel(run), "clipboard.key");
    run.check("and the history knows it isn't its", key.contains("taken"), || key.clone());
    close(run);
}

fn run_view(run: &mut Run<'_>) -> String {
    run.view().to_string()
}
