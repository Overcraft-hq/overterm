//! Off the Mac there is no simulator: the window has no phone.

use crate::{Run, Scenario, System};

pub fn scenario() -> Scenario {
    Scenario::new("Off the Mac the window has no simulator", steps)
        .only(&[System::Linux, System::Windows])
}

fn steps(run: &mut Run<'_>) {
    let view = run.view();
    let none = view.find("icon.simulator").is_none();
    run.check("the window has no phone", none, || view.to_string());
}
