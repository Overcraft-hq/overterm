//! What the app knows that a reading needs: which pane is which, and what its
//! other features hold. The app makes it anew when it changes, and a reading
//! takes it whole.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::Arc;

use jiff::Timestamp;

use crate::agent::Agent;
use crate::command::Masker;
use crate::left_behind::AgentRun;
use crate::origin::Run;
use crate::process::Id;
use crate::sockets::Protocol;
use crate::text;

/// A tab, by the number the app gives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TabId(pub u64);

/// A tab's title: often the command that runs in it, so nothing but a
/// masked one can be said.
#[derive(Clone, PartialEq, Eq, Hash, Default)]
pub struct Title(Arc<str>);

impl Title {
    pub fn masked(text: &str, masker: &dyn Masker) -> Self {
        Self(text::title(masker, text).into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// `“web”`.
    pub(crate) fn quoted(&self) -> String {
        format!("“{}”", self.0)
    }
}

impl fmt::Debug for Title {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.0, f)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Tab {
    pub id: TabId,
    pub title: Title,
    /// The checkout its sidebar shows, and that one's branch.
    pub checkout: Option<String>,
    pub branch: Option<String>,
    /// The name of the repository, where it is known.
    pub repository: Option<String>,
    /// The agent it was opened for; one typed into it is found in its tree.
    pub agent: Option<Agent>,
    /// Since when its agent waits for the person.
    pub waiting: Option<Timestamp>,
    /// Which of these are `None` because nobody can tell.
    pub unknown: Unknown,
}

/// What isn't known of a tab, and so isn't said to be nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Unknown {
    /// Its checkout, and with it the branch and the repository.
    pub checkout: bool,
    pub agent: bool,
    pub waiting: bool,
}

impl Tab {
    pub fn new(id: TabId, title: Title) -> Self {
        Self {
            id,
            title,
            checkout: None,
            branch: None,
            repository: None,
            agent: None,
            waiting: None,
            unknown: Unknown::default(),
        }
    }
}

/// One terminal pane.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Pane {
    /// Its `OVERTERM_TAB_ID`, which what leaves its tree still carries.
    pub tag: Arc<str>,
    pub tab: TabId,
    /// What was started in it: a `login`, or the shell itself. Its tree is
    /// everything below.
    pub root: Option<Id>,
    /// Its terminal's device, as its processes have it. Without one, the
    /// root's.
    pub terminal: Option<u64>,
}

/// A pane that was closed: what still carries its tag was left by it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Retired {
    pub tag: Arc<str>,
    pub tab: TabId,
    pub title: Title,
    pub checkout: Option<String>,
    pub agent: Option<Agent>,
    /// What wasn't known of its tab then.
    pub unknown: Unknown,
    pub closed: Timestamp,
}

/// A port that a running container publishes on this computer.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Published {
    pub container: String,
    /// Its Compose project, when it has one.
    pub project: Option<String>,
    /// As Docker writes it: `0.0.0.0`, `127.0.0.1`, `::`, or nothing.
    pub address: String,
    pub port: u16,
    pub protocol: Protocol,
}

/// A port-forward that Overterm started: its socket is the forward's, not a
/// tab's.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Forward {
    /// `None` while it starts again.
    pub pid: Option<u32>,
    pub port: u16,
    /// `svc/api`.
    pub target: String,
    /// The tab it was started from.
    pub tab: Option<TabId>,
    pub https: bool,
}

/// The near end of a database's ssh.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Tunnel {
    pub pid: u32,
    pub port: u16,
    /// The connection's name.
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Context {
    pub panes: Vec<Pane>,
    /// In the order their strips show them, window after window.
    pub tabs: Vec<Tab>,
    /// Every checkout that is known: the tabs' and their worktrees.
    pub checkouts: Vec<String>,
    /// Overterm's own process. What it started, but for the panes, is its
    /// helpers.
    pub app: u32,
    /// This run, as its panes carry it.
    pub run: Option<Run>,

    pub published: Vec<Published>,
    pub forwards: Vec<Forward>,
    pub tunnels: Vec<Tunnel>,
    /// The port agents reach Overterm by.
    pub bridge_port: Option<u16>,
    /// What Overterm started that says of itself what it is.
    pub registered: HashMap<Id, String>,

    /// Ask macOS whose service a process is.
    pub app_services: bool,
    /// The bundles of the apps that run, by pid: an app whose file was
    /// deleted is known by it. macOS only.
    pub running_apps: HashMap<u32, String>,

    /// Closed panes, oldest first.
    pub retired: Vec<Retired>,
    /// The agents that ran in a pane still open and ended.
    pub agent_runs: Vec<AgentRun>,
    /// What Activity stopped, what it put in the background, and what the
    /// person said to keep.
    pub stopped: HashSet<Id>,
    pub background: HashSet<Id>,
    pub kept: HashSet<Id>,
}

impl Context {
    pub fn new(app: u32) -> Self {
        Self { app, app_services: true, ..Self::default() }
    }

    pub fn tab(&self, id: TabId) -> Option<&Tab> {
        self.tabs.iter().find(|tab| tab.id == id)
    }

    pub fn pane(&self, tag: &str) -> Option<&Pane> {
        self.panes.iter().find(|pane| *pane.tag == *tag)
    }

    /// The checkouts that a tab shows.
    pub fn open_checkouts(&self) -> HashSet<&str> {
        self.tabs.iter().filter_map(|tab| tab.checkout.as_deref()).collect()
    }

    /// The nearest checkout that `folder` is in.
    pub fn checkout_of(&self, folder: &str) -> Option<&str> {
        self.checkouts
            .iter()
            .map(String::as_str)
            .filter(|checkout| text::is_inside(folder, checkout))
            .max_by_key(|checkout| checkout.len())
    }
}
