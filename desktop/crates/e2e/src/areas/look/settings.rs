//! Swift's `settingsScenario`, `shortcutClashChecks`, `jsonEditorChecks`,
//! `unsavedDraftChecks`, `sectionResetChecks`, `valueFieldChecks`,
//! `accessibilitySettingsChecks`, `securityHistoryChecks`, `agentTableChecks` and the link check of
//! `chromeScenario`, the parts the Rust page has (docs/scenarios/161-look.md):
//! the page shown, searched, a setting turned from it into settings.json, a key
//! recorded on Keyboard Shortcuts and written to keybindings.json, a taken key
//! asked about, Reset All, the JSON view showing each section's file, Reset
//! Section… asked and written, a colour picked beside its typed line, a font
//! searched for and picked, Accessibility's rows following the system, the
//! security settings' history, the agents' table, and a setting's `overterm://` link.

use std::time::Duration;

use overterm_platform::Folder;
use overterm_settings::follow;
use overterm_settings::keybindings::{System, command};

use crate::{Drive, Run, Scenario, View};

pub fn scenario() -> Scenario {
    Scenario::new("Settings: searched, a setting turned, a key recorded and asked about, the JSON view", steps)
}

fn text(view: &View, id: &str) -> String {
    view.find(id).map(|it| it.text.clone()).unwrap_or_default()
}

/// A file of the run's settings folder, as it is now.
fn file(run: &mut Run<'_>, name: &str) -> String {
    let folder = run.drive().platform().folders().path(Folder::Settings).to_owned();
    std::fs::read_to_string(folder.join(name)).unwrap_or_default()
}

/// A key as the file writes it, as the keymap names it.
fn keystroke(text: &str) -> String {
    text.replace('+', "-")
}

