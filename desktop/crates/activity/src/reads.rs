//! What the page reads the computer with.

use std::sync::Arc;

use gpui::Entity;
use overterm_activity::beside::Sources;
use overterm_activity::open::OpenFiles;
use overterm_activity::system;
use overterm_info::Readings;
use overterm_platform::Platform;
use overterm_platform::process::Processes;

/// One for the app: every window's page has the same.
#[derive(Clone)]
pub struct Reads {
    pub(crate) readings: Entity<Readings>,
    /// What isn't read with the processes: launchd's jobs, and on a Mac what
    /// others listen on.
    pub(crate) sources: Arc<Sources>,
    pub(crate) files: OpenFiles,
}

impl Reads {
    pub fn new(readings: Entity<Readings>, platform: &Platform, processes: &Processes) -> Self {
        let sources = Arc::new(Sources::new(platform, processes));
        Self { readings, sources, files: OpenFiles::new(system::here()) }
    }
}
