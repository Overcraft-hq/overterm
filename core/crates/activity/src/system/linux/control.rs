//! Changing a process on Linux: by a descriptor of it, which reaches the
//! process that had the number when it was opened, or nobody.

use std::os::fd::OwnedFd;

use rustix::process::{Pid, PidfdFlags, pidfd_open, pidfd_send_signal};

use super::here::{Folder, Linux};
use super::text;
use crate::signal::{Priority, Signal};
use crate::system::control::{Control, Fault, Pinned};
use crate::system::unix;

impl Control for Linux {
    fn pin(&self, pid: u32) -> Option<Box<dyn Pinned + '_>> {
        let number = i32::try_from(pid).ok().and_then(Pid::from_raw)?;
        let handle = pidfd_open(number, PidfdFlags::empty()).ok()?;
        // The folder's process is whoever has the number a moment later. When
        // that is another, this one has ended, and its handle reaches nobody.
        let folder = Folder::open(pid)?;
        let program = program(&folder)?;
        Some(Box::new(Handle { handle, folder, program }))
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
        let Priority::Nice(nice) = priority else { return Err(Fault::Missing) };
        unix::set_nice(pid, nice)?;
        // A thread's here, not a process's: those that it has already keep
        // theirs. A second time for the ones that were started meanwhile.
        for _ in 0..2 {
            let threads = Folder::open(pid).map(|folder| folder.threads()).unwrap_or_default();
            for thread in threads.into_iter().filter(|thread| *thread != pid) {
                match unix::set_nice(thread, nice) {
                    // It ended.
                    Ok(()) | Err(Fault::Gone) => {}
                    Err(fault) => return Err(fault),
                }
            }
        }
        Ok(())
    }
}

struct Handle {
    handle: OwnedFd,
    folder: Folder,
    program: (Vec<u8>, u64),
}

impl Pinned for Handle {
    fn path(&self) -> Option<String> {
        text::path(&self.folder.link("exe")?)
    }

    fn send(&self, signal: Signal) -> Result<(), Fault> {
        Ok(pidfd_send_signal(&self.handle, unix::signal(signal))?)
    }

    fn is_same(&self) -> Option<bool> {
        program(&self.folder).map(|now| now == self.program)
    }
}

/// Which file, and where its stack begins: elsewhere each time that a program
/// is started, the same file's too.
fn program(folder: &Folder) -> Option<(Vec<u8>, u64)> {
    let stat = folder.stat().filter(|stat| !matches!(stat.state, 'Z' | 'X'))?;
    Some((folder.link("exe")?, stat.stack))
}
