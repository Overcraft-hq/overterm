//! The iOS simulator as the app has a part in it: where simctl is, whether
//! Xcode's frameworks may be opened, and the setting that turns it off. On a
//! Mac only; elsewhere the window has no phone.

use std::rc::Rc;

use gpui::{Context, Entity, Window};
use overterm_platform::Folder;
use overterm_platform::Platform;
use overterm_platform::process::Processes;
use overterm_simulator::simctl::Simctl;
use overterm_simulator_view::{Reach, Wishes};
use overterm_window::{Panel, Workspace};

use crate::settings::Settings;

/// The column, or none off the Mac. An isolated run gets only the stand-in
/// its harness handed, and never Xcode's frameworks.
pub fn panel(
    platform: &Platform,
    processes: &Processes,
    settings: &Entity<Settings>,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> Option<Rc<dyn Panel>> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    // A folder of this run's own, where a screenshot is written for a moment.
    let scratch = platform
        .folders()
        .path(Folder::Temporary)
        .join(format!("simulator-{}", std::process::id()));
    let simctl = std::fs::create_dir_all(&scratch)
        .ok()
        .and_then(|()| Simctl::find(processes, platform, scratch));
    let live = (!platform.is_isolated()).then(|| (processes.clone(), platform.environment()));
    let settings = settings.clone();
    let wishes =
        move |cx: &gpui::App| Wishes { is_on: settings.read(cx).is_on("browser.simulator") };
    let panel = overterm_simulator_view::panel(Reach { simctl, live }, wishes, window, cx)?;
    Some(Rc::new(panel))
}
