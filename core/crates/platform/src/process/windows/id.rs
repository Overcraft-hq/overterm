//! Which process a number means.

#![allow(unsafe_code, reason = "asking about another process")]

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::io::OwnedHandle;
use std::path::PathBuf;
use std::time::Duration;

use windows::Win32::Foundation::{FILETIME, HANDLE};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_ACCESS_RIGHTS, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
    QueryFullProcessImageNameW, TerminateProcess,
};
use windows::core::PWSTR;

use super::job::KILLED;
use crate::process::ProcessId;
use crate::win32::{owned, raw, wait_for};

/// When a process started, in the system's own count.
pub(super) fn started(process: HANDLE) -> Option<u64> {
    let mut times = [FILETIME::default(); 4];
    let [created, exited, kernel, user] = &mut times;
    // SAFETY: all four are there to be written to; a handle that isn't a
    // process's is an error.
    unsafe {
        GetProcessTimes(
            process,
            &raw mut *created,
            &raw mut *exited,
            &raw mut *kernel,
            &raw mut *user,
        )
    }
    .ok()?;
    Some(u64::from(times[0].dwHighDateTime) << 32 | u64::from(times[0].dwLowDateTime))
}

pub(super) fn open(pid: u32, rights: PROCESS_ACCESS_RIGHTS) -> Option<OwnedHandle> {
    // SAFETY: the handle is new and nobody else's.
    unsafe { OpenProcess(rights, false, pid).ok().map(|handle| owned(handle)) }
}

pub(super) struct Running {
    pub(super) pid: u32,
    /// Its parent's number, which may be another's by now.
    pub(super) parent: u32,
    /// Its program's file, without the folder.
    pub(super) name: String,
}

/// Every process. It takes some milliseconds.
pub(super) fn everyone() -> Vec<Running> {
    let mut all = Vec::new();
    let mut entry =
        PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    // SAFETY: the snapshot is nobody else's; the entry says its size and is
    // read only when a call has filled it.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return all };
        let snapshot = owned(snapshot);
        let mut more = Process32FirstW(raw(&snapshot), &raw mut entry);
        while more.is_ok() {
            let name = entry.szExeFile.split(|unit| *unit == 0).next().unwrap_or_default();
            all.push(Running {
                pid: entry.th32ProcessID,
                parent: entry.th32ParentProcessID,
                name: String::from_utf16_lossy(name),
            });
            more = Process32NextW(raw(&snapshot), &raw mut entry);
        }
    }
    all
}

/// The file of the program that `process` runs.
pub(super) fn program(process: HANDLE) -> Option<PathBuf> {
    let mut name = vec![0; 32 << 10];
    let mut length = name.len() as u32;
    let into = PWSTR(name.as_mut_ptr());
    // SAFETY: the buffer is as long as is said, and as much of it is read as
    // was written.
    unsafe { QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, into, &raw mut length) }
        .ok()?;
    Some(OsString::from_wide(&name[..length as usize]).into())
}

impl ProcessId {
    pub fn current() -> Self {
        let pid = std::process::id();
        Self::of(pid).unwrap_or(Self { pid, start: 0, boot: 0 })
    }

    /// The process that has this number now; `None` when none runs under it,
    /// or it isn't this user's to ask about.
    pub fn of(pid: u32) -> Option<Self> {
        let process = open(pid, PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE)?;
        // One that has ended keeps its number while somebody has a handle.
        if wait_for(&[raw(&process)], Some(Duration::ZERO)).is_some() {
            return None;
        }
        Some(Self { pid, start: started(raw(&process))?, boot: 0 })
    }

    pub fn is_running(&self) -> bool {
        Self::of(self.pid) == Some(*self)
    }

    /// Its parent, while that still runs.
    pub fn parent(&self) -> Option<Self> {
        let parent = everyone().iter().find(|one| one.pid == self.pid)?.parent;
        // One younger than its child has the number of the one before.
        Self::of(parent).filter(|parent| parent.start <= self.start)
    }

    /// The program it runs.
    pub fn program(&self) -> Option<PathBuf> {
        let process = open(self.pid, PROCESS_QUERY_LIMITED_INFORMATION)?;
        if started(raw(&process)) != Some(self.start) {
            return None;
        }
        program(raw(&process))
    }

    /// Whether it is the host that the system starts beside a program for its console. It is
    /// the system's own by where its file is, and goes with the program; nobody has started
    /// it.
    pub(super) fn is_a_consoles_host(&self) -> bool {
        let host = super::script::system().join("conhost.exe");
        self.program().is_some_and(|program| program.as_os_str().eq_ignore_ascii_case(&host))
    }

    /// This process and what it started, and what those did, as far as each
    /// one's parent still runs: Windows has no sessions to ask for. Without
    /// the system's own hosts of their consoles. Empty when it has ended.
    pub fn session(&self) -> Vec<Self> {
        if !self.is_running() {
            return Vec::new();
        }
        let everyone = everyone();
        let mut found = vec![*self];
        let mut next = 0;
        while let Some(&parent) = found.get(next) {
            next += 1;
            let children = everyone.iter().filter(|one| one.parent == parent.pid);
            for child in children.filter_map(|one| Self::of(one.pid)) {
                // One older than its parent had another, whose number it was.
                let is_older = child.start < parent.start;
                if !(is_older || found.contains(&child) || child.is_a_consoles_host()) {
                    found.push(child);
                }
            }
        }
        found
    }

    /// Its process, whose number is nobody else's for as long as this is open.
    /// `None` when it has ended.
    pub(super) fn open(&self) -> Option<OwnedHandle> {
        let process = open(self.pid, PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE)?;
        let is_it = started(raw(&process)) == Some(self.start)
            && wait_for(&[raw(&process)], Some(Duration::ZERO)).is_none();
        is_it.then_some(process)
    }

    /// Kills each of [`session`](Self::session)'s processes. `false` when none
    /// is left.
    pub fn kill_session(&self) -> bool {
        self.session().into_iter().fold(false, |any, id| any | id.kill())
    }

    /// Kills this process alone. `false` when it has ended, or can't be.
    pub fn kill(&self) -> bool {
        let rights = PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION;
        let Some(process) = open(self.pid, rights) else { return false };
        // SAFETY: the handle is open, with the right to do this.
        started(raw(&process)) == Some(self.start)
            && unsafe { TerminateProcess(raw(&process), KILLED) }.is_ok()
    }
}
