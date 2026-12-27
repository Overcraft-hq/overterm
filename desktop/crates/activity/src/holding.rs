//! What is remembered of processes as long as the app runs, and written down
//! where it must outlive the app's end: which were stopped or put in the
//! background from here, which the person said to keep, and what the panes and
//! the agents that are gone left. One for the app, whether a page shows or not.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use gpui::Context;
use jiff::Timestamp;
use overterm_activity::context::{self, Pane, Tab};
use overterm_activity::held::Held;
use overterm_activity::kept::{Record, Records};
use overterm_activity::left_behind::Ledger;
use overterm_activity::process::Id;
use overterm_activity::sampler::Sampler;
use overterm_activity::signal::Aim;
use overterm_activity::snapshot::Snapshot;
use overterm_activity::system;
use overterm_platform::{Folder, Platform};

/// The app people have now has it by this name too, in a folder of its own.
const FILE: &str = "activity-identities.json";

/// It notifies whoever observes it when the person kept another process.
#[derive(Default)]
pub struct Holding {
    pub(crate) held: Held,
    /// When each was asked to stop. It was only just: Force Quit doesn't ask
    /// whether to try that first.
    asked: HashMap<Id, Instant>,
    /// The person quits and wants these stopped still.
    pub(crate) stays: HashSet<Id>,
    ledger: Ledger,
    /// The last reading that the ledger has.
    last: u64,
    /// A test may have none.
    file: Option<Filed>,
}

struct Filed {
    records: Arc<Mutex<Records>>,
    /// What is to be in it: the last to write writes the latest.
    next: Arc<Mutex<Record>>,
    now: Record,
    /// What an earlier run left was looked for.
    is_restored: bool,
}

fn lock<T>(it: &Mutex<T>) -> MutexGuard<'_, T> {
    it.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Filed {
    fn open(path: PathBuf) -> Self {
        let records = Records::open(path, system::here().constants().boot);
        let (records, next) = (Arc::new(Mutex::new(records)), Arc::default());
        Self { records, next, now: Record::default(), is_restored: false }
    }

    /// Writes the latest. It blocks.
    fn write(records: &Mutex<Records>, next: &Mutex<Record>) {
        let records = lock(records);
        let next = lock(next).clone();
        if let Err(error) = records.write(&next) {
            eprintln!("overterm: {FILE} couldn't be written: {error}");
        }
    }
}

impl Holding {
    const RECENT: Duration = Duration::from_secs(120);

    /// Reads the file, which blocks: once, as the app starts.
    pub fn open(platform: &Platform) -> Self {
        let folder = platform.folders().path(Folder::Support);
        Self { file: Some(Filed::open(folder.join(FILE))), ..Self::default() }
    }

    pub(crate) fn asked(&mut self, id: Id) {
        self.asked.retain(|_, at| at.elapsed() < Self::RECENT);
        self.asked.insert(id, Instant::now());
    }

    pub(crate) fn was_asked(&self, id: Id) -> bool {
        self.asked.get(&id).is_some_and(|at| at.elapsed() < Self::RECENT)
    }

    /// Everything that is stopped from here, a tree's parents first.
    pub(crate) fn members(&self) -> Vec<(Aim, String)> {
        let all = self.held.suspensions().iter();
        all.flat_map(|it| it.members.iter().cloned()).collect()
    }

    /// Changes something of it, and has it written if that is to outlive the app.
    pub(crate) fn changes<R>(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let kept = self.ledger.kept().len();
        let changed = change(self);
        if self.ledger.kept().len() != kept {
            cx.notify();
        }
        let now = self.record();
        if let Some(file) = self.file.as_mut().filter(|it| it.now != now) {
            lock(&file.next).clone_from(&now);
            file.now = now;
            let (records, next) = (file.records.clone(), file.next.clone());
            let write = async move { Filed::write(&records, &next) };
            cx.background_executor().spawn(write).detach();
        }
        changed
    }

    fn record(&self) -> Record {
        let kept = self.ledger.kept().iter().copied().collect();
        Record { kept, stopped: self.held.stopped().into_iter().collect() }
    }

    /// Takes a reading, whoever wanted it: which agents ended with it, what went
    /// on by itself or ended and so isn't held any more.
    pub fn reads(&mut self, snapshot: &Snapshot, cx: &mut Context<Self>) {
        self.changes(cx, |it| {
            if snapshot.demand.everything {
                it.restore(snapshot);
                it.held.observe(&snapshot.table, snapshot.now.clock);
            }
            if snapshot.number > it.last {
                it.last = snapshot.number;
                let _ended = it.ledger.observe(snapshot, Sampler::EVERY);
            }
        });
    }

    /// Of what an earlier run wrote, what is so still. What that one stopped is
    /// held as if this one had: Resume All lets it go on, and it is asked about
    /// at the end.
    fn restore(&mut self, snapshot: &Snapshot) {
        let Some(file) = self.file.as_mut().filter(|it| !it.is_restored) else { return };
        // It is being written: at the next reading, then.
        let Ok(mut records) = file.records.try_lock() else { return };
        let Record { kept, stopped } = records.restore(&snapshot.table);
        drop(records);
        file.is_restored = true;
        self.ledger.keep(kept);
        for id in stopped {
            let path = snapshot.program(id).and_then(|it| it.path.clone());
            let one = (Aim::new(id, path), snapshot.name(id).to_owned());
            self.held.suspended(vec![one], snapshot.now.clock);
        }
    }

    /// The person wants it: it isn't left behind, for as long as it runs.
    pub(crate) fn keep(&mut self, ids: &[Id]) {
        self.ledger.keep(ids.iter().copied());
    }

    /// A pane is gone, for good. What runs on with its name was left by it.
    /// `tab`: as it was when it had the pane.
    pub fn retire(&mut self, pane: &Pane, tab: Tab) {
        let was = context::Context { tabs: vec![tab], ..context::Context::default() };
        self.ledger.retire(pane, &was, Timestamp::now());
    }

    /// Its part of what a reading has to know.
    pub fn fill(&self, context: &mut context::Context) {
        self.ledger.fill(context);
    }

    /// The app is gone in a moment: written at once.
    pub(crate) fn quits(&mut self) {
        let mut now = self.record();
        now.stopped.retain(|it| self.stays.contains(it));
        if let Some(file) = &self.file {
            *lock(&file.next) = now;
            Filed::write(&file.records, &file.next);
        }
    }
}
