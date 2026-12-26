//! An `AppContainer`: what a program is put in as it starts and can't leave.
//! Its rights are the container's and no longer the person's, and one without
//! capabilities has almost none.
//!
//! The system starts nothing in a container it has no profile of: a folder
//! and keys in the person's part of the registry, for an app of the Store to
//! keep its things in. Ours keep nothing, but the profile has to be there. The
//! app's is made with its first confined program and stays on the computer:
//!
//! - `%LOCALAPPDATA%\Packages\overterm.confined`
//! - `HKEY_CURRENT_USER\Software\Classes\Local Settings\Software\Microsoft\
//!   Windows\CurrentVersion\AppContainer`, in `Mappings` and in `Storage`
//!
//! `DeleteAppContainerProfile` takes all of it away, which is an uninstaller's
//! to do. Isolated runs and tests have another, gone when the last of them has
//! no confined program any more.
//!
//! **All of an app's confined programs are in the one container**, so they are
//! not closed off from each other: to the system they are the same app, which
//! may open its own processes and what it has named. One that a file has taken
//! over could read and change another that runs at the same moment.

#![allow(unsafe_code, reason = "a container and its profile have no safe wrapper")]

use std::fs::File;
use std::io;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::ERROR_ALREADY_EXISTS;
use windows::Win32::Security::Isolation::{
    CreateAppContainerProfile, DeleteAppContainerProfile, DeriveAppContainerSidFromAppContainerName,
};
use windows::Win32::Security::{FreeSid, PSID, SECURITY_CAPABILITIES};
use windows::core::{PCWSTR, w};

use crate::win32::error;

const THE_APPS: PCWSTR = w!("overterm.confined");
const ISOLATED: PCWSTR = w!("overterm.confined.isolated");

/// What a program is started with.
pub(super) struct Container {
    sid: Sid,
    passing: Option<Passing>,
}

impl Container {
    pub(super) fn new() -> io::Result<Self> {
        if crate::platform::is_the_persons_app() {
            return Ok(Self { sid: profile(THE_APPS)?, passing: None });
        }
        let passing = Passing::begin()?;
        Ok(Self { sid: profile(ISOLATED)?, passing: Some(passing) })
    }

    /// Without any. It points at the container's number, so it is not to
    /// outlive `self`.
    pub(super) fn capabilities(&self) -> SECURITY_CAPABILITIES {
        SECURITY_CAPABILITIES { AppContainerSid: self.sid.0, ..Default::default() }
    }

    /// To be kept for as long as the program runs.
    pub(super) fn passing(self) -> Option<Passing> {
        self.passing
    }
}

/// Held by whoever makes a profile or takes one away. The system's calls for
/// it don't bear another at the same moment.
static MAKING: Mutex<()> = Mutex::new(());

fn making() -> MutexGuard<'static, ()> {
    MAKING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Sees that there is a profile of this name; the container's number. Another
/// process may be about it too, and for a moment after one was taken away the
/// system refuses a new one, each time with another error.
fn profile(name: PCWSTR) -> io::Result<Sid> {
    let _making = making();
    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        match try_profile(name) {
            Err(_) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            made => return made,
        }
    }
}

fn try_profile(name: PCWSTR) -> io::Result<Sid> {
    // SAFETY: the names are ended by a zero, and `Sid` frees what is answered.
    let made = unsafe { CreateAppContainerProfile(name, name, name, None) };
    let sid = match made {
        // SAFETY: the same.
        Err(error) if error.code() == ERROR_ALREADY_EXISTS.to_hresult() => unsafe {
            DeriveAppContainerSidFromAppContainerName(name)
        },
        made => made,
    };
    sid.map(Sid).map_err(error)
}

struct Sid(PSID);

impl Drop for Sid {
    fn drop(&mut self) {
        // SAFETY: the system made it, for this call to free.
        unsafe { FreeSid(self.0) };
    }
}

/// That somebody needs the isolated runs' profile: a shared lock on a file of
/// the temporary folder, which stays there, empty. Other processes have
/// theirs, and the lock of one that dies goes with it.
pub(super) struct Passing(File);

impl Passing {
    /// Waits while another takes the profile away.
    fn begin() -> io::Result<Self> {
        let path = std::env::temp_dir().join("overterm.confined.isolated.lock");
        let file = File::options().create(true).truncate(false).write(true).open(path)?;
        file.lock_shared()?;
        Ok(Self(file))
    }
}

impl Drop for Passing {
    fn drop(&mut self) {
        let _making = making();
        // All of it is only to be had when nobody has a share.
        if self.0.unlock().is_ok() && self.0.try_lock().is_ok() {
            // SAFETY: the name is ended by a zero. What can't be taken away
            // now is by the next.
            let _ = unsafe { DeleteAppContainerProfile(ISOLATED) };
        }
    }
}