fn steps(run: &mut Run<'_>) {
    let pressed = run.drive().press("icon.settings");
    run.check("the rail's Settings is pressed", pressed.is_ok(), || format!("{pressed:?}"));
    run.drive().settle(Duration::from_millis(200));
    let view = run.view();
    run.check("Settings is a page over the tabs", view.find("page.settings").is_some(), || {
        view.to_string()
    });
    run.check("it opens on General", text(&view, "settings.section") == "General", || {
        view.to_string()
    });
    run.check("General's settings are listed", view.find("setting.general.confirmClose").is_some(), || {
        view.to_string()
    });

    // The search: every match under its section.
    run.drive().type_text("vim");
    run.drive().settle(Duration::from_millis(200));
    let view = run.view();
    run.check("its search has what is typed", text(&view, "settings.search") == "vim", || {
        view.to_string()
    });
    run.check("and finds Vim mode", view.find("setting.editor.vimMode").is_some(), || {
        view.to_string()
    });
    run.check("and nothing else of General", view.find("setting.general.confirmClose").is_none(), || {
        view.to_string()
    });

    // Turned from the page: written into settings.json.
    let pressed = run.drive().press("setting.editor.vimMode");
    run.check("Vim mode is turned from the page", pressed.is_ok(), || format!("{pressed:?}"));
    let written = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        let folder = drive.platform().folders().path(Folder::Settings).to_owned();
        let text = std::fs::read_to_string(folder.join("settings.json")).unwrap_or_default();
        text.contains("\"editor.vimMode\": true")
    });
    let settings = file(run, "settings.json");
    run.check("settings.json holds it", written, || settings.clone());
    let view = run.view();
    run.check("the row says the person set it", view.find("setting.editor.vimMode").is_some_and(|it| it.is("set")), || {
        view.to_string()
    });
    let _ = run.drive().key("escape");

    // A key recorded with a press.
    let _ = run.drive().press("settings.section.shortcuts");
    run.drive().settle(Duration::from_millis(100));
    let pressed = run.drive().press("settings.key.tabs.pin");
    run.check("Pin Tab's key is pressed to record one", pressed.is_ok(), || format!("{pressed:?}"));
    let view = run.view();
    run.check("it records", view.find("settings.key.tabs.pin").is_some_and(|it| it.is("recording")), || {
        view.to_string()
    });
    let typed = run.drive().key("ctrl-alt-shift-y");
    run.check("a free key is pressed", typed.is_ok(), || format!("{typed:?}"));
    let bound = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        let folder = drive.platform().folders().path(Folder::Settings).to_owned();
        let text = std::fs::read_to_string(folder.join("keybindings.json")).unwrap_or_default();
        text.contains(r#"{ "key": "ctrl+alt+shift+y", "command": "tabs.pin" }"#)
    });
    let keys = file(run, "keybindings.json");
    run.check("keybindings.json holds it, as the Swift app writes it", bound, || keys.clone());
    let view = run.view();
    let said = text(&view, "settings.key.tabs.pin");
    run.check("the row says the new key", said.contains('Y'), || view.to_string());
    run.check("the page is still shown: the key was the recorder's", view.find("page.settings").is_some(), || {
        view.to_string()
    });

    // A key another command has is asked about.
    let taken = command("tabs.new").and_then(|it| it.key_on(System::current())).map(keystroke);
    if let Some(taken) = taken {
        let before = file(run, "keybindings.json");
        let _ = run.drive().press("settings.key.tabs.pin");
        let typed = run.drive().key(&taken);
        run.check("New Tab's key is pressed for Pin Tab", typed.is_ok(), || format!("{typed:?}"));
        let view = run.view();
        let question = text(&view, "settings.clash.tabs.pin");
        run.check("a taken key asks in its row", question.contains("is already tabs.new"), || {
            view.to_string()
        });
        let now = file(run, "keybindings.json");
        run.check("nothing is written while it asks", now == before, || now.clone());
        let pressed = run.drive().press("settings.clash.Keep Both");
        run.check("Keep Both is pressed", pressed.is_ok(), || format!("{pressed:?}"));
        let both = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
            drive.view().find("settings.key.tabs.pin").is_some_and(|it| it.is("conflict"))
        });
        let view = run.view();
        run.check("both on it: the row says the conflict", both, || view.to_string());
    }

    // The JSON view: each section's own file.
    let pressed = run.drive().press("settings.mode.json");
    run.check("JSON is pressed", pressed.is_ok(), || format!("{pressed:?}"));
    run.drive().settle(Duration::from_millis(200));
    let view = run.view();
    run.check("Keyboard Shortcuts' JSON is keybindings.json", text(&view, "settings.json.file") == "keybindings.json", || {
        view.to_string()
    });
    let keys = file(run, "keybindings.json");
    run.check("showing the file itself", text(&view, "settings.json") == keys, || view.to_string());
    run.check("an untouched JSON view isn't marked", view.find("settings.json").is_some_and(|it| !it.is("edited")), || {
        view.to_string()
    });
    let _ = run.drive().press("settings.section.general");
    run.drive().settle(Duration::from_millis(200));
    let view = run.view();
    run.check("General's JSON is settings.json", text(&view, "settings.json.file") == "settings.json", || {
        view.to_string()
    });
    run.check("with what the page wrote in it", text(&view, "settings.json").contains("editor.vimMode"), || {
        view.to_string()
    });
    let pressed = run.drive().press("settings.mode.ui");
    run.check("UI is pressed", pressed.is_ok(), || format!("{pressed:?}"));
    let view = run.view();
    run.check("the controls again", text(&view, "settings.mode") == "UI", || view.to_string());

    // Reset All on Keyboard Shortcuts: the defaults back.
    let _ = run.drive().press("settings.section.shortcuts");
    run.drive().settle(Duration::from_millis(100));
    let pressed = run.drive().press("settings.keys.resetAll");
    run.check("Reset All is offered while a key is chosen", pressed.is_ok(), || format!("{pressed:?}"));
    let reset = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        let folder = drive.platform().folders().path(Folder::Settings).to_owned();
        let text = std::fs::read_to_string(folder.join("keybindings.json")).unwrap_or_default();
        !text.contains("tabs.pin")
    });
    let keys = file(run, "keybindings.json");
    run.check("Reset All puts the defaults back", reset, || keys.clone());
    let view = run.view();
    run.check("and isn't offered once nothing is chosen", view.find("settings.keys.resetAll").is_none(), || {
        view.to_string()
    });
    run.check("Keyboard Shortcuts has no Reset Section…", view.find("settings.resetSection").is_none(), || {
        view.to_string()
    });

    // Reset Section…: asked with every setting named, then written.
    let _ = run.drive().press("settings.section.editor");
    run.drive().settle(Duration::from_millis(100));
    let view = run.view();
    let offered = view.find("settings.resetSection").is_some_and(|it| !it.is("disabled"));
    run.check("Editor offers Reset Section… with Vim mode set", offered, || view.to_string());
    let pressed = run.drive().press("settings.resetSection");
    run.check("Reset Section… is pressed", pressed.is_ok(), || format!("{pressed:?}"));
    let view = run.view();
    let question = text(&view, "confirmation");
    run.check("it asks first", question.starts_with("Reset Editor to Its Defaults?"), || view.to_string());
    run.check("naming each setting it takes back", question.contains("(editor.vimMode)"), || question.clone());
    let settings = file(run, "settings.json");
    run.check("nothing is written while it asks", settings.contains("editor.vimMode"), || settings.clone());
    let pressed = run.drive().press("confirmation.yes");
    run.check("Reset is pressed", pressed.is_ok(), || format!("{pressed:?}"));
    let written = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        let folder = drive.platform().folders().path(Folder::Settings).to_owned();
        let text = std::fs::read_to_string(folder.join("settings.json")).unwrap_or_default();
        !text.contains("editor.vimMode")
    });
    let settings = file(run, "settings.json");
    run.check("the section's settings are out of settings.json", written, || settings.clone());
    let view = run.view();
    let greyed = view.find("settings.resetSection").is_some_and(|it| it.is("disabled"));
    run.check("then Reset Section… is greyed", greyed, || view.to_string());

    // A colour picked beside its line.
    let _ = run.drive().press("settings.section.appearance");
    run.drive().settle(Duration::from_millis(100));
    let pressed = run.drive().press("settings.colour.appearance.cursorColor");
    run.check("a colour's well is pressed", pressed.is_ok(), || format!("{pressed:?}"));
    let view = run.view();
    let picker = text(&view, "settings.picker");
    run.check("its picker opens beside it", picker.starts_with("appearance.cursorColor"), || view.to_string());
    let pressed = run.drive().press("settings.picker.swatch.Blue");
    run.check("a swatch is pressed", pressed.is_ok(), || format!("{pressed:?}"));
    let picked = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        let folder = drive.platform().folders().path(Folder::Settings).to_owned();
        let text = std::fs::read_to_string(folder.join("settings.json")).unwrap_or_default();
        text.contains(r##""appearance.cursorColor": "#007aff""##)
    });
    let settings = file(run, "settings.json");
    run.check("settings.json holds the colour picked", picked, || settings.clone());
    let view = run.view();
    let row = text(&view, "setting.appearance.cursorColor");
    run.check("the row says it", row.ends_with("#007aff"), || view.to_string());
    let _ = run.drive().press("settings.picker.done");
    let view = run.view();
    run.check("Done puts the picker away", view.find("settings.picker").is_none(), || view.to_string());

    fonts(run);
    accessibility(run);
    history(run);
    agent_table(run);

    // A setting's link opens Settings there.
    let opened = run.drive().open_link("overterm://settings/appearance.paneHeaders");
    run.check("a setting's link is taken", opened.is_ok(), || format!("{opened:?}"));
    let there = run.eventually(Duration::from_secs(3), |drive: &mut dyn Drive| {
        let view = drive.view();
        view.find("page.settings").is_some() && text(&view, "settings.section") == "Appearance"
    });
    let view = run.view();
    run.check("a setting's link opens Settings there", there, || view.to_string());
    run.check("…at that setting", view.find("setting.appearance.paneHeaders").is_some(), || {
        view.to_string()
    });
}

