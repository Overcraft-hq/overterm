//! Every area's scenarios, an area a folder. The list of areas is the
//! issues'; a scenario is added in its area's own folder and changes nothing
//! here.

pub mod activity;
pub mod agents;
pub mod api;
pub mod app;
pub mod browser;
pub mod changes;
pub mod cli;
pub mod databases;
pub mod disk;
pub mod docker;
pub mod editor;
pub mod kubernetes;
pub mod look;
pub mod notes;
pub mod overgit;
pub mod previews;
pub mod simulator;
pub mod terminal;
pub mod terraform;
pub mod updates;
pub mod window;
pub mod window_more;

use crate::Scenario;

/// What runs by default, and what `default` names to the runner: every area
/// whose window is this app's, the timed one (`docker::perf`) left out — it
/// means nothing on CI's machines. The app's tests run these without a screen
/// on every system, and CI again in a real window (docs/rust.md, Scenarios);
/// each system keeps those it can run (`simulator` is the stand-in `xcrun` on
/// a Mac, `simulator::absent` elsewhere).
pub const DEFAULT: &str = "app,window,window_more,notes,api,look,browser,overgit,changes,\
                           databases,updates,simulator,docker::page,docker::engine,\
                           docker::project,docker::panel,docker::docker,docker::agents";

/// Every scenario there is, area by area.
pub fn all() -> Vec<Scenario> {
    [
        terminal::scenarios(),
        window::scenarios(),
        look::scenarios(),
        window_more::scenarios(),
        changes::scenarios(),
        overgit::scenarios(),
        editor::scenarios(),
        previews::scenarios(),
        agents::scenarios(),
        cli::scenarios(),
        updates::scenarios(),
        api::scenarios(),
        notes::scenarios(),
        databases::scenarios(),
        docker::scenarios(),
        kubernetes::scenarios(),
        terraform::scenarios(),
        activity::scenarios(),
        disk::scenarios(),
        browser::scenarios(),
        simulator::scenarios(),
        app::scenarios(),
    ]
    .concat()
}
