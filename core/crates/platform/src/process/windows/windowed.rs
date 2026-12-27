//! What stays when its terminal closes: a program made for windows (an editor
//! opened with `code .`, a browser) and whatever that one started. It was
//! never in the console, and closing a terminal is no reason to close it.
//!
//! A program is what its file says: made for windows, or for a console.
//! Whether it shows a window just now isn't asked, since one that is still
//! starting shows none, nor one that sits in the corner of the taskbar. So a
//! browser that a tool runs without a window stays too, unless its tool ends
//! it as it is told that the console closes.

#![allow(unsafe_code, reason = "asking about the programs in a job, and ending them")]

use std::cell::LazyCell;
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::os::windows::io::OwnedHandle;
use std::path::Path;
use std::time::{Duration, Instant};

use windows::Win32::System::Threading::{
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, TerminateProcess,
};

use super::id::{everyone, open, program, started};
use super::job::{Job, KILLED};
use crate::win32::{raw, wait_for};

/// How long the ended may take to be gone.
const GONE: Duration = Duration::from_secs(1);

/// How long until a job is asked again that didn't name all it has.
const AGAIN: Duration = Duration::from_millis(2);

/// What a program's file says of one made for windows.
const WINDOWS: u16 = 2;

/// A running program.
pub(super) struct One {
    pub(super) pid: u32,
    pub(super) start: u64,
    pub(super) is_windowed: bool,
    process: OwnedHandle,
}

impl One {
    pub(super) fn of(pid: u32) -> Option<Self> {
        let rights = PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE;
        let process = open(pid, rights)?;
        // One that can't be read is taken for a windowed one: better a helper
        // too many than somebody's window gone.
        let is_windowed = program(raw(&process))
            .and_then(|program| subsystem(&program).ok())
            .is_none_or(|subsystem| subsystem == WINDOWS);
        Some(Self { pid, start: started(raw(&process))?, is_windowed, process })
    }

    pub(super) fn is_in(&self, job: &Job) -> bool {
        job.holds(raw(&self.process))
    }
}

/// The word in a program's file that says what it is made for. It is at the
/// same place in one of 32 bits and one of 64.
fn subsystem(program: &Path) -> io::Result<u16> {
    let mut file = File::open(program)?;
    let (mut header, mut word) = ([0; 4], [0; 2]);
    file.seek(SeekFrom::Start(0x3C))?;
    file.read_exact(&mut header)?;
    file.seek(SeekFrom::Start(u64::from(u32::from_le_bytes(header)) + 0x5C))?;
    file.read_exact(&mut word)?;
    Ok(u16::from_le_bytes(word))
}

/// What is in a terminal's job as the terminal closes.
pub(super) struct Left {
    /// Those that end with it.
    others: Vec<OwnedHandle>,
    has_windows: bool,
    /// Otherwise a window may be there that isn't seen now, and one of the
    /// others may be its helper.
    is_whole: bool,
}

#[derive(Debug, PartialEq)]
enum Next {
    LookAgain,
    /// Whatever is in the job, seen or not.
    EndAll,
    /// Those that end, one by one.
    EndOthers,
}

impl Left {
    pub(super) fn of(job: &Job) -> Self {
        let listed = job.listed();
        let all = listed.pids.into_iter().filter_map(One::of);
        // A number may be another's since it was read.
        let all: Vec<One> = all.filter(|one| one.is_in(job)).collect();
        let has_windows = all.iter().any(|one| one.is_windowed);
        // It takes most of the time, and with windows alone, or none, nobody
        // asks.
        let above = LazyCell::new(|| {
            everyone().into_iter().map(|one| (one.pid, one.parent)).collect::<HashMap<u32, u32>>()
        });
        let parent = |one: &One| {
            let pid = above.get(&one.pid)?;
            // One younger than its child has the number of the real one.
            all.iter().find(|other| other.pid == *pid && other.start <= one.start)
        };
        let stays = |one: &One| {
            has_windows
                && std::iter::successors(Some(one), |one| parent(one))
                    .take(all.len())
                    .any(|one| one.is_windowed)
        };
        let stay: Vec<bool> = all.iter().map(stays).collect();
        let others = all.into_iter().zip(stay).filter(|(_, stays)| !stays);
        let others = others.map(|(one, _)| one.process).collect();
        Self { others, has_windows, is_whole: listed.is_whole }
    }

    /// Whether what stays is all there is.
    pub(super) fn is_windows_alone(&self) -> bool {
        self.is_whole && self.has_windows && self.others.is_empty()
    }

    /// Nobody seen isn't nobody there: all are ended at once only where no
    /// window can be among them, however late it is.
    fn next(&self, is_late: bool) -> Next {
        match (self.is_whole, self.has_windows) {
            (true, false) => Next::EndAll,
            (true, true) => Next::EndOthers,
            (false, _) if is_late => Next::EndOthers,
            (false, _) => Next::LookAgain,
        }
    }
}

/// Ends what is in `job` but for those that stay, which are then in it for
/// nothing: they outlive its handle, and the app.
pub(super) fn end_others(job: &Job) -> io::Result<()> {
    let deadline = Instant::now() + GONE;
    // Again and again: one of them may have started another meanwhile.
    loop {
        let left = Left::of(job);
        let is_late = Instant::now() > deadline;
        match left.next(is_late) {
            Next::LookAgain => {
                std::thread::sleep(AGAIN);
                continue;
            }
            Next::EndAll => return job.terminate(),
            Next::EndOthers => job.let_go()?,
        }
        if left.others.is_empty() {
            return Ok(());
        }
        for process in &left.others {
            // SAFETY: the handle is open, with the right to do this. One that
            // is ending already refuses.
            let _ = unsafe { TerminateProcess(raw(process), KILLED) };
        }
        for process in &left.others {
            wait_for(&[raw(process)], Some(deadline.saturating_duration_since(Instant::now())));
        }
        if is_late {
            return Err(io::ErrorKind::TimedOut.into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_that_may_be_there_is_not_ended_with_the_rest() {
        for (is_whole, has_windows, is_late, next) in [
            (true, false, false, Next::EndAll),
            (true, true, false, Next::EndOthers),
            (false, false, false, Next::LookAgain),
            (false, true, false, Next::LookAgain),
            (false, false, true, Next::EndOthers),
            (false, true, true, Next::EndOthers),
        ] {
            let left = Left { others: Vec::new(), has_windows, is_whole };
            assert_eq!(left.next(is_late), next, "{is_whole} {has_windows} {is_late}");
        }
    }
}