/// Swift's `valueFieldChecks` 4–5: a font's row lists the installed fixed-pitch
/// families, searched as it is typed; one that isn't installed is refused in
/// words, one pressed in the list is written.
fn fonts(run: &mut Run<'_>) {
    let key = "editor.fontFamily";
    let _ = run.drive().press("settings.section.editor");
    run.drive().settle(Duration::from_millis(100));
    let pressed = run.drive().press(&format!("settings.edit.{key}"));
    run.check("the editor's font is typed in its line", pressed.is_ok(), || format!("{pressed:?}"));
    let read = run.eventually(Duration::from_secs(20), |drive: &mut dyn Drive| {
        drive.view().find("settings.fonts").is_some_and(|it| !it.is("busy"))
    });
    let view = run.view();
    run.check("the installed fonts are listed under it", read, || view.to_string());
    let listed = text(&view, "settings.fonts");
    let first = listed.lines().next().map(str::to_owned);
    if let Some(first) = &first {
        let word: String = first.chars().take(3).collect();
        run.drive().type_text(&word);
        run.drive().settle(Duration::from_millis(100));
        let view = run.view();
        let found = text(&view, "settings.fonts");
        let lower = word.to_lowercase();
        let searched = !found.is_empty() && found.lines().all(|it| it.to_lowercase().contains(&lower));
        run.check("the list is searched as it is typed", searched, || view.to_string());
    }
    // A family that isn't installed: refused in words, nothing written.
    let _ = run.drive().press(&format!("settings.edit.{key}"));
    run.drive().type_text("No Such Font Overterm");
    let _ = run.drive().key("enter");
    run.drive().settle(Duration::from_millis(100));
    let view = run.view();
    let problem = text(&view, &format!("settings.problem.{key}"));
    run.check("a font that isn't installed is said", problem.starts_with("No font named “No Such Font Overterm” is installed"), || {
        view.to_string()
    });
    let settings = file(run, "settings.json");
    run.check("and isn't saved", !settings.contains(key), || settings.clone());
    let Some(first) = first else {
        let _ = run.drive().key("escape");
        return;
    };
    let pressed = run.drive().press(&format!("settings.font.{first}"));
    run.check("a family in the list is pressed", pressed.is_ok(), || format!("{pressed:?}"));
    let written = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        let folder = drive.platform().folders().path(Folder::Settings).to_owned();
        let text = std::fs::read_to_string(folder.join("settings.json")).unwrap_or_default();
        text.contains(&format!("\"{key}\": \"{first}\""))
    });
    let settings = file(run, "settings.json");
    run.check("settings.json holds it", written, || settings.clone());
}

