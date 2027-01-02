//! Files, the network and other programs are closed to it by who starts it,
//! as are its limits of memory and time: `overterm_platform`'s
//! `Command::confined` puts it in an `AppContainer` and a job, which no
//! program can do to itself here. So this looks that it is in one, and gives
//! up what is left to a program: code made at run time, libraries from
//! elsewhere and the window system's calls.

#![allow(unsafe_code, reason = "a token and mitigations are the system's own calls")]

use std::ffi::c_void;
use std::mem::size_of;

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TokenIsAppContainer};
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcessToken, PROCESS_MITIGATION_POLICY, ProcessChildProcessPolicy,
    ProcessDynamicCodePolicy, ProcessExtensionPointDisablePolicy, ProcessImageLoadPolicy,
    ProcessSystemCallDisablePolicy, SetProcessMitigationPolicy,
};

use super::Open;

impl From<windows::core::Error> for Open {
    fn from(_: windows::core::Error) -> Self {
        Self
    }
}

pub(super) fn close() -> Result<(), Open> {
    if !is_confined()? {
        return Err(Open);
    }
    mitigations()
}

fn is_confined() -> Result<bool, Open> {
    let mut token = HANDLE::default();
    let mut is = 0_u32;
    let mut size = 0;
    // SAFETY: the answer is one word, which is there to be written to, and
    // the token is closed after its last use.
    unsafe {
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token)?;
        let asked = GetTokenInformation(
            token,
            TokenIsAppContainer,
            Some((&raw mut is).cast::<c_void>()),
            size_of::<u32>() as u32,
            &raw mut size,
        );
        let _ = CloseHandle(token);
        asked?;
    }
    Ok(is != 0)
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
