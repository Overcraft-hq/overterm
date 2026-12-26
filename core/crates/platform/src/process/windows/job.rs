//! What holds a child and everything it starts, by itself: a job object. A
//! process is in its parent's from its first moment, whoever its parent is
//! and whether that one still runs.

#![allow(unsafe_code, reason = "job objects have no safe wrapper")]

use std::ffi::c_void;
use std::io;
use std::os::windows::io::OwnedHandle;

use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::JobObjects::{
    CreateJobObjectW, IsProcessInJob, JOB_OBJECT_LIMIT_ACTIVE_PROCESS,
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

    /// The numbers of those in it now.
    pub(super) fn processes(&self) -> Vec<u32> {
        // The list is a count of all, a count of those that fitted, and them.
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
            let [all, fitted] = counts.map(|count| count as usize);
            if asked.is_ok() && fitted >= all {
                return list[before..].iter().take(fitted).map(|pid| *pid as u32).collect();
            }
            if all + before <= list.len() {
                return Vec::new();
            }
            // More may have come by the next time.
            list = vec![0; before + all * 2];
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

/// Whether this process is in somebody's job, which its children are then in too.
pub(super) fn holds_this_process() -> bool {
    let mut is = windows::core::BOOL::default();
    // SAFETY: the handle is this process's own, and `is` is there to write to.
    let asked = unsafe { IsProcessInJob(GetCurrentProcess(), None, &raw mut is) };
    asked.is_ok() && is.as_bool()
}
