//! What a process has open on a disk. Windows gives a list of numbers, and says what is
//! behind one only to who holds it too: so each is held for a moment, with no right to
//! read or to change anything.
//!
//! One question may not be answered: of a pipe that another process waits at, until
//! something comes through it. So they are asked on a thread that is left behind when it
//! doesn't come back. What is on a disk always answers that question, so one that doesn't
//! isn't there.

use std::sync::LazyLock;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::Duration;

use super::calls::{self, Handle};
use super::record;
use crate::system::{Holds, Open};

/// A thing on a disk says so in microseconds, on a busy computer in some more.
const SOON: Duration = Duration::from_millis(250);
/// So many threads may wait at pipes. Beyond that nothing is known.
const MOST_WAITING: usize = 64;

static WAITING: AtomicUsize = AtomicUsize::new(0);
static FILES: LazyLock<Option<u32>> = LazyLock::new(calls::files_kind);

/// Counts a thread for as long as it is there.
struct Counted;

impl Drop for Counted {
    fn drop(&mut self) {
        WAITING.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Asks one after the other, on a thread of its own.
struct Asker {
    ask: Sender<Handle>,
    says: Receiver<bool>,
}

impl Asker {
    fn new() -> Option<Self> {
        if WAITING.fetch_add(1, Ordering::AcqRel) >= MOST_WAITING {
            WAITING.fetch_sub(1, Ordering::AcqRel);
            return None;
        }
        let counted = Counted;
        let (ask, asked) = channel::<Handle>();
        let (say, says) = channel();
        let answers = move || {
            let _counted = counted;
            for file in asked {
                if say.send(calls::is_of_a_disk(&file)).is_err() {
                    break;
                }
            }
        };
        thread::Builder::new().name("activity handles".to_owned()).spawn(answers).ok()?;
        Some(Self { ask, says })
    }
}

/// Everything that `process` has open. `None`: Windows doesn't say it.
pub fn open(process: &Handle) -> Option<Vec<Open>> {
    let files = (*FILES)?;
    let all = record::handles(calls::handles(process).ok()?.block().bytes);
    let mut asker = Asker::new()?;
    let mut open = Vec::with_capacity(all.len());
    for one in all {
        let Ok(number) = i32::try_from(one.number) else { continue };
        let mut holds = Holds::Other("handle".to_owned());
        // It may be closed by now: then it is nothing.
        if one.kind == files
            && let Some(held) = calls::held(process, one.number)
        {
            asker.ask.send(held).ok()?;
            match asker.says.recv_timeout(SOON) {
                Ok(true) => holds = Holds::File,
                Ok(false) => holds = Holds::Other("pipe or device".to_owned()),
                Err(_) => {
                    holds = Holds::Other("pipe".to_owned());
                    asker = Asker::new()?;
                }
            }
        }
        open.push(Open { number, holds });
    }
    open.sort_by_key(|it| it.number);
    Some(open)
}

/// For the tests: how many threads wait.
#[cfg(test)]
pub fn waiting() -> usize {
    WAITING.load(Ordering::Acquire)
}
