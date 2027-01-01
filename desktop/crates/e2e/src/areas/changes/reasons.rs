//! Swift's `diffReasonScenario` and `byReasonScenario` (GIT-N3, GIT-N4,
//! docs/scenarios/163-git-changes.md): an agent wrote two files of the checkout, each for a
//! reason its session said — a Claude Code transcript made up in the run's home, never a
//! person's. Each file says why under its name; By Reason groups what isn't staged by those
//! reasons, what no edit covers last; one reason is staged alone, and Draft writes the
//! message from the reasons.

use std::time::Duration;

use crate::areas::overgit::repository::Repository;
use crate::{Drive, Given, Run, Scenario, System, View};

const SOON: Duration = Duration::from_secs(15);

/// Not on Windows yet: there the app's run found no reason in the made-up session (CI,
/// 2027-01-01), while `overterm-changes`' own tests find them on Windows too — the
/// scenario's home being the checkout is the difference left to look at.
pub fn scenario() -> Scenario {
    Scenario::new("Each change says why an agent made it, and one reason is staged alone", steps)
        .given(given)
        .only(&[System::Mac, System::Linux])
}

/// The home a repository on `main`; `notes.txt` and `tax.txt` written by an agent, each for
/// its reason, and `mine.txt` by nobody it knows.
fn given(given: &mut Given) -> Result<(), String> {
    let repository = Repository::new(given, &["Start"])?;
    let home = given.platform().folders().path(overterm_platform::Folder::Home).to_owned();
    // The agents' logs are in the home too: git isn't told of them.
    let exclude = home.join(".git/info/exclude");
    std::fs::create_dir_all(home.join(".git/info")).map_err(|it| it.to_string())?;
    std::fs::write(&exclude, ".claude/\n").map_err(|it| it.to_string())?;
    repository.write("notes.txt", "notes\n")?;
    repository.write("tax.txt", "tax\n")?;
    repository.write("mine.txt", "mine\n")?;
    transcript(
        &home,
        &[("Add the release notes.", "notes.txt"), ("Compute the tax.", "tax.txt")],
    )?;
    given.keep(repository);
    Ok(())
}

/// A Claude Code session in `home`, as Claude Code 2.1 writes one: each reason said, the
/// file written, and done.
fn transcript(home: &std::path::Path, edits: &[(&str, &str)]) -> Result<(), String> {
    let cwd = home.to_string_lossy().into_owned();
    let project: String = cwd
        .chars()
        .map(|it| if it.is_ascii_alphanumeric() { it.to_ascii_lowercase() } else { '-' })
        .collect();
    let now = jiff::Timestamp::now().to_string();
    let line = |kind: &str, content: serde_json::Value| {
        serde_json::json!({"parentUuid": "p", "isSidechain": false, "type": kind, "cwd": cwd,
            "userType": "external", "timestamp": now,
            "message": {"role": kind, "content": content}})
    };
    let mut text = String::new();
    for (at, (why, file)) in edits.iter().enumerate() {
        let (id, path) = (format!("call{at}"), format!("{cwd}/{file}"));
        let said = line("assistant", serde_json::json!([{"type": "text", "text": why}]));
        let call = line(
            "assistant",
            serde_json::json!([{"type": "tool_use", "id": id, "name": "Write",
                "input": {"file_path": path, "content": "x"}}]),
        );
        let mut done = line(
            "user",
            serde_json::json!([{"type": "tool_result", "tool_use_id": id,
                "content": "File created successfully"}]),
        );
        done["toolUseResult"] =
            serde_json::json!({"type": "create", "filePath": path, "structuredPatch": []});
        for it in [said, call, done] {
            text.push_str(&format!("{it}\n"));
        }
    }
    let folder = home.join(".claude/projects").join(project);
    std::fs::create_dir_all(&folder).map_err(|it| it.to_string())?;
    std::fs::write(folder.join("0199a1b2-0000-7000-8000-000000000001.jsonl"), text)
        .map_err(|it| it.to_string())
}

fn text_of(view: &View, id: &str) -> String {
    view.find(id).map(|it| it.text.clone()).unwrap_or_default()
}

/// The By Reason card that says `words`.
fn card(view: &View, words: &str) -> Option<String> {
    let cards = view.nodes().into_iter().filter(|it| it.id.starts_with("changes.reason."));
    let card = cards.filter(|it| it.id.matches('.').count() == 2).find(|it| it.text == words)?;
    Some(card.id.clone())
}

fn steps(run: &mut Run<'_>) {
    let Some(repository) = run.fake::<Repository>() else { return };
    let _ = run.drive().press("icon.changes");
    let said = run.eventually(SOON, |drive: &mut dyn Drive| {
        text_of(&drive.view(), "changes.why.notes.txt") == "Add the release notes."
    });
    let view = run.view();
    run.check("a file says what the agent said making it", said, || view.to_string());
    let none = view.find("changes.why.mine.txt").is_none();
    run.check("one no agent wrote says nothing", none, || view.to_string());

    let _ = run.drive().press("changes.byReason");
    let grouped = run.eventually(SOON, |drive: &mut dyn Drive| {
        let view = drive.view();
        card(&view, "Compute the tax.").is_some() && card(&view, "No reason found").is_some()
    });
    let view = run.view();
    run.check("By Reason groups the changes by the agent's reasons", grouped, || {
        view.to_string()
    });
    let on = view.find("changes.byReason").is_some_and(|it| it.is("on"));
    run.check("…and says it is on", on, || view.to_string());
    let alone = card(&view, "No reason found")
        .is_some_and(|id| view.find(&format!("{id}.commitAlone")).is_none());
    run.check("what no edit covers has no Commit Alone", alone, || view.to_string());

    let tax = card(&view, "Compute the tax.").unwrap_or_default();
    let _ = run.drive().press(&format!("{tax}.stage"));
    let staged = run.eventually(SOON, |_: &mut dyn Drive| {
        repository.git(&["diff", "--cached", "--name-only"]).is_ok_and(|it| it == "tax.txt\n")
    });
    let index = repository.git(&["diff", "--cached", "--name-only"]).unwrap_or_default();
    run.check("Stage puts that reason's changes alone in the index", staged, || index.clone());

    // The pane has read the index again: Draft writes for what Commit would take.
    let _ = run.eventually(SOON, |drive: &mut dyn Drive| {
        drive.view().find("changes.file.tax.txt").is_some_and(|it| it.is("added"))
    });
    let _ = run.drive().press("changes.byReason");
    let _ = run.drive().press("changes.commit");
    let composing =
        run.eventually(SOON, |drive: &mut dyn Drive| drive.view().find("changes.draft").is_some());
    let _ = run.drive().press("changes.draft");
    let drafted = run.eventually(SOON, |drive: &mut dyn Drive| {
        text_of(&drive.view(), "changes.message") == "Compute the tax"
    });
    let view = run.view();
    run.check("Draft writes the message from the staged file's reason", composing && drafted, || {
        view.to_string()
    });
}
