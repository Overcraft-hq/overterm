//! What the page reads the disk with. Each says that something is new on
//! whichever thread has it; the pages hear of it here, on the interface's.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui::{App, AppContext as _, Entity, Task};
use overterm_activity::sampler::Sampler;
use overterm_disk::agents;
use overterm_disk::caches::Places;
use overterm_disk::census::Census;
use overterm_disk::cleaner::Cleaner;
use overterm_disk::git::{self, Program};
use overterm_disk::guard::Guard;
use overterm_disk::meter::Meter;
use overterm_disk::snapshots::{self, Snapshots};
use overterm_disk::sources::Source;
use overterm_disk::system::Os;
use overterm_git::program::Git;
use overterm_platform::process::Processes;
use overterm_platform::{Folder, Platform};

use crate::around::{Around, Here};
use crate::compared::Histories;
use crate::full::Full;
use crate::grown::Kept;
use crate::room::{Room, room};

/// Also `true` where it isn't known.
pub(crate) type Production = Arc<dyn Fn(&Path) -> bool + Send + Sync>;

/// One for the app: every window's page has the same.
#[derive(Clone)]
pub struct Reads {
    pub(crate) census: Census,
    /// Of the tools' caches, and of what the agents keep.
    pub(crate) meter: Meter,
    pub(crate) agents: Meter,
    pub(crate) guard: Guard,
    /// The app's: it knows the tabs of every window.
    pub(crate) sampler: Sampler,
    pub(crate) git: Option<Git>,
    /// What a rule asks of git. Without one there are no classes, and nothing
    /// of a checkout goes.
    pub(crate) classes: Arc<dyn git::Git>,
    /// The only one here that takes anything away.
    pub(crate) cleaner: Arc<Cleaner>,
    pub(crate) around: Arc<dyn Around>,
    /// Whether a checkout is production, or may be. It reads that.
    pub(crate) production: Production,
    pub(crate) home: PathBuf,
    pub(crate) downloads: PathBuf,
    /// Disk's own files.
    pub(crate) kept: PathBuf,
    pub(crate) histories: Histories,
    pub(crate) checkpoints: Kept,
    /// Asks the system for its snapshots, and waits. `None` where nobody may.
    pub(crate) snapshots: Option<Arc<dyn Fn() -> Snapshots + Send + Sync>>,
    pub(crate) room: Entity<Room>,
    pub(crate) full: Full,
    /// Notified after each piece of news.
    pub(crate) news: Entity<News>,
}

pub(crate) struct News {
    _hearing: Task<()>,
}

const FOLDER: &str = "Disk";

impl Reads {
    /// `sampler`: the app's, for what runs in a folder that is about to go, and
    /// for the tabs that agents ask from.
    pub fn new(
        platform: &Platform,
        processes: &Processes,
        sampler: Sampler,
        production: impl Fn(&Path) -> bool + Send + Sync + 'static,
        cx: &mut App,
    ) -> Self {
        // Room for one: more news before that was heard is the same news.
        let (tell, mut told) = mpsc::channel(1);
        let wake = || {
            let tell = tell.clone();
            move || drop(tell.clone().try_send(()))
        };
        let news = cx.new(|cx| News {
            _hearing: cx.spawn(async move |this, cx| {
                while told.next().await.is_some() {
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        return;
                    }
                }
            }),
        });
        let folders = platform.folders();
        let home = folders.path(Folder::Home).to_owned();
        let environment = platform.environment();
        let classes = Program::new(processes, &environment);
        let classes = classes.map(|it| Arc::new(it) as Arc<dyn git::Git>);
        let is_isolated = platform.is_isolated();
        let git = Git::new(processes, &environment);
        let named = |name| environment.get(name).map(PathBuf::from).filter(|it| it.is_absolute());
        let agents = agents::Kept {
            claude: Some(named("CLAUDE_CONFIG_DIR").unwrap_or_else(|| home.join(".claude")))
                .map(|it| it.join("projects")),
            codex: Some(named("CODEX_HOME").unwrap_or_else(|| home.join(".codex")))
                .map(|it| it.join("sessions")),
        };
        // They are the computer's: a test's app has no other to ask about.
        let snapshots = (!is_isolated).then(|| {
            let (processes, environment) = (processes.clone(), environment.clone());
            let tmutil = Path::new("/usr/bin/tmutil");
            let read = move || snapshots::read(&processes, &environment, tmutil);
            Arc::new(read) as Arc<dyn Fn() -> Snapshots + Send + Sync>
        });
        let places = Places::of(Os::HERE, &home, &environment);
        let around =
            Here { sampler: sampler.clone(), environment, home: home.clone(), is_isolated };
        Self {
            census: Census::new(&home, classes.clone(), wake()),
            classes: classes.unwrap_or_else(|| Arc::new(NoGit)),
            cleaner: Arc::new(Cleaner::new(platform)),
            around: Arc::new(around),
            production: Arc::new(production),
            meter: Meter::of_tools(&home, places, sources(platform, processes), wake()),
            agents: Meter::of_agents(agents, wake()),
            guard: Guard::new(platform, wake()),
            histories: Histories::default(),
            checkpoints: Kept::default(),
            snapshots,
            room: room(cx),
            full: Full::default(),
            sampler,
            git,
            kept: folders.path(Folder::Support).join(FOLDER),
            downloads: folders.path(Folder::Downloads).to_owned(),
            home,
            news,
        }
    }
}

/// There is none on this computer: it says nothing of any folder.
struct NoGit;

impl git::Git for NoGit {
    fn folders(&self, _: &Path) -> Option<HashSet<String>> {
        None
    }

    fn tracks_in(&self, _: &Path, _: &[String]) -> Option<HashSet<String>> {
        None
    }

    fn ignores(&self, _: &Path, _: &[String]) -> Option<HashSet<String>> {
        None
    }
}

/// The rows of Tools that aren't caches of a tool's own folder.
#[cfg(target_os = "macos")]
fn sources(platform: &Platform, processes: &Processes) -> Vec<Box<dyn Source>> {
    use overterm_disk::simulators::Simulators;
    // The simulators are the computer's: a test's app has no other to ask about.
    if platform.is_isolated() {
        return Vec::new();
    }
    let home = platform.folders().path(Folder::Home);
    let environment = platform.environment();
    let xcrun = PathBuf::from("/usr/bin/xcrun");
    vec![Box::new(Simulators::new(processes, &environment, xcrun, home))]
}

#[cfg(not(target_os = "macos"))]
fn sources(_: &Platform, _: &Processes) -> Vec<Box<dyn Source>> {
    Vec::new()
}
