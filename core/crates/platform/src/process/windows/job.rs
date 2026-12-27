//! What holds a child and everything it starts, by itself: a job object. A
//! process is in its parent's from its first moment, whoever its parent is
//! and whether that one still runs.

#![allow(unsafe_code, reason = "job objects have no safe wrapper")]

use std::ffi::c_void;
use std::io;
use std::os::windows::io::OwnedHandle;

use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, IsProcessInJob, JOB_OBJECT_LIMIT_ACTIVE_PROCESS,
    JOB_OBJECT_LIMIT_BREAKAWAY_OK, JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_LIMIT_PROCESS_MEMORY,
    JOB_OBJECT_LIMIT_PROCESS_TIME, JOBOBJECT_BASIC_ACCOUNTING_INFORMATION,
    JOBOBJECT_BASIC_PROCESS_ID_LIST, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectBasicAccountingInformation, JobObjectBasicProcessIdList,
    JobObjectExtendedLimitInformation, QueryInformationJobObject, SetInformationJobObject,
    TerminateJobObject,
};
use windows::Win32::System::Threading::GetCurrentProcess;

use crate::process::Confined;
use crate::win32::{error, owned, raw};

/// The code of what was killed here: as a shell says it of a Unix one, 128
/// and 9. Windows itself tells nobody that a program was killed.
pub(super) const KILLED: u32 = 137;

pub(super) struct Job(OwnedHandle);

/// Who is in a job, as the system says it.
pub(super) struct Listed {
    pub(super) pids: Vec<u32>,
    /// Whether these are all. It counts them apart from naming them, and
    /// nothing says that the two are of the same moment for one that is just
    /// starting or ending. When it can't be asked, nobody is named.
    pub(super) is_whole: bool,
}

impl Job {
    /// Closing its last handle ends all that is in it, and the system closes
    /// an app's handles however the app goes. A program that asks to be apart
    /// as it starts another (`CREATE_BREAKAWAY_FROM_JOB`) may be: it is what a
    /// daemon or `nohup` is elsewhere, and refused, it would start nothing.
    pub(super) fn new() -> io::Result<Self> {
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags =
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_BREAKAWAY_OK;
        Self::with(&limits)
    }

    /// One for a single program, which starts no other, may not leave, and
    /// has no more than `bounds`.
    pub(super) fn confined(bounds: Confined) -> io::Result<Self> {
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
            | JOB_OBJECT_LIMIT_ACTIVE_PROCESS
            | JOB_OBJECT_LIMIT_PROCESS_MEMORY
            | JOB_OBJECT_LIMIT_PROCESS_TIME
            // No window that says it crashed.
            | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION;
        limits.BasicLimitInformation.ActiveProcessLimit = 1;
        // In steps of 100 ns.
        limits.BasicLimitInformation.PerProcessUserTimeLimit =
            i64::try_from(bounds.processor.as_nanos() / 100).unwrap_or(i64::MAX);
        limits.ProcessMemoryLimit = usize::try_from(bounds.memory).unwrap_or(usize::MAX);
        Self::with(&limits)
    }

    fn with(limits: &JOBOBJECT_EXTENDED_LIMIT_INFORMATION) -> io::Result<Self> {
        // SAFETY: no pointer is passed, and the new handle is nobody else's.
        let job = unsafe { Self(owned(CreateJobObjectW(None, None).map_err(error)?)) };
        job.limit(limits)?;
        Ok(job)
    }

    pub(super) fn raw(&self) -> HANDLE {
        raw(&self.0)
    }

    fn limit(&self, limits: &JOBOBJECT_EXTENDED_LIMIT_INFORMATION) -> io::Result<()> {
        let size = size_of_val(limits) as u32;
        let limits = (&raw const *limits).cast::<c_void>();
        // SAFETY: the structure is the one this class is of, with its size.
        unsafe {
            SetInformationJobObject(self.raw(), JobObjectExtendedLimitInformation, limits, size)
        }
        .map_err(error)
    }

    /// Puts a process that runs already in it, and what that starts from then
    /// on.
    pub(super) fn take(&self, process: HANDLE) -> io::Result<()> {
        // SAFETY: both handles are open.
        unsafe { AssignProcessToJobObject(self.raw(), process) }.map_err(error)
    }

    /// What is in it stays when the handle closes.
    pub(super) fn let_go(&self) -> io::Result<()> {
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_BREAKAWAY_OK;
        self.limit(&limits)
    }

    pub(super) fn terminate(&self) -> io::Result<()> {
        // SAFETY: the handle is open for as long as `self` is.
        unsafe { TerminateJobObject(self.raw(), KILLED) }.map_err(error)
    }

    /// Whether `process` is in it.
    pub(super) fn holds(&self, process: HANDLE) -> bool {
        let mut is = windows::core::BOOL::default();
        // SAFETY: both handles are open, and `is` is there to write to.
        let asked = unsafe { IsProcessInJob(process, Some(self.raw()), &raw mut is) };
        asked.is_ok() && is.as_bool()
    }