/// Swift's `accessibilitySettingsChecks`: the four settings, and untouched each
/// that can follows the system, said as this system calls it.
fn accessibility(run: &mut Run<'_>) {
    let pressed = run.drive().press("settings.section.accessibility");
    run.check("Accessibility is listed", pressed.is_ok(), || format!("{pressed:?}"));
    run.drive().settle(Duration::from_millis(100));
    let view = run.view();
    let keys = ["motion", "contrast", "statusShapes", "announceAgents"].map(|it| format!("setting.accessibility.{it}"));
    run.check("its page shows its four settings", keys.iter().all(|it| view.find(it).is_some()), || {
        view.to_string()
    });
    for key in follow::KEYS {
        let label = follow::label(key, System::current()).unwrap_or_default();
        let row = text(&view, &format!("setting.{key}"));
        run.check(&format!("untouched, {key} follows the system"), row.ends_with(label), || view.to_string());
        let line = text(&view, &format!("settings.follows.{key}"));
        run.check(&format!("and {key} says what holds"), line.contains(", so "), || view.to_string());
    }
    run.check("and nothing is overridden", keys.iter().all(|it| view.find(it).is_some_and(|it| !it.is("set"))), || {
        view.to_string()
    });
    // Set in the file, the chrome follows them: higher contrast, and status dots with shapes.
    let drawn = |view: &View, state: &str| {
        view.nodes().iter().any(|it| it.role == "window" && it.is("front") && it.is(state))
    };
    let view = run.view();
    let front = view.nodes().iter().any(|it| it.role == "window" && it.is("front"));
    let plain = front && !drawn(&view, "high contrast") && !drawn(&view, "status shapes");
    run.check("untouched in an isolated run, the chrome is drawn standard", plain, || view.to_string());
    let asked = [("accessibility.contrast", "high"), ("accessibility.statusShapes", "always")];
    set_in_file(run, &asked.map(|(key, value)| (key, Some(value))));
    let followed = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        let view = drive.view();
        drawn(&view, "high contrast") && drawn(&view, "status shapes")
    });
    let view = run.view();
    run.check("High contrast and Always shapes change how the chrome is drawn", followed, || view.to_string());
    set_in_file(run, &asked.map(|(key, _)| (key, None)));
    let back = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        let view = drive.view();
        !drawn(&view, "high contrast") && !drawn(&view, "status shapes")
    });
    let view = run.view();
    run.check("and taken out again, it is standard again", back, || view.to_string());
}

