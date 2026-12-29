//! Swift's `snippetsScenario` and the panel's part of `repoSnippetsChecks`
//! (docs/scenarios/189-rest-of-the-window.md): a first run has no snippets and writes no
//! file; one written into snippets.json by hand is listed once the panel shows; ⌘K lists it,
//! and Return types it and runs it in the terminal. What the panel reads of a repository, the
//! placeholders asked first and the sheets are `overterm-snippets-view`'s own tests.

use std::time::Duration;

use overterm_platform::Folder;

use crate::{Run, Scenario, System, View};

const SOON: Duration = Duration::from_secs(10);

pub fn scenario() -> Scenario {
    Scenario::new("Snippets are listed, and one runs from ⌘K", steps)
        // A shell that runs what is typed, as a person's does.
        .only(&[System::Mac, System::Linux])
}

fn rows(view: &View) -> Vec<String> {
    let rows = view.nodes().into_iter().filter(|it| it.id.starts_with("snippets.row."));
    rows.map(|it| it.text.clone()).collect()
}

fn steps(run: &mut Run<'_>) {
    let folders = run.drive().platform().folders().clone();
    let file = folders.path(Folder::Support).join("snippets.json");
    let _ = run.drive().press("icon.snippets");
    let shown = run.eventually(SOON, |drive| drive.view().find("panel.snippets").is_some());
    let view = run.view();
    run.check("the Snippets panel shows", shown, || view.to_string());
    let none = view.nodes().iter().any(|it| it.id == "snippets.note" && it.text.starts_with("No snippets yet"));
    run.check("a first run has no snippets", none, || view.to_string());
    run.check("and nothing is written for them", !file.exists(), || file.display().to_string());

    let made = folders.path(Folder::Home).join("made-by-a-snippet");
    let saved = format!(
        r#"[{{"id": "0B5C4D2E-6F7A-4B8C-9D0E-1F2A3B4C5D6E", "name": "leave a mark", "command": "touch {}"}}]"#,
        made.display()
    );
    let written = std::fs::create_dir_all(folders.path(Folder::Support)).and_then(|()| std::fs::write(&file, saved));
    run.check("snippets.json is written by hand", written.is_ok(), || format!("{written:?}"));
    // Shown again, it reads the file again.
    let _ = run.drive().press("icon.snippets");
    let _ = run.drive().press("icon.snippets");
    let listed = run.eventually(SOON, |drive| rows(&drive.view()).iter().any(|it| it.starts_with("leave a mark")));
    let view = run.view();
    run.check("the panel lists it", listed, || view.to_string());

    if run.perform("palette.show") {
        run.drive().type_text("leave a mark");
        run.drive().settle(Duration::from_millis(300));
        run.drive().type_text("\r");
        let ran = run.eventually(SOON, |_| made.exists());
        run.check("⌘K runs it: typed and Return pressed", ran, || made.display().to_string());
    }
}
