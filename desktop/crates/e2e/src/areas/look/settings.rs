//! Swift's `settingsScenario`, `shortcutClashChecks`, `jsonEditorChecks`,
//! `unsavedDraftChecks`, `sectionResetChecks` and the link check of
//! `chromeScenario`, the parts the Rust page has (docs/scenarios/161-look.md):
//! the page shown, searched, a setting turned from it into settings.json, a key
//! recorded on Keyboard Shortcuts and written to keybindings.json, a taken key
//! asked about, Reset All, the JSON view showing each section's file, Reset
//! Section… asked and written, a colour picked beside its typed line, and a
//! setting's `overterm://` link.

use std::time::Duration;

use overterm_platform::Folder;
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