    /// Those in it now.
    pub(super) fn listed(&self) -> Listed {
        // The list is a count of all, a count of those that are named, and them.
        let before = std::mem::offset_of!(JOBOBJECT_BASIC_PROCESS_ID_LIST, ProcessIdList);
        let before = before / size_of::<usize>();
        let mut list = vec![0_usize; before + 256];
        loop {
            let size = size_of_val(list.as_slice()) as u32;
            let into = list.as_mut_ptr().cast::<c_void>();
            // SAFETY: the buffer is aligned as the structure is, as large as
            // is said, and the counts are read from it once they are written.
            let (asked, counts) = unsafe {
                let class = JobObjectBasicProcessIdList;
                let asked = QueryInformationJobObject(Some(self.raw()), class, into, size, None);
                (asked, into.cast::<[u32; 2]>().read())
            };
            let [all, named] = counts.map(|count| count as usize);
            if all > list.len() - before {
                // More may have come by the next time.
                list = vec![0; before + all * 2];
                continue;
            }
            let named = if asked.is_ok() { named } else { 0 };
            let pids = list[before..].iter().take(named).map(|pid| *pid as u32).collect();
            return Listed { pids, is_whole: asked.is_ok() && named >= all };
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        let mut facts = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
        let size = size_of_val(&facts) as u32;
        let into = (&raw mut facts).cast::<c_void>();
        // SAFETY: the structure is the one this class is of, with its size,
        // and only read once it was written.
        let asked = unsafe {
            QueryInformationJobObject(
                Some(self.raw()),
                JobObjectBasicAccountingInformation,
                into,
                size,
                None,
            )
        };
        asked.is_ok() && facts.ActiveProcesses == 0
    }
}

/// Whether `process` is in any job, whosever. So it is, too, for one that
/// can't be asked about.
pub(super) fn is_in_any(process: HANDLE) -> bool {
    let mut is = windows::core::BOOL::default();
    // SAFETY: the handle is open, and `is` is there to write to.
    let asked = unsafe { IsProcessInJob(process, None, &raw mut is) };
    asked.is_err() || is.as_bool()
}

/// Whether this process is in one, which its children are then in too.
pub(super) fn is_this_in_any() -> bool {
    // SAFETY: it always answers, and with no handle that is to be closed.
    is_in_any(unsafe { GetCurrentProcess() })
}

#[cfg(test)]
mod tests {
    use std::fs::File;
    use std::io::Write;
    use std::time::Duration;

    use super::super::spawn::{How, Plan};
    use super::*;
    use crate::process::{Command, Environment, Stream, find_program};
    use crate::win32::wait_for;

    /// By a whole list it is decided that no window is in a job, and all that
    /// is in it is ended.
    #[test]
    fn a_whole_list_has_who_stays_while_others_come_and_go() {
        let job = Job::new().unwrap();
        // All of them the same way: one that is held leaves the job this test
        // itself may be in, and the system then lets nobody from there into
        // this one any more.
        let start = |input| {
            let environment: Environment = std::env::vars_os().collect();
            let program = find_program("cmd", &environment).unwrap();
            let command = Command::new(program, environment).args(["/d", "/q"]).stdin(input);
            Plan::new(command).unwrap().start(How::Beside, &job).unwrap().0
        };
        // It reads its commands from a pipe, and none comes. The others have
        // nothing to read, and end.
        let (nothing, _open) = std::io::pipe().unwrap();
        let stays = start(Stream::File(File::from(OwnedHandle::from(nothing))));
        let (mut looks, mut fewer, mut without) = (0, 0, 0);
        std::thread::scope(|scope| {
            let others = scope.spawn(|| {
                for _ in 0..25 {
                    let some: Vec<_> = (0..4).map(|_| start(Stream::Null)).collect();
                    for one in &some {
                        assert!(
                            wait_for(&[raw(&one.process)], Some(Duration::from_secs(30))).is_some()
                        );
                    }
                }
            });
            while !others.is_finished() {
                let listed = job.listed();
                let is_there = listed.pids.contains(&stays.pid);
                assert!(is_there || !listed.is_whole, "look {looks}: {:?}", listed.pids);
                looks += 1;
                fewer += u32::from(!listed.is_whole);
                without += u32::from(!is_there);
                std::thread::yield_now();
            }
        });
        assert!(wait_for(&[raw(&stays.process)], Some(Duration::ZERO)).is_none(), "it stayed");
        // Not by a macro, whose words nobody sees when all is well: how often
        // it happens can only be read off a run on somebody's Windows.
        let said = format!(
            "a job asked {looks} times: {fewer} lists named fewer than were counted, \
             {without} of them not the one that stays\n"
        );
        std::io::stderr().write_all(said.as_bytes()).unwrap();
    }
}
