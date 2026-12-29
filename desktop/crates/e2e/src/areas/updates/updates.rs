//! Swift's `updatesScenario`, the parts the Rust app keeps
//! (docs/scenarios/181-updates.md), against a stand-in for GitHub's releases on
//! the loopback — never GitHub: Settings ▸ About says the version, Check for
//! Updates asks the stand-in for the preview's releases, a newer one is said
//! there and as a chip in the strip, and the chip opens About.

use std::time::Duration;

use overterm_fakes::updates::FakeReleases;

use crate::{Drive, Given, Run, Scenario, View};

pub fn scenario() -> Scenario {
    Scenario::new("A newer preview is found, said in About and the strip, and nothing installed", steps)
        .given(given)
}

const NEWER: &str = "9.0.0-preview.1";

fn given(given: &mut Given) -> Result<(), String> {
    let asset = |name: &str| {
        format!(r#"{{"name":"{name}","browser_download_url":"https://example.invalid/{name}","size":3}}"#)
    };
    let assets = [
        format!("Overterm-Preview-{NEWER}-arm64.dmg"),
        "Overterm-9.0.0~preview.1-x86_64.AppImage".to_owned(),
        "overterm_9.0.0~preview.1_amd64.deb".to_owned(),
        format!("Overterm-{NEWER}-x64-setup.exe"),
    ];
    let assets: Vec<String> = assets.iter().map(|it| asset(it)).collect();
    let list = format!(
        r#"[{{"tag_name":"v1.99.0","prerelease":false,"assets":[]}},{{"tag_name":"preview-v{NEWER}","prerelease":true,"html_url":"https://example.invalid/r","assets":[{}]}}]"#,
        assets.join(",")
    );
    let releases = FakeReleases::start(list).map_err(|it| format!("the stand-in: {it}"))?;
    given.hand("OVERTERM_UPDATE_PORT", releases.port().to_string())?;
    given.keep(releases);
    Ok(())
}

fn text(view: &View, id: &str) -> String {
    view.find(id).map(|it| it.text.clone()).unwrap_or_default()
}

fn steps(run: &mut Run<'_>) {
    let Some(releases) = run.fake::<FakeReleases>() else {
        return run.check("the stand-in is there", false, String::new);
    };
    let _ = run.drive().press("icon.settings");
    let _ = run.drive().press("settings.section.about");
    run.drive().settle(Duration::from_millis(200));
    let view = run.view();
    let version = text(&view, "about.version");
    run.check("Settings ▸ About says the version", version.starts_with("Overterm Preview "), || {
        view.to_string()
    });
    // A start that checked already has its answer; else it is asked for here.
    if view.find("about.Check for Updates").is_some() {
        let pressed = run.drive().press("about.Check for Updates");
        run.check("Check for Updates is pressed", pressed.is_ok(), || format!("{pressed:?}"));
    }
    let found = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        text(&drive.view(), "about.said").contains(&format!("{NEWER} is available"))
    });
    let view = run.view();
    run.check("a newer preview is said in About", found, || view.to_string());
    let asked = releases.asked();
    let wanted = "/repos/Overcraft-hq/overterm/releases?per_page=30";
    run.check(
        "the preview's releases are asked for, of the stand-in alone",
        !asked.is_empty() && asked.iter().all(|it| it == wanted),
        || format!("{asked:?}"),
    );
    run.check("the release's page is offered", view.find("about.Release Page").is_some(), || {
        view.to_string()
    });
    let chip = text(&view, "notice.update");
    run.check("the strip says it", chip == format!("Overterm Preview {NEWER}"), || {
        view.to_string()
    });
    // Nothing downloaded or opened by itself: the only request was the list.
    run.check("nothing is downloaded by itself", asked.len() == 1, || format!("{asked:?}"));

    // The page put away, the chip brings it back at About.
    let _ = run.drive().press("icon.settings");
    run.drive().settle(Duration::from_millis(100));
    let view = run.view();
    let hidden = view.find("page.settings").is_none();
    run.check("the settings page is put away", hidden, || view.to_string());
    let pressed = run.drive().press("notice.update");
    run.check("the chip is pressed", pressed.is_ok(), || format!("{pressed:?}"));
    let shown = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        text(&drive.view(), "settings.section") == "About"
    });
    let view = run.view();
    run.check("the chip opens Settings ▸ About", shown, || view.to_string());
}
