//! Swift's `onboardingScenario`, its Start card's and Setup page's part
//! (docs/scenarios/189-rest-of-the-window.md): an isolated run's learner is inert, but this
//! scenario's — its `onboarding.json` says so, and that the run begins as a fresh install's
//! first launch. The card is at the sidebar's foot with its five steps; collapsed and open
//! again, each kept in `onboarding.json`, never the settings; the changes shown do their step;
//! Check Setup lays the Setup page over the window, which says the isolated run's shell
//! wasn't asked and that its panels' tools aren't looked at; the palette's first showing says its tip (T3) and is counted; Turn Off Tips takes the card away and says so in the settings. The tips'
//! rules, the steps' words and the probe are `overterm-onboarding`'s and
//! `overterm-onboarding-view`'s own tests; the welcome sheet needs a real fresh start.

use std::path::Path;
use std::time::Duration;

use overterm_platform::Folder;

use crate::{Given, Run, Scenario, View};

const SOON: Duration = Duration::from_secs(10);

pub fn scenario() -> Scenario {
    Scenario::new("Getting Started: the card's steps, the Setup page, tips turned off", steps)
        .given(given)
}

fn given(given: &mut Given) -> Result<(), String> {
    let folder = given.platform().folders().path(Folder::Support).to_owned();
    std::fs::create_dir_all(&folder).map_err(|error| format!("the folder: {error}"))?;
    let file = serde_json::json!({ "e2e.onboarding": "fresh" });
    std::fs::write(folder.join("onboarding.json"), file.to_string())
        .map_err(|error| format!("onboarding.json: {error}"))
}

fn states(view: &View, id: &str) -> Vec<String> {
    view.find(id).map(|it| it.states.clone()).unwrap_or_default()
}

fn kept(support: &Path) -> serde_json::Value {
    let text = std::fs::read_to_string(support.join("onboarding.json")).unwrap_or_default();
    serde_json::from_str(&text).unwrap_or_default()
}

fn steps(run: &mut Run<'_>) {
    let support = run.drive().platform().folders().path(Folder::Support).to_owned();
    let settings = run.drive().platform().folders().path(Folder::Settings).join("settings.json");
    if run.view().find("start.card").is_none() {
        let _ = run.drive().press("icon.files");
    }
    let shown = run.eventually(SOON, |drive| drive.view().find("start.card").is_some());
    let view = run.view();
    run.check("a fresh install's card is at the sidebar's foot", shown, || view.to_string());
    let current = states(&view, "start.step.repository").contains(&"current".to_owned());
    run.check("its first step is the one open", current, || view.to_string());
    let five = ["repository", "agent", "task", "answered", "changes"]
        .iter()
        .all(|it| view.find(&format!("start.step.{it}")).is_some());
    run.check("it lists the five steps", five, || view.to_string());
    let open = kept(&support)["onboarding.card"] == "open";
    run.check("kept open in onboarding.json", open, || kept(&support).to_string());

    let _ = run.drive().press("start.chevron");
    let collapsed = run.eventually(SOON, |drive| {
        drive.view().find("start.collapsed").is_some_and(|it| it.text == "Getting started · 0 of 5")
    });
    let view = run.view();
    run.check("the chevron collapses it to one row", collapsed, || view.to_string());
    let kept_collapsed = kept(&support)["onboarding.card"] == "collapsed";
    run.check("kept collapsed", kept_collapsed, || kept(&support).to_string());
    let _ = run.drive().press("start.collapsed");
    let again = run.eventually(SOON, |drive| drive.view().find("start.title").is_some());
    let view = run.view();
    run.check("the row opens it again", again, || view.to_string());

    // The changes shown: the fifth step done. A narrow window puts the sidebar's panel away
    // for them, and the card with it: the step is read where it is kept.
    let _ = run.drive().press("icon.changes");
    let dated = |support: &Path| {
        kept(support)["onboarding.steps"].get("changes").is_some_and(|it| it.is_number())
    };
    let changes = run.eventually(SOON, |_| dated(&support));
    run.check("showing the changes does its step, kept with when", changes, || {
        kept(&support).to_string()
    });
    let _ = run.drive().press("icon.changes");
    if run.view().find("start.card").is_none() {
        let _ = run.drive().press("icon.files");
    }
    let done = run.eventually(SOON, |drive| {
        states(&drive.view(), "start.step.changes").contains(&"done".to_owned())
    });
    let view = run.view();
    run.check("and the card says it is done", done, || view.to_string());

    let _ = run.drive().press("start.foot.checkSetup");
    let setup = run.eventually(SOON, |drive| drive.view().find("setup.row.shell").is_some());
    let view = run.view();
    run.check("Check Setup lays the Setup page over the window", setup, || view.to_string());
    let unasked = states(&view, "setup.row.shell").contains(&"not found".to_owned());
    run.check("an isolated run's shell isn't asked, and it says so", unasked, || view.to_string());
    let agents = view.find("setup.row.agent.claude").is_some();
    run.check("a row for each agent", agents, || view.to_string());
    let folded = states(&view, "setup.panels").contains(&"folded".to_owned());
    run.check("the panels' tools are folded until opened", folded, || view.to_string());
    let _ = run.drive().press("setup.panels");
    let unlooked = run.eventually(SOON, |drive| {
        drive.view().find("setup.panels.isolated").is_some()
    });
    let view = run.view();
    run.check("opened, an isolated run's tools aren't looked at", unlooked, || view.to_string());
    let _ = run.drive().key("escape");
    let gone = run.eventually(SOON, |drive| drive.view().find("setup").is_none());
    let view = run.view();
    run.check("Esc puts it away", gone, || view.to_string());

    // T3: the palette's first showings say where Clear the Screen went, in its hint row.
    let tip = run.perform("palette.show")
        && run.eventually(SOON, |drive| {
            drive.view().find("palette.tip").is_some_and(|it| it.text.contains("Clear the screen"))
        });
    let view = run.view();
    run.check("the palette's first showing says its tip", tip, || view.to_string());
    let counted = run.eventually(SOON, |_| kept(&support)["onboarding.paletteOpens"] == 1);
    run.check("the showing counted in onboarding.json", counted, || kept(&support).to_string());
    let _ = run.drive().key("escape");
    let closed = run.eventually(SOON, |drive| drive.view().find("palette").is_none());
    let view = run.view();
    run.check("Esc puts the palette away", closed, || view.to_string());

    let _ = run.drive().press("start.turnOffTips");
    let away = run.eventually(SOON, |drive| drive.view().find("start.card").is_none());
    let view = run.view();
    run.check("Turn Off Tips takes the card away", away, || view.to_string());
    let written = run.eventually(SOON, |_| {
        std::fs::read_to_string(&settings).is_ok_and(|it| it.contains("\"general.tips\": false"))
    });
    run.check("and says so in the settings", written, || {
        std::fs::read_to_string(&settings).unwrap_or_default()
    });
    let none = !std::fs::read_to_string(&settings).unwrap_or_default().contains("onboarding.");
    run.check("the card's state is never in the settings", none, || {
        std::fs::read_to_string(&settings).unwrap_or_default()
    });
}
