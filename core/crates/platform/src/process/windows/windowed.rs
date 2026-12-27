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

/// Those in `job` that end with its terminal; `None` when all do, since no
/// windowed program is among them.
pub(super) fn others(job: &Job) -> Option<Vec<OwnedHandle>> {
    let all = job.processes().into_iter().filter_map(One::of);
    // A number may be another's since it was read.
    let all: Vec<One> = all.filter(|one| one.is_in(job)).collect();
    if !all.iter().any(|one| one.is_windowed) {
        return None;
    }
    // It takes most of the time, and with windows alone nobody asks.
    let above = LazyCell::new(|| {
        everyone().into_iter().map(|one| (one.pid, one.parent)).collect::<HashMap<u32, u32>>()
    });
    let parent = |one: &One| {
        let pid = above.get(&one.pid)?;
        // One younger than its child has the number of the real one.
        all.iter().find(|other| other.pid == *pid && other.start <= one.start)
    };
    let stays = |one: &One| {
        std::iter::successors(Some(one), |one| parent(one))
            .take(all.len())
            .any(|one| one.is_windowed)
    };
    let stay: Vec<bool> = all.iter().map(stays).collect();
    let others = all.into_iter().zip(stay).filter(|(_, stays)| !stays);
    Some(others.map(|(one, _)| one.process).collect())
}

/// Ends what is in `job` but for those that stay, which are then in it for
/// nothing: they outlive its handle, and the app.
pub(super) fn end_others(job: &Job) -> io::Result<()> {
    let deadline = Instant::now() + GONE;
    // Again and again: one of them may have started another meanwhile.
    while let Some(others) = others(job) {
        job.let_go()?;
        if others.is_empty() {
            return Ok(());
        }
        if Instant::now() > deadline {
            return Err(io::ErrorKind::TimedOut.into());
        }
        for process in &others {
            // SAFETY: the handle is open, with the right to do this. One that
            // is ending already refuses.
            let _ = unsafe { TerminateProcess(raw(process), KILLED) };
        }
        for process in &others {
            wait_for(&[raw(process)], Some(deadline.saturating_duration_since(Instant::now())));
        }
    }
    job.terminate()
}
