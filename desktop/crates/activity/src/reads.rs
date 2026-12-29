//! What the page reads the computer with, and changes it by.

use std::rc::Rc;
use std::sync::Arc;

use gpui::{App, AppContext as _, Entity};
use overterm_activity::beside::Sources;
use overterm_activity::open::OpenFiles;
use overterm_activity::sampler::Sampler;
use overterm_activity::system;
use overterm_info::Readings;
use overterm_platform::process::Processes;
use overterm_platform::{Folder, Platform};

use crate::filters::Filters;
use crate::hands::Hands;
use crate::holding::Holding;
use crate::pills::Pills;
use crate::watching::Watching;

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
    pub(crate) filters: Entity<Filters>,
    pub(crate) watching: Entity<Watching>,
    pub(crate) pills: Entity<Pills>,
    /// The person's folder, which an agent is told as `~`.
    pub(crate) home: String,
    /// A test's app, which opens and runs nothing of the system's.
    pub(crate) is_isolated: bool,
}

impl Reads {
    /// How many of those run still that the agents of a tab left, as far as was read.
    pub fn left_in(&self, tab: overterm_activity::context::TabId, cx: &App) -> usize {
        let read = self.readings.read(cx).sampler().latest();
        read.map_or(0, |read| self.holding.read(cx).left_in(tab, &read))
    }

    pub fn new(
        readings: Entity<Readings>,
        hands: impl Hands,
        holding: Entity<Holding>,
        platform: &Platform,
        processes: &Processes,
        cx: &mut App,
    ) -> Self {
        let sources = Arc::new(Sources::new(platform, processes));
        let files = OpenFiles::new(system::here());
        let is_isolated = platform.is_isolated();
        let home = platform.folders().path(Folder::Home).to_string_lossy().into_owned();
        let filters = cx.new(|cx| Filters::open(platform, cx));
        let (hands, watching) = (Rc::new(hands), cx.new(|_| Watching::default()));
        let pills = cx.new(|cx| Pills::new(readings.clone(), cx));
        Self {
            readings,
            sources,
            files,
            hands,
            holding,
            filters,
            watching,
            pills,
            home,
            is_isolated,
        }
    }

    /// The app's, for whoever else asks of the computer.
    pub fn sampler(&self, cx: &App) -> Sampler {
        self.readings.read(cx).sampler().clone()
    }

    pub fn sources(&self) -> &Arc<Sources> {
        &self.sources
    }
}
