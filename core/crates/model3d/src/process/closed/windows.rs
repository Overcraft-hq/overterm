//! What a program may give up here without help from who starts it. A job of
//! its own takes its memory, its time and its right to start another program;
//! mitigations take code made at run time, libraries from elsewhere and the
//! window system's calls; and its token goes to low integrity, at which it
//! writes nowhere that a person's programs do.
//!
//! What stays: it can read what the person can, and reach the network. Only
//! an AppContainer closes those, and a process is put in one as it is
//! started, not by itself.

#![allow(unsafe_code, reason = "a job, mitigations and a token's level are the system's own calls")]

use std::ffi::c_void;
use std::mem::size_of;

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Security::{
    CreateWellKnownSid, PSID, SECURITY_MAX_SID_SIZE, SID_AND_ATTRIBUTES, SetTokenInformation,
    TOKEN_ADJUST_DEFAULT, TOKEN_MANDATORY_LABEL, TOKEN_QUERY, TokenIntegrityLevel, WinLowLabelSid,
};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_ACTIVE_PROCESS,
    JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION, JOB_OBJECT_LIMIT_PROCESS_MEMORY,
    JOB_OBJECT_LIMIT_PROCESS_TIME, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectExtendedLimitInformation, SetInformationJobObject,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcessToken, PROCESS_MITIGATION_POLICY, ProcessChildProcessPolicy,
    ProcessDynamicCodePolicy, ProcessExtensionPointDisablePolicy, ProcessImageLoadPolicy,
    ProcessSystemCallDisablePolicy, SetProcessMitigationPolicy,
};

use super::Open;

/// `SE_GROUP_INTEGRITY`: that a token's label is one of integrity.
const LABEL: u32 = 0x20;

/// Beside what is counted: the stacks and what the heap sets aside.
const MORE: u64 = 512 << 20;

impl From<windows::core::Error> for Open {
    fn from(_: windows::core::Error) -> Self {
        Self
    }
}

pub(super) fn close(memory: u64, seconds: u64) -> Result<(), Open> {
    job(memory, seconds)?;
    mitigations()?;
    low_integrity()
}

fn job(memory: u64, seconds: u64) -> Result<(), Open> {
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_ACTIVE_PROCESS
        | JOB_OBJECT_LIMIT_PROCESS_MEMORY
        | JOB_OBJECT_LIMIT_PROCESS_TIME
        | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION;
    limits.BasicLimitInformation.ActiveProcessLimit = 1;
    // In tenths of a microsecond.
    limits.BasicLimitInformation.PerProcessUserTimeLimit =
        i64::try_from(seconds.saturating_mul(10_000_000)).unwrap_or(i64::MAX);
    limits.ProcessMemoryLimit = usize::try_from(memory.saturating_add(MORE)).unwrap_or(usize::MAX);
    // SAFETY: the structure is the one that goes with the class, of its own
    // size, and lives for the call. The job's handle is never closed: it is
    // this process's, and goes with it.
    unsafe {
        let job = CreateJobObjectW(None, None)?;
        SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast::<c_void>(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )?;
        AssignProcessToJobObject(job, GetCurrentProcess())?;
    }
    Ok(())
}

fn mitigations() -> Result<(), Open> {
    // Each is a word of flags, named after its structure's fields.
    let all: [(PROCESS_MITIGATION_POLICY, u32); 5] = [
        // NoChildProcessCreation.
        (ProcessChildProcessPolicy, 1),
        // ProhibitDynamicCode.
        (ProcessDynamicCodePolicy, 1),
        // DisableExtensionPoints.
        (ProcessExtensionPointDisablePolicy, 1),
        // NoRemoteImages, NoLowMandatoryLabelImages.
        (ProcessImageLoadPolicy, 0b11),
        // DisallowWin32kSystemCalls.
        (ProcessSystemCallDisablePolicy, 1),
    ];
    for (policy, flags) in all {
        // SAFETY: each of these policies is a structure of one word, read
        // during the call.
        unsafe {
            SetProcessMitigationPolicy(
                policy,
                (&raw const flags).cast::<c_void>(),
                size_of::<u32>(),
            )?;
        }
    }
    Ok(())
}

fn low_integrity() -> Result<(), Open> {
    let mut sid = [0u32; SECURITY_MAX_SID_SIZE as usize / 4];
    let mut size = size_of_val(&sid) as u32;
    let mut token = HANDLE::default();
    // SAFETY: the SID's room is as large as one can be and aligned as one is,
    // and outlives the label that points to it; the token is closed after its
    // last use.
    unsafe {
        let low = PSID(sid.as_mut_ptr().cast::<c_void>());
        CreateWellKnownSid(WinLowLabelSid, None, Some(low), &raw mut size)?;
        let label =
            TOKEN_MANDATORY_LABEL { Label: SID_AND_ATTRIBUTES { Sid: low, Attributes: LABEL } };
        OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_DEFAULT | TOKEN_QUERY, &raw mut token)?;
        let set = SetTokenInformation(
            token,
            TokenIntegrityLevel,
            (&raw const label).cast::<c_void>(),
            size_of::<TOKEN_MANDATORY_LABEL>() as u32 + size,
        );
        let _ = CloseHandle(token);
        set?;
    }
    Ok(())
}
