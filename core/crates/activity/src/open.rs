//! What one process has open, read when somebody looks at it and never with
//! the readings.
//!
//! A file's path is asked of the disk, and one that is mounted from a computer
//! that is gone may not answer for minutes. So the paths are read on a thread
//! that is only waited for a short while; one that doesn't come back is left
//! behind, and no path is asked for again until it has.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use crate::process::Id;
use crate::system::{Holds, Open, System};
use crate::text::displayed;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    File,
    Socket,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub number: i32,
    pub kind: Kind,
    /// A file's path, a socket's ends, what else it is.
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Listing {
    pub entries: Vec<Entry>,
    /// How many it has open, listed or not.
    pub total: usize,
    /// Why some of them aren't listed.
    pub cut: Option<String>,
}

/// Reads them. The app has one: it knows of the paths that never came back.
#[derive(Clone)]
pub struct OpenFiles {
    system: Arc<dyn System>,
    stuck: Arc<AtomicUsize>,
    longest: Duration,
    path: Duration,
}

/// A thread that waits for the disk.
struct Waiting {
    stuck: Arc<AtomicUsize>,
    is_left: Arc<OnceLock<()>>,
}

impl Drop for Waiting {
    fn drop(&mut self) {
        if self.is_left.set(()).is_err() {
            self.stuck.fetch_sub(1, Ordering::AcqRel);
        }
    }
}

impl OpenFiles {
    pub const MOST: usize = 1_000;

    pub fn new(system: Arc<dyn System>) -> Self {
        let (longest, path) = (Duration::from_secs(2), Duration::from_millis(200));
        Self { system, stuck: Arc::default(), longest, path }
    }

    /// `None`: it has ended, or isn't this user's. This waits, at most a few
    /// seconds: not for a thread that draws.
    pub fn read(&self, id: Id) -> Option<Listing> {
        let own = self.system.process(id.pid).filter(|process| process.id == id)?;
        if !own.is_own(self.system.user()) {
            return None;
        }
        let open = self.system.open(id, true)?;
        let total = open.len();
        let mut listing = Listing { total, ..Listing::default() };
        let is_stuck = self.stuck.load(Ordering::Acquire) > 0;
        let files: Vec<i32> = open
            .iter()
            .filter(|open| open.holds == Holds::File && !is_stuck)
            .map(|open| open.number)
            .take(Self::MOST)
            .collect();
        let is_left = Arc::new(OnceLock::new());
        let paths = {
            let (send, paths) = channel();
            let waiting = Waiting { stuck: self.stuck.clone(), is_left: is_left.clone() };
            let system = self.system.clone();
            let read = move || {
                let _waiting = waiting;
                for number in files {
                    if send.send(system.open_path(id, number)).is_err() {
                        break;
                    }
                }
            };
            let _ = thread::Builder::new().name("activity files".to_owned()).spawn(read);
            paths
        };
        let until = Instant::now() + self.longest;
        let mut hangs = false;
        for Open { number, holds } in open {
            let listed = listing.entries.len();
            if listed >= Self::MOST {
                listing.cut = Some(format!("the first {} of {total}", Self::MOST));
                break;
            }
            let (kind, text) = match holds {
                Holds::File if is_stuck => {
                    listing.cut = Some(format!(
                        "a file read earlier still isn’t answering (a share that stopped?), so no \
                         file was read after {listed} of {total}"
                    ));
                    break;
                }
                Holds::File => {
                    let left = until.saturating_duration_since(Instant::now());
                    match paths.recv_timeout(self.path.min(left)) {
                        Ok(path) => {
                            let unknown = || "a file (its path can’t be read)".to_owned();
                            (Kind::File, path.map_or_else(unknown, |path| displayed(&path)))
                        }
                        Err(RecvTimeoutError::Timeout) if left < self.path => {
                            listing.cut =
                                Some(format!("its time was up after {listed} of {total}"));
                            break;
                        }
                        Err(_) => {
                            hangs = true;
                            listing.cut = Some(format!(
                                "a file isn’t answering (a share that stopped?) after {listed} of \
                                 {total}"
                            ));
                            break;
                        }
                    }
                }
                Holds::Socket(Some(socket)) => (Kind::Socket, displayed(&socket.to_string())),
                Holds::Socket(None) => (Kind::Socket, "a socket".to_owned()),
                Holds::Other(name) => (Kind::Other, displayed(&name)),
            };
            listing.entries.push(Entry { number, kind, text });
        }
        // Whoever is second counts: the thread that ends or the one that
        // leaves it.
        if hangs {
            self.stuck.fetch_add(1, Ordering::AcqRel);
            if is_left.set(()).is_err() {
                self.stuck.fetch_sub(1, Ordering::AcqRel);
            }
        }
        drop(paths);
        // Another process may have taken its number meanwhile.
        self.system.process(id.pid).filter(|process| process.id == id).map(|_| listing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made::{Computer, Program, listener};
    use crate::process::Os;

    fn made() -> (Computer, Id) {
        let computer = Computer::new(Os::Mac);
        let mut program = Program::new(2_000, 1, "acme-db").listens("127.0.0.1", 5_432);
        program.sockets = [(5, listener("127.0.0.1", 5_432))].into();
        program.files = (6..10).map(|number| (number, format!("/work/data/{number}"))).collect();
        let id = computer.add(program);
        (computer, id)
    }

    fn texts(listing: &Listing) -> Vec<&str> {
        listing.entries.iter().map(|entry| entry.text.as_str()).collect()
    }

    #[test]
    fn everything_that_is_open_is_listed_by_its_number() {
        let (computer, id) = made();
        let files = OpenFiles::new(Arc::new(computer.clone()));
        let listing = files.read(id).unwrap();
        let first = ["pipe", "TCP 127.0.0.1:5432, listening", "/work/data/6"];
        assert_eq!(texts(&listing)[..3], first);
        assert_eq!((listing.entries.len(), listing.total, listing.cut), (6, 6, None));

        let files_of =
            |count: i32| (6..6 + count).map(|number| (number, format!("/work/{number}"))).collect();
        computer.update(2_000, |program| program.files = files_of(1_200));
        let listing = files.read(id).unwrap();
        assert_eq!(listing.entries.len(), OpenFiles::MOST);
        assert_eq!(listing.cut.as_deref(), Some("the first 1000 of 1202"));

        assert_eq!(files.read(Id { start: 9, ..id }), None);
        let other = computer.add(Program::new(300, 1, "fakeservd").root());
        assert_eq!(files.read(other), None);
    }

    #[test]
    fn a_disk_that_doesnt_answer_holds_nobody_up() {
        let (computer, id) = made();
        let mut files = OpenFiles::new(Arc::new(computer.clone()));
        files.path = Duration::from_millis(20);
        computer.hold_folders(true);
        let listing = files.read(id).unwrap();
        assert_eq!(listing.entries.len(), 2);
        assert!(listing.cut.unwrap().starts_with("a file isn’t answering"));
        computer.asked("asked for a path");
        let listing = files.read(id).unwrap();
        assert!(listing.cut.unwrap().starts_with("a file read earlier still isn’t answering"));
        assert_eq!(computer.asked("asked for a path"), 0);
        computer.hold_folders(false);
        while files.stuck.load(Ordering::Acquire) > 0 {
            thread::yield_now();
        }
        assert_eq!(files.read(id).unwrap().cut, None);
    }
}
