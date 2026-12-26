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

use std::ffi::c_void;
use std::io;
use std::marker::PhantomData;
use std::mem::size_of_val;
use std::os::windows::io::OwnedHandle;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{
    ERROR_ALREADY_EXISTS, ERROR_FILE_NOT_FOUND, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0,
};
use windows::Win32::Security::Isolation::{
    CreateAppContainerProfile, DeleteAppContainerProfile, DeriveAppContainerSidFromAppContainerName,
};
use windows::Win32::Security::{
    FreeSid, GetLengthSid, GetTokenInformation, PSID, SECURITY_CAPABILITIES, TOKEN_QUERY,
    TOKEN_USER, TokenUser,
};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, GetCurrentProcess, OpenEventW, OpenProcessToken, ReleaseMutex,
    SYNCHRONIZATION_SYNCHRONIZE, WaitForSingleObject,
};
use windows::core::{HSTRING, PCWSTR, w};

use crate::win32::{error, owned, raw};

const THE_APPS: PCWSTR = w!("overterm.confined");
const ISOLATED: PCWSTR = w!("overterm.confined.isolated");

/// What a program is started with.
pub(super) struct Container {
    sid: Sid,
    passing: Option<Passing>,
}

impl Container {
    /// For a moment after a profile was taken away the system refuses a new
    /// one, each time with another error.
    pub(super) fn new() -> io::Result<Self> {
        let deadline = Instant::now() + Duration::from_secs(1);
        loop {
            match Self::try_new() {
                Err(_) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                made => return made,
            }
        }
    }

    fn try_new() -> io::Result<Self> {
        let _making = Making::begin()?;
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

/// Sees that there is a profile of this name; the container's number.
fn profile(name: PCWSTR) -> io::Result<Sid> {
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

/// Held by whoever makes a profile or takes one away, in any process: the
/// system's calls for it don't bear another at the same moment. The thread
/// that has it may take it again.
struct Making {
    mutex: OwnedHandle,
    /// Only that thread can let go of it.
    _of_this_thread: PhantomData<*const ()>,
}

impl Making {
    fn begin() -> io::Result<Self> {
        let name = object("making")?;
        // SAFETY: the name is there for the call, and the new handle, open
        // while it is waited for, is nobody else's.
        let (mutex, answer) = unsafe {
            let mutex = owned(CreateMutexW(None, false, &name).map_err(error)?);
            let answer = WaitForSingleObject(raw(&mutex), 10_000);
            (mutex, answer)
        };
        match answer {
            // Who had it may have died with it.
            WAIT_OBJECT_0 | WAIT_ABANDONED => Ok(Self { mutex, _of_this_thread: PhantomData }),
            _ => Err(io::ErrorKind::TimedOut.into()),
        }
    }
}

impl Drop for Making {
    fn drop(&mut self) {
        // SAFETY: the handle is open, and this thread has the mutex.
        let _ = unsafe { ReleaseMutex(raw(&self.mutex)) };
    }
}

/// That somebody needs the isolated runs' profile: a named object, which is
/// there for as long as any process has it open, and nowhere on the disk. One
/// that dies has it no longer.
pub(super) struct Passing(Option<OwnedHandle>);

impl Passing {
    fn begin() -> io::Result<Self> {
        let name = object("isolated")?;
        // SAFETY: the name is there for the call, and the handle is nobody
        // else's, whether the object was there or is new.
        unsafe { Ok(Self(Some(owned(CreateEventW(None, true, false, &name).map_err(error)?)))) }
    }

    fn is_anybodys() -> bool {
        let Ok(name) = object("isolated") else { return true };
        // SAFETY: the same.
        match unsafe { OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, false, &name) } {
            Ok(handle) => {
                // SAFETY: it is open and nobody else's.
                drop(unsafe { owned(handle) });
                true
            }
            Err(error) => error.code() != ERROR_FILE_NOT_FOUND.to_hresult(),
        }
    }
}

impl Drop for Passing {
    fn drop(&mut self) {
        let making = Making::begin();
        drop(self.0.take());
        if making.is_ok() && !Self::is_anybodys() {
            // SAFETY: the name is ended by a zero. What can't be taken away
            // now is by the next.
            let _ = unsafe { DeleteAppContainerProfile(ISOLATED) };
        }
    }
}

/// The name of an object for all sessions of the person: one at the computer
/// and one over ssh have the same profiles, and another person has others.
fn object(what: &str) -> io::Result<HSTRING> {
    // The longest number there is has 68 bytes, after a pointer and a word.
    let mut answer = [0_u64; 16];
    let mut token = HANDLE::default();
    let mut size = 0;
    // SAFETY: the answer has as many bytes as is said, enough and aligned for
    // what it begins with, whose number points into it. The token is closed by
    // its owner.
    let person = unsafe {
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token).map_err(error)?;
        let token = owned(token);
        let room = size_of_val(&answer) as u32;
        let into = answer.as_mut_ptr().cast::<c_void>();
        GetTokenInformation(raw(&token), TokenUser, Some(into), room, &raw mut size)
            .map_err(error)?;
        let person = (*answer.as_ptr().cast::<TOKEN_USER>()).User.Sid;
        std::slice::from_raw_parts(person.0.cast::<u8>(), GetLengthSid(person) as usize)
    };
    let person: String = person.iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(format!(r"Global\overterm.confined.{what}.{person}").into())
}
