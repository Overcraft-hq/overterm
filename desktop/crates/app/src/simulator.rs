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
    let simctl = simctl(platform, processes);
    let live = (!platform.is_isolated()).then(|| (processes.clone(), platform.environment()));
    let settings = settings.clone();
    let wishes = move |cx: &gpui::App| {
        let settings = settings.read(cx);
        Wishes {
            is_on: settings.is_on("browser.simulator"),
            // Masked unless turned off: one that has no value masks.
            mask_screenshots: settings
                .value("browser.agentScreenshotMasking")
                .and_then(|it| it.as_bool())
                != Some(false),
        }
    };
    let home = platform.folders().path(Folder::Home).to_owned();
    let reach = Reach { simctl, live, home, isolated: platform.is_isolated() };
    let panel = overterm_simulator_view::panel(reach, wishes, window, cx)?;
    Some(Rc::new(panel))
}

/// simctl, where there is one: off the Mac none, in an isolated run only the
/// stand-in it was handed. Its screenshots go to a folder of this run's own.
pub fn simctl(platform: &Platform, processes: &Processes) -> Option<Simctl> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let scratch = platform
        .folders()
        .path(Folder::Temporary)
        .join(format!("simulator-{}", std::process::id()));
    std::fs::create_dir_all(&scratch).ok()?;
    Simctl::find(processes, platform, scratch)
}
