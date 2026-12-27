//! What the page reads the disk with. Each says that something is new on
//! whichever thread has it; the pages hear of it here, on the interface's.

use std::path::PathBuf;
use std::sync::Arc;

use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui::{App, AppContext as _, Entity, Task};
use overterm_disk::census::Census;
use overterm_disk::git::{self, Program};
use overterm_disk::guard::Guard;
use overterm_disk::meter::Meter;
use overterm_disk::sources::Source;
use overterm_git::program::Git;
use overterm_platform::process::Processes;
use overterm_platform::{Folder, Platform};

/// One for the app: every window's page has the same.
#[derive(Clone)]
pub struct Reads {
    pub(crate) census: Census,
    pub(crate) meter: Meter,
    pub(crate) guard: Guard,
    pub(crate) git: Option<Git>,
    pub(crate) home: PathBuf,
    /// Disk's own files.
    pub(crate) kept: PathBuf,
    /// Notified after each piece of news.
    pub(crate) news: Entity<News>,
}

pub(crate) struct News {
    _hearing: Task<()>,
}

const FOLDER: &str = "Disk";

impl Reads {
    pub fn new(platform: &Platform, processes: &Processes, cx: &mut App) -> Self {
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
        Self {
            census: Census::new(&home, classes, wake()),
            meter: Meter::of_tools(&home, sources(platform, processes), wake()),
            guard: Guard::new(platform, wake()),
            git: Git::new(processes, &environment),
            kept: folders.path(Folder::Support).join(FOLDER),
            home,
            news,
        }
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
