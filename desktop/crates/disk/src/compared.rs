//! A folder's readings against an earlier one of it. One keeps them for all
//! windows: a reading is compared once, however often its rows are made.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::SystemTime;

use jiff::Timestamp;
use overterm_disk::census::Reading;
use overterm_disk::history::{self, Change, History, Snapshot};

/// What one reading was compared with, and what moved since.
#[derive(Default)]
pub(crate) struct Compared {
    /// `None`: it is the first of this folder, or it didn't see all.
    pub before: Option<Snapshot>,
    pub changes: Vec<Change>,
}

struct One {
    history: History,
    of: Weak<Reading>,
    compared: Arc<Compared>,
}

#[derive(Clone, Default)]
pub(crate) struct Histories(Arc<Mutex<HashMap<PathBuf, One>>>);

impl Histories {
    /// `kept`: where its sizes are written down for another run. `None`: they last
    /// as long as this one. Reads and writes a file.
    pub fn of(&self, reading: &Arc<Reading>, kept: Option<&Path>) -> Arc<Compared> {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let root = &reading.scan.path;
        if let Some(one) = all.get(root)
            && std::ptr::eq(one.of.as_ptr(), Arc::as_ptr(reading))
        {
            return one.compared.clone();
        }
        let load = || kept.map(|it| History::load(it, root, Timestamp::now()));
        let mut history = all.remove(root).map(|it| it.history).or_else(load).unwrap_or_default();
        let compared = match history.compare(&reading.scan) {
            Some((before, changes)) => Compared { before: Some(before), changes },
            None => Compared::default(),
        };
        if let Some(folder) = kept.filter(|_| !reading.scan.is_partial) {
            let _ = history.save(folder, root);
        }
        let compared = Arc::new(compared);
        let of = Arc::downgrade(reading);
        all.insert(root.clone(), One { history, of, compared: compared.clone() });
        compared
    }
}

/// Takes away what nobody scanned for long, and all where the person wants none
/// kept.
pub(crate) fn sweep(folder: &Path, keeps: bool) {
    history::sweep(folder, !keeps, SystemTime::now());
}