/// Keys written into settings.json as a person would, the rest of it kept; None takes one out.
fn set_in_file(run: &mut Run<'_>, keys: &[(&str, Option<&str>)]) {
    let folder = run.drive().platform().folders().path(Folder::Settings).to_owned();
    let path = folder.join("settings.json");
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let mut all: serde_json::Map<String, serde_json::Value> = serde_json::from_str(&text).unwrap_or_default();
    for (key, value) in keys {
        match value {
            Some(value) => all.insert((*key).to_owned(), serde_json::Value::from(*value)),
            None => all.remove(*key),
        };
    }
    let _ = std::fs::create_dir_all(&folder);
    let _ = std::fs::write(&path, serde_json::Value::Object(all).to_string());
}

/// Swift's `securityHistoryChecks`, the part the page reaches: a security
/// setting changed from the page goes into the history, listed newest first
/// on General, its file the user's alone.
fn history(run: &mut Run<'_>) {
    let _ = run.drive().press("settings.section.general");
    run.drive().settle(Duration::from_millis(100));
    let view = run.view();
    run.check("General lists the security settings' history", view.find("settings.history").is_some(), || {
        view.to_string()
    });
    let pressed = run.drive().press("setting.notes.agentWrites");
    run.check("a security setting is turned from the page", pressed.is_ok(), || format!("{pressed:?}"));
    let listed = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        let row = text(&drive.view(), "settings.history.row.0");
        row == "notes.agentWrites · Changed in the Settings page · false → true"
    });
    let view = run.view();
    run.check("the change is listed first, and where it was made", listed, || view.to_string());
    let folder = run.drive().platform().folders().path(Folder::Settings).to_owned();
    let lines = std::fs::read_to_string(folder.join("settings-history.jsonl")).unwrap_or_default();
    let line = r#""from":"false","key":"notes.agentWrites","kind":"changed","to":"true","via":"the Settings page"}"#;
    run.check("settings-history.jsonl holds it as the Swift app writes it", lines.contains(line), || lines.clone());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(folder.join("settings-history.jsonl")).map(|it| it.permissions().mode() & 0o777);
        run.check("its file is the user's alone", matches!(mode, Ok(0o600)), || format!("{mode:?}"));
    }
    let _ = run.drive().press("setting.notes.agentWrites");
}

/// Swift's `agentTableChecks`: a row for every agent, Claude Code's line the one a
/// start types with the person's arguments in it, pi without the bridge or a guard,
/// Codex without a guard.
fn agent_table(run: &mut Run<'_>) {
    let _ = run.drive().press("settings.section.agents");
    run.drive().settle(Duration::from_millis(100));
    let pressed = run.drive().press("settings.edit.agents.claudeArguments");
    run.check("Claude Code's arguments are typed in their line", pressed.is_ok(), || format!("{pressed:?}"));
    run.drive().type_text("--model opus");
    let _ = run.drive().key("enter");
    let typed = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        text(&drive.view(), "settings.agentTable.claude").contains("opus")
    });
    let view = run.view();
    run.check("Agents' page shows a row for every agent", ["claude", "codex", "opencode", "pi", "gemini"]
        .iter()
        .all(|it| view.find(&format!("settings.agentTable.{it}")).is_some()), || view.to_string());
    let claude = text(&view, "settings.agentTable.claude");
    // As this system's shell quotes them: PowerShell quotes every word.
    let words: Vec<String> = claude.split(' ').map(|it| it.trim_matches('\'').to_owned()).collect();
    let typed = typed && words.get(..3) == Some(&["claude".to_owned(), "--model".into(), "opus".into()][..]);
    run.check("Claude Code's line is the one a start types, the arguments in it", typed, || {
        view.to_string()
    });
    let pi_tools = text(&view, "settings.agentTable.pi.Overterm's tools");
    let pi_guard = text(&view, "settings.agentTable.pi.Command guards");
    run.check("pi gets no bridge, and its guard isn't possible", pi_tools.contains(": No") && pi_guard.contains("Not possible"), || {
        view.to_string()
    });
    let codex_guard = text(&view, "settings.agentTable.codex.Command guards");
    run.check("Codex's guard isn't possible either", codex_guard.contains("Not possible"), || view.to_string());
}
