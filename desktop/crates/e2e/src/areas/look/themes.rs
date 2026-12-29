//! Swift's `themesScenario`, the parts the Rust page has (docs/scenarios/161-look.md):
//! Themes' gallery lists the catalogue, a pick writes the theme, and Back puts the
//! one before back.

use std::time::Duration;

use overterm_platform::Folder;

use crate::{Drive, Run, Scenario};

pub fn scenario() -> Scenario {
    Scenario::new("Themes: the gallery lists them, a pick writes it, Back puts the one before back", steps)
}

fn written(drive: &mut dyn Drive, theme: &str) -> bool {
    let folder = drive.platform().folders().path(Folder::Settings).to_owned();
    let text = std::fs::read_to_string(folder.join("settings.json")).unwrap_or_default();
    text.contains(&format!("\"appearance.theme\": \"{theme}\""))
}

fn steps(run: &mut Run<'_>) {
    let _ = run.drive().press("icon.settings");
    let pressed = run.drive().press("settings.section.themes");
    run.check("Themes is a section of its own", pressed.is_ok(), || format!("{pressed:?}"));
    let read = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        drive.view().nodes().iter().filter(|it| it.id.starts_with("theme.")).count() >= 10
    });
    let view = run.view();
    run.check("the gallery opens on the popular ten, read off disk", read, || view.to_string());
    let names: Vec<String> = view
        .nodes()
        .iter()
        .filter_map(|it| it.id.strip_prefix("theme."))
        .filter(|it| *it != "editor" && *it != "problem")
        .map(str::to_owned)
        .collect();
    let (Some(first), Some(second)) = (names.first().cloned(), names.get(1).cloned()) else {
        return run.check("two themes to pick", false, || view.to_string());
    };
    let _ = run.drive().press(&format!("theme.{first}"));
    let picked = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| written(drive, &first));
    run.check("picking one writes it to settings.json", picked, String::new);
    let view = run.view();
    run.check("its card is the one picked", view.find(&format!("theme.{first}")).is_some_and(|it| it.is("selected")), || {
        view.to_string()
    });
    let _ = run.drive().press(&format!("theme.{second}"));
    let picked = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| written(drive, &second));
    run.check("another pick writes that one", picked, String::new);
    let view = run.view();
    let back = view.find("settings.theme.back").map(|it| it.text.clone()).unwrap_or_default();
    run.check("Back offers the one before", back == format!("Back to {first}"), || view.to_string());
    let _ = run.drive().press("settings.theme.back");
    let back = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| written(drive, &first));
    run.check("Back puts it back", back, String::new);
}
