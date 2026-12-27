//! What the page reads the computer with, and changes it by.

use std::rc::Rc;
use std::sync::Arc;

use gpui::Entity;
use overterm_activity::beside::Sources;
use overterm_activity::open::OpenFiles;
use overterm_activity::system;
use overterm_info::Readings;
use overterm_platform::Platform;
use overterm_platform::process::Processes;

use crate::hands::Hands;
use crate::holding::Holding;

/// One for the app: every window's page has the same.
#[derive(Clone)]
pub struct Reads {
    pub(crate) readings: Entity<Readings>,
    /// What isn't read with the processes: launchd's jobs, and on a Mac what
    /// others listen on.
    pub(crate) sources: Arc<Sources>,
    pub(crate) files: OpenFiles,
    pub(crate) hands: Rc<dyn Hands>,
    pub(crate) holding: Entity<Holding>,
    /// A test's app, which opens and runs nothing of the system's.
    pub(crate) is_isolated: bool,
}

impl Reads {
    pub fn new(
        readings: Entity<Readings>,
        hands: impl Hands,
        holding: Entity<Holding>,
        platform: &Platform,
        processes: &Processes,
    ) -> Self {
        let sources = Arc::new(Sources::new(platform, processes));
        let files = OpenFiles::new(system::here());
        let is_isolated = platform.is_isolated();
        Self { readings, sources, files, hands: Rc::new(hands), holding, is_isolated }
    }
}
