//! What must outlive Overterm's own end: which processes the person said to
//! keep, which are stopped because Overterm stopped them, and which they were
//! asked about when an app started. A crash would leave the stopped ones so with
//! nobody who knows.
//!
//! Written are pids and starts alone: no name, no path.

use std::collections::BTreeSet;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use serde_json::{Map, Value, json};

use crate::files;
use crate::process::{Id, Status};
use crate::table::Table;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Record {
    pub kept: BTreeSet<Id>,
    pub stopped: BTreeSet<Id>,
    /// What the person said what to do with, as the app started or ended: nobody
    /// is asked twice.
    pub answered: BTreeSet<Id>,
}

impl Record {
    const MOST: usize = 1_024;

    /// What of it is still so: a pid that another process has now is another
    /// process, and one that somebody else let go on isn't Overterm's to
    /// resume.
    fn swept(&self, table: &Table) -> Self {
        let live = |id: &&Id| table.is_live(**id);
        let is_stopped =
            |id: &&Id| table.get(**id).is_some_and(|found| found.status == Status::Stopped);
        Self {
            kept: self.kept.iter().filter(live).copied().collect(),
            stopped: self.stopped.iter().filter(is_stopped).copied().collect(),
            answered: self.answered.iter().filter(live).copied().collect(),
        }
    }

    fn and(&self, other: &Self) -> Self {
        Self {
            kept: &self.kept | &other.kept,
            stopped: &self.stopped | &other.stopped,
            answered: &self.answered | &other.answered,
        }
    }

    fn json(&self, boot: Option<&str>) -> Value {
        let list = |ids: &BTreeSet<Id>| -> Vec<Value> {
            let ids = ids.iter().take(Self::MOST);
            ids.map(|id| json!({"pid": id.pid, "start": id.start})).collect()
        };
        let mut all = Map::new();
        all.insert("kept".into(), list(&self.kept).into());
        all.insert("stopped".into(), list(&self.stopped).into());
        if !self.answered.is_empty() {
            all.insert("answered".into(), list(&self.answered).into());
        }
        if let Some(boot) = boot {
            all.insert("boot".into(), boot.into());
        }
        all.into()
    }

    /// `None` when it isn't one, or is of an earlier start of the computer.
    fn read(bytes: &[u8], boot: Option<&str>) -> Option<Self> {
        let all: Value = serde_json::from_slice(bytes).ok()?;
        if all.get("boot").and_then(Value::as_str) != boot {
            return None;
        }
        let list = |key: &str| -> Option<BTreeSet<Id>> {
            let id = |one: &Value| {
                let pid = u32::try_from(one.get("pid")?.as_u64()?).ok()?;
                Some(Id { pid, start: one.get("start")?.as_u64()? })
            };
            all.get(key)?.as_array()?.iter().take(Self::MOST).map(id).collect()
        };
        // An older one hasn't it.
        let answered =
            all.get("answered").map_or_else(|| Some(BTreeSet::new()), |_| list("answered"));
        Some(Self { kept: list("kept")?, stopped: list("stopped")?, answered: answered? })
    }
}

/// The file of it. There is none while there is nothing to keep.
#[derive(Debug)]
pub struct Records {
    path: PathBuf,
    boot: Option<Arc<str>>,
    /// What an earlier run wrote, until a reading said what is left of it: no
    /// write drops it before.
    earlier: Option<Record>,
}

impl Records {
    /// `boot`: the system's, by [`Constants`](crate::snapshot::Constants).
    pub fn open(path: PathBuf, boot: Option<Arc<str>>) -> Self {
        let bytes = files::read(&path, 1 << 20).ok().flatten();
        let earlier = bytes.and_then(|bytes| Record::read(&bytes, boot.as_deref()));
        Self { path, boot, earlier }
    }

    /// Once, after the first full reading: what of the earlier run's is still
    /// so. The kept go back where they were, the stopped are offered to be
    /// resumed.
    pub fn restore(&mut self, table: &Table) -> Record {
        self.earlier.take().map(|earlier| earlier.swept(table)).unwrap_or_default()
    }

    pub fn write(&self, now: &Record) -> io::Result<()> {
        let all = self.earlier.as_ref().map_or_else(|| now.clone(), |earlier| earlier.and(now));
        if all == Record::default() {
            return match std::fs::remove_file(&self.path) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
                _ => Ok(()),
            };
        }
        let json = all.json(self.boot.as_deref());
        files::write(&self.path, serde_json::to_string_pretty(&json)?.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made::{Program, Readings, one_pane};
    use crate::process::Os;

    fn record(kept: &[Id], stopped: &[Id]) -> Record {
        let set = |ids: &[Id]| ids.iter().copied().collect();
        Record { kept: set(kept), stopped: set(stopped), ..Record::default() }
    }

    #[test]
    fn what_is_kept_and_stopped_outlives_a_crash() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("activity-identities.json");
        let (computer, context) = one_pane(Os::Mac);
        let kept = computer.add(Program::new(2_000, 1, "acme-api"));
        let mut stopped = Program::new(2_001, 1, "acme-build");
        stopped.process.status = Status::Stopped;
        let stopped = computer.add(stopped);
        let went_on = computer.add(Program::new(2_002, 1, "acme-test"));
        let ended = Id { pid: 2_000, start: 9 };

        let first = Records::open(path.clone(), None);
        first.write(&record(&[kept, ended], &[stopped, went_on])).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("acme"));
        let json: Value = serde_json::from_str(&text).unwrap();
        let one = json!({"pid": 2_001, "start": stopped.start});
        assert_eq!(json["stopped"][0], one);
        assert_eq!(json.as_object().unwrap().len(), 2);

        // The next run keeps one of its own before it has read anything.
        let mut next = Records::open(path.clone(), None);
        let own = computer.add(Program::new(2_003, 1, "acme-web"));
        next.write(&record(&[own], &[])).unwrap();
        let all = Records::open(path.clone(), None).earlier.unwrap();
        assert_eq!(all, record(&[kept, ended, own], &[stopped, went_on]));

        let table = Readings::of(&computer).everything(&context).table.clone();
        assert_eq!(next.restore(&table), record(&[kept], &[stopped]));
        assert_eq!(next.restore(&table), Record::default());
        next.write(&record(&[kept, own], &[])).unwrap();
        assert_eq!(Records::open(path.clone(), None).earlier, Some(record(&[kept, own], &[])));
        // Neither is anybody asked twice, as long as it runs.
        let answered = Record { answered: [kept, ended].into(), ..record(&[], &[]) };
        next.write(&answered).unwrap();
        let mut last = Records::open(path.clone(), None);
        assert_eq!(last.restore(&table).answered, [kept].into());
        next.write(&Record::default()).unwrap();
        assert!(!path.exists());
        next.write(&Record::default()).unwrap();
    }

    /// Where a start is counted from the computer's own, the same number is
    /// another process's after the next one.
    #[test]
    fn what_an_earlier_start_of_the_computer_had_is_gone() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("activity-identities.json");
        let boot = |id: &str| Some(Arc::from(id));
        let one = record(&[Id { pid: 42, start: 7 }], &[]);
        Records::open(path.clone(), boot("a")).write(&one).unwrap();
        assert_eq!(Records::open(path.clone(), boot("a")).earlier, Some(one));
        assert_eq!(Records::open(path.clone(), boot("b")).earlier, None);
        std::fs::write(&path, "not ours").unwrap();
        assert_eq!(Records::open(path, None).earlier, None);
    }
}
