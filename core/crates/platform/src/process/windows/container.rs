//! An `AppContainer`: what a program is put in as it starts and can't leave.
//! Its rights are the container's and no longer the person's, and one without
//! capabilities has almost none.

#![allow(unsafe_code, reason = "a container's name has no safe wrapper")]

use std::ffi::OsStr;
use std::io;
use std::sync::atomic::{AtomicU32, Ordering};

use windows::Win32::Security::Isolation::DeriveAppContainerSidFromAppContainerName;
use windows::Win32::Security::{FreeSid, PSID, SECURITY_CAPABILITIES};
use windows::core::PCWSTR;

use super::line::wide;
use crate::win32::error;

/// Only its number, made from a name. An app of the Store has a profile
/// besides, a folder and a key of the registry that stay on the computer: that
/// is for keeping things, and nothing in here keeps any.
pub(super) struct Container(PSID);

impl Container {
    /// Another one for each program: two in the same one could reach each other.
    pub(super) fn new() -> io::Result<Self> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("overterm.confined.{}.{number}", std::process::id());
        let name = wide(OsStr::new(&name)).map_err(io::Error::other)?;
        // SAFETY: the name is ended by a zero and there for the call. What it
        // answers is freed once, below.
        let sid = unsafe { DeriveAppContainerSidFromAppContainerName(PCWSTR(name.as_ptr())) };
        sid.map(Self).map_err(error)
    }

    /// Without any. It points at the container's number, so it is not to
    /// outlive `self`.
    pub(super) fn capabilities(&self) -> SECURITY_CAPABILITIES {
        SECURITY_CAPABILITIES { AppContainerSid: self.0, ..Default::default() }
    }
}

impl Drop for Container {
    fn drop(&mut self) {
        // SAFETY: the system made it, for this call to free.
        unsafe { FreeSid(self.0) };
    }
}
