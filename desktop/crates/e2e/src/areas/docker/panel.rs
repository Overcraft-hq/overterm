//! Swift's `dockerPanelFailureChecks` and the rail's panel with the right slot
//! (docs/scenarios/169-docker.md): what runs listed in the rail, a container
//! pressed there opening in the one right slot, its tabs there, a crash seen
//! while watched said on its row.

use std::time::Duration;

use overterm_fakes::docker::FakeEngine;

use super::engine::{engine, shop, text};
use crate::{Drive, Given, Run, Scenario};

pub fn scenario() -> Scenario {
    Scenario::new("The rail's Docker panel opens a container in the right slot", steps)
        .given(given)
}

fn given(given: &mut Given) -> Result<(), String> {
    engine(given, shop())
}

fn steps(run: &mut Run<'_>) {
    let Some(engine) = run.fake::<FakeEngine>() else {
        return run.check("its engine is there", false, String::new);
    };
    let _ = run.drive().press("icon.docker-panel");
    let listed = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        drive.view().find("docker.panel.r1").is_some()
    });
    let view = run.view();
    run.check("the rail's panel lists what runs", listed, || view.to_string());

    let _ = run.drive().press("docker.panel.r1");
    let slot = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        let view = drive.view();
        view.find("aside.docker-container").is_some()
            && text(&view, "docker.slot.detail").as_deref() == Some("docker.container.r1")
    });
    let view = run.view();
    run.check("a container pressed opens in the right slot", slot, || view.to_string());
    let picked = view.find("docker.panel.r1").is_some_and(|it| it.is("selected"));
    run.check("its row says the slot shows it", picked, || view.to_string());

    let _ = run.drive().press("docker.slot.tab.events");
    let view = run.view();
    let on = view.find("docker.slot.tab.events").is_some_and(|it| it.is("selected"));
    run.check("its tabs are there in the slot", on, || view.to_string());

    engine.set_state("r1", "dead");
    engine.emit("container", "die", "r1");
    let kept = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        text(&drive.view(), "docker.slot.events").is_some_and(|it| it.contains("Died"))
    });
    let view = run.view();
    run.check("what the engine says of it comes to the slot", kept, || view.to_string());
    let said = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        text(&drive.view(), "docker.panel.r1").is_some_and(|it| it.contains("cache, "))
    });
    let view = run.view();
    run.check("the crash seen while watched is said on its row", said, || view.to_string());
}
