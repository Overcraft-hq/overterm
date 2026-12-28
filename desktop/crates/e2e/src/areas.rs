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
