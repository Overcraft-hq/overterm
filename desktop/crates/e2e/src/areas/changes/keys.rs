//! `?` on the changes and on a review (docs/vocabulary.md: every page's `?` is one sheet of
//! its keys, grouped; Swift's `ReviewKey`): it lists the keys, and any key puts it away.

use std::time::Duration;

use crate::areas::overgit::repository::Repository;
use crate::{Drive, Given, Run, Scenario};

const SOON: Duration = Duration::from_secs(15);

pub fn scenario() -> Scenario {
    Scenario::new("? lists the keys of the changes and of a review", steps).given(given)
}

fn given(given: &mut Given) -> Result<(), String> {
    let repository = Repository::new(given, &["Start"])?;
    repository.write("Start.txt", "Start\nmore\n")?;
    given.keep(repository);
    Ok(())
}

fn shows(drive: &mut dyn Drive, id: &str) -> bool {
    drive.view().find(id).is_some()
}

fn steps(run: &mut Run<'_>) {
    let _ = run.drive().press("icon.review");
    let _ = run.eventually(SOON, |drive: &mut dyn Drive| shows(drive, "review.file.Start.txt"));
    let _ = run.drive().key("?");
    let listed = run.eventually(SOON, |drive: &mut dyn Drive| {
        let view = drive.view();
        view.find("review.keys.n").is_some_and(|it| it.text == "Next change in the file")
    });
    let view = run.view();
    run.check("? over a review lists its keys", listed, || view.to_string());
    let _ = run.drive().key("j");
    let away = run.eventually(SOON, |drive: &mut dyn Drive| !shows(drive, "review.keys"));
    let view = run.view();
    run.check("…and any key puts them away", away, || view.to_string());
    let _ = run.drive().press("icon.review");

    let _ = run.drive().press("icon.changes");
    let _ = run.eventually(SOON, |drive: &mut dyn Drive| shows(drive, "changes.keysButton"));
    let _ = run.drive().press("changes.keysButton");
    let listed = run.eventually(SOON, |drive: &mut dyn Drive| {
        let view = drive.view();
        view.find("changes.keys.s").is_some_and(|it| it.text.starts_with("Stage the file"))
    });
    let view = run.view();
    run.check("the changes' Keys button lists theirs", listed, || view.to_string());
    let _ = run.drive().press("changes.keysButton");
    let away = run.eventually(SOON, |drive: &mut dyn Drive| !shows(drive, "changes.keys"));
    let view = run.view();
    run.check("…and again puts them away", away, || view.to_string());
}
