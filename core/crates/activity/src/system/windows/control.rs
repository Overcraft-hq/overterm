//! Changing a process on Windows: by a handle, which is on the process that it
//! was opened for. Its number is nobody else's as long as it is open, and what
//! it runs never changes here.

use windows::Win32::System::Threading::{
    BELOW_NORMAL_PRIORITY_CLASS, IDLE_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS,
};

use super::calls::{self, Handle, Rights};
use super::here::Windows;
use crate::signal::{Priority, Signal};
use crate::system::control::{Control, Fault, Pinned};

impl Control for Windows {
    fn pin(&self, pid: u32) -> Option<Box<dyn Pinned + '_>> {
        Some(Box::new(Held(calls::open(pid, Rights::End).ok()?)))
    }

    /// There are none but to end it, and never by its number.
    fn send(&self, _: u32, _: Signal) -> Result<(), Fault> {
        Err(Fault::Missing)
    }

    fn send_to_group(&self, _: u32, _: Signal) -> Result<(), Fault> {
        Err(Fault::Missing)
    }

    fn session(&self, _: u32) -> Option<u32> {
        None
    }

    fn own_group(&self) -> Option<u32> {
        None
    }

    fn set_priority(&self, pid: u32, priority: Priority) -> Result<(), Fault> {
        let class = match priority {
            Priority::Background => IDLE_PRIORITY_CLASS,
            Priority::Normal => NORMAL_PRIORITY_CLASS,
            Priority::Nice(_) => BELOW_NORMAL_PRIORITY_CLASS,
        };
        let process = calls::open(pid, Rights::SetPriority).map_err(|_| Fault::Gone)?;
        calls::set_priority(&process, class).map_err(Fault::Code)
    }
}

struct Held(Handle);

impl Pinned for Held {
    fn path(&self) -> Option<String> {
        if calls::has_ended(&self.0) { None } else { calls::path(&self.0) }
    }

    fn send(&self, signal: Signal) -> Result<(), Fault> {
        if signal != Signal::Kill {
            return Err(Fault::Missing);
        }
        match calls::end(&self.0) {
            Ok(()) => Ok(()),
            // One that is ending already can't be ended.
            Err(_) if calls::has_ended(&self.0) => Err(Fault::Gone),
            Err(code) => Err(Fault::Code(code)),
        }
    }

    fn is_same(&self) -> Option<bool> {
        (!calls::has_ended(&self.0)).then_some(true)
    }
}
