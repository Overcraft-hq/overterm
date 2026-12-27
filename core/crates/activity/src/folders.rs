//! Where processes work. Asking for it asks the disk, and one that is mounted
//! from a computer that is gone may not answer for minutes. So it is asked on
//! a thread of its own, which is there only while there is something to ask,
//! and nobody waits for it: a reading takes what is known by then.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;

use crate::process::Id;
use crate::snapshot::Folder;
use crate::system::System;

const SECOND: u64 = 1_000_000_000;
/// Later than this, the disk isn't answering.
const DEADLINE: u64 = SECOND / 5;
/// How long such a process isn't asked about again.
const SKIP: u64 = 60 * SECOND;
/// How long an answer holds.
const FRESH: u64 = 10 * SECOND;

pub(crate) struct Request {
    pub id: Id,
    /// An agent's: it moves between worktrees.
    pub always: bool,
}

#[derive(Default)]
struct State {
    known: HashMap<Id, (Folder, u64)>,
    waiting: VecDeque<Id>,
    asking: Option<(Id, u64)>,
    skipped: HashMap<Id, u64>,
    has_thread: bool,
    is_over: bool,
}

pub(crate) struct Folders {
    system: Arc<dyn System>,
    state: Arc<Mutex<State>>,
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Folders {
    pub fn new(system: Arc<dyn System>) -> Self {
        Self { system, state: Arc::default() }
    }

    /// What is known of each now. Those that aren't fresh are asked for, at
    /// most `most`, and are known at a later call.
    pub fn read(&self, requests: &[Request], most: usize) -> HashMap<Id, Folder> {
        let now = self.system.now().uptime;
        let mut state = lock(&self.state);
        let mut hangs = false;
        if let Some((id, _)) = state.asking.filter(|(_, since)| now > since + DEADLINE) {
            hangs = true;
            state.skipped.entry(id).or_insert(now + SKIP);
            state.known.insert(id, (Folder::NotAnswering, now));
            // Nothing comes from behind it.
            state.waiting.clear();
        }
        let mut found = HashMap::new();
        let mut asked = 0;
        for request in requests {
            let id = request.id;
            if let Some(until) = state.skipped.get(&id) {
                if now < *until {
                    found.insert(id, Folder::NotAnswering);
                    continue;
                }
                state.skipped.remove(&id);
                state.known.remove(&id);
            }
            if let Some((folder, at)) = state.known.get(&id) {
                found.insert(id, folder.clone());
                if !request.always && now < at + FRESH {
                    continue;
                }
            }
            let is_asked =
                state.asking.is_some_and(|(asking, _)| asking == id) || state.waiting.contains(&id);
            if !hangs && asked < most && !is_asked {
                state.waiting.push_back(id);
                asked += 1;
            }
        }
        if !hangs && !state.has_thread && !state.waiting.is_empty() {
            let (system, shared) = (self.system.clone(), self.state.clone());
            let thread = thread::Builder::new().name("activity folders".to_owned());
            state.has_thread = thread.spawn(move || ask(&*system, &shared)).is_ok();
        }
        found
    }

    pub fn keep(&self, live: &HashSet<Id>) {
        let mut state = lock(&self.state);
        state.known.retain(|id, _| live.contains(id));
        state.skipped.retain(|id, _| live.contains(id));
        state.waiting.retain(|id| live.contains(id));
    }

    /// Nothing is being asked: for tests, which wait for it.
    #[cfg(test)]
    pub fn is_quiet(&self) -> bool {
        !lock(&self.state).has_thread
    }
}

impl Drop for Folders {
    /// The thread ends after the one it is asking.
    fn drop(&mut self) {
        lock(&self.state).is_over = true;
    }
}

fn ask(system: &dyn System, shared: &Mutex<State>) {
    let mut state = lock(shared);
    while let Some(id) = state.waiting.pop_front().filter(|_| !state.is_over) {
        state.asking = Some((id, system.now().uptime));
        drop(state);
        let folder = system.folder(id);
        let now = system.now().uptime;
        state = lock(shared);
        state.asking = None;
        let folder = folder.map_or(Folder::Unknown, |path| Folder::Path(path.into()));
        // It has answered after all.
        state.skipped.remove(&id);
        state.known.insert(id, (folder, now));
    }
    state.has_thread = false;
}
