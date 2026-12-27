//! What all servers share: the computer they run on, and how much patience
//! they get.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use overterm_platform::process::{Environment, Processes};

use crate::environment::Scratch;
use crate::find::{Launch, Places};
use crate::list::Spec;
use crate::{lock, watched};

/// How long things may take. The defaults are the app's; tests have less time.
#[derive(Debug, Clone)]
pub struct Limits {
    /// For an answer.
    pub answer: Duration,
    /// For `initialize`: some read a whole project before they say hello.
    pub start: Duration,
    /// A server that takes nothing from its stdin for so long is hung.
    pub hung: Duration,
    /// A server with no text open is ended after this.
    pub idle: Duration,
    /// For the answer to `shutdown`, and then for its end.
    pub farewell: Duration,
    /// One that ran this long and died isn't one that can't run here.
    pub proven: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            answer: Duration::from_secs(10),
            start: Duration::from_secs(60),
            hung: Duration::from_secs(30),
            idle: Duration::from_secs(5 * 60),
            farewell: Duration::from_secs(2),
            proven: Duration::from_secs(10 * 60),
        }
    }
}

/// After this many deaths a server is left alone.
const MOST_DEATHS: u32 = 2;

#[derive(Debug)]
pub(crate) struct Host {
    pub(crate) processes: Processes,
    pub(crate) environment: Environment,
    pub(crate) places: Places,
    /// With `/` between its names, a real path.
    pub(crate) home: String,
    pub(crate) scratch: Scratch,
    pub(crate) limits: Limits,
    /// Only programs that were set are started: a test, or an isolated run.
    pub(crate) is_guarded: bool,
    pub(crate) programs: Mutex<HashMap<String, Launch>>,
    pub(crate) terraform: Mutex<Option<PathBuf>>,
    found: Mutex<HashMap<&'static str, Launch>>,
    /// How often each one's servers died, and why the last did.
    deaths: Mutex<HashMap<&'static str, (u32, String)>>,
    is_over: AtomicBool,
}

impl Host {
    pub(crate) fn new(
        processes: Processes,
        environment: Environment,
        places: Places,
        home: &Path,
        scratch: Scratch,
    ) -> Self {
        Self {
            processes,
            environment,
            places,
            home: watched::real(&watched::slashed(home).unwrap_or_default()),
            scratch,
            limits: Limits::default(),
            is_guarded: false,
            programs: Mutex::default(),
            terraform: Mutex::default(),
            found: Mutex::default(),
            deaths: Mutex::default(),
            is_over: AtomicBool::new(false),
        }
    }

    /// Slow, the first time.
    pub(crate) fn launch(&self, spec: &Spec) -> Option<Launch> {
        let set = lock(&self.programs).get(spec.id).cloned();
        if let Some(set) = set {
            // One of npm's for Windows is a script, as a found one is.
            let mut launch = self.places.launch(&set.program)?;
            launch.arguments.extend(set.arguments);
            return Some(launch);
        }
        if self.is_guarded {
            return None;
        }
        let known = lock(&self.found).get(spec.id).cloned();
        if let Some(known) = known.filter(|known| known.program.is_file()) {
            return Some(known);
        }
        let launch = self.places.find(spec)?;
        lock(&self.found).insert(spec.id, launch.clone());
        Some(launch)
    }

    /// Why no other is started, if that is so.
    pub(crate) fn given_up(&self, spec: &Spec) -> Option<String> {
        let deaths = lock(&self.deaths);
        let (_, why) = deaths.get(spec.id).filter(|(deaths, _)| *deaths >= MOST_DEATHS)?;
        Some(why.clone())
    }

    pub(crate) fn count_death(&self, spec: &Spec, ran: Duration, why: &str) {
        let mut deaths = lock(&self.deaths);
        let (deaths, last) = deaths.entry(spec.id).or_default();
        if ran >= self.limits.proven {
            *deaths = 0;
        }
        *deaths += 1;
        why.clone_into(last);
    }

    pub(crate) fn forgive(&self, id: &str) {
        lock(&self.deaths).remove(id);
        lock(&self.found).remove(id);
    }

    pub(crate) fn is_over(&self) -> bool {
        self.is_over.load(Ordering::Acquire)
    }

    pub(crate) fn end(&self) {
        self.is_over.store(true, Ordering::Release);
    }
}
