//! Changing a process on macOS: by its audit token, which reaches the program
//! that it names or nothing.

use std::io;
use std::path::PathBuf;

use objc2_app_kit::NSRunningApplication;

use super::{Mac, calls};
use crate::signal::{Priority, Signal};
use crate::system::control::{Control, Fault, Pinned};
use crate::system::unix;

impl Control for Mac {
    fn pin(&self, pid: u32) -> Option<Box<dyn Pinned + '_>> {
        let token = calls::sends_by_token().then(|| calls::token(pid))??;
        Some(Box::new(Handle { pid, token }))
    }

    fn send(&self, pid: u32, signal: Signal) -> Result<(), Fault> {
        unix::send(pid, signal)
    }

    fn send_to_group(&self, group: u32, signal: Signal) -> Result<(), Fault> {
        unix::send_to_group(group, signal)
    }

    fn session(&self, pid: u32) -> Option<u32> {
        unix::session(pid)
    }

    fn own_group(&self) -> Option<u32> {
        unix::own_group()
    }

    fn set_priority(&self, pid: u32, priority: Priority) -> Result<(), Fault> {
        match priority {
            Priority::Background => calls::set_background(pid, true).map_err(fault),
            Priority::Normal => calls::set_background(pid, false).map_err(fault),
            Priority::Nice(nice) => unix::set_nice(pid, nice),
        }
    }

    fn quit(&self, pid: u32, path: &str, force: bool) -> bool {
        let app = i32::try_from(pid)
            .ok()
            .and_then(NSRunningApplication::runningApplicationWithProcessIdentifier);
        let Some(app) = app else { return false };
        // The file of the bundle. A launcher that became a runtime isn't it.
        let file = app.executableURL().and_then(|url| url.path());
        let real = |path: &str| PathBuf::from(path).canonicalize().ok();
        if file.and_then(|file| real(&file.to_string())).is_none_or(|file| Some(file) != real(path))
        {
            return false;
        }
        if force { app.forceTerminate() } else { app.terminate() }
    }
}

struct Handle {
    pid: u32,
    token: calls::Token,
}

impl Pinned for Handle {
    fn path(&self) -> Option<String> {
        calls::token_path(self.token)
    }

    fn send(&self, signal: Signal) -> Result<(), Fault> {
        calls::signal_token(self.token, unix::signal(signal).as_raw()).map_err(fault)
    }

    fn is_same(&self) -> Option<bool> {
        const VERSION: usize = 7;
        calls::token(self.pid).map(|now| now[VERSION] == self.token[VERSION])
    }
}

fn fault(error: io::Error) -> Fault {
    match error.raw_os_error() {
        Some(libc::ESRCH) => Fault::Gone,
        Some(code) => Fault::Code(code),
        None => Fault::Missing,
    }
}
