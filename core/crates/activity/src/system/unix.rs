//! What macOS and Linux have alike to change a process by its number.

use rustix::io::Errno;
use rustix::process::{self, Pid};

use super::control::Fault;
use crate::signal::Signal;

pub fn signal(signal: Signal) -> process::Signal {
    match signal {
        Signal::HangUp => process::Signal::HUP,
        Signal::Interrupt => process::Signal::INT,
        Signal::Quit => process::Signal::QUIT,
        Signal::Terminate => process::Signal::TERM,
        Signal::User1 => process::Signal::USR1,
        Signal::User2 => process::Signal::USR2,
        Signal::Kill => process::Signal::KILL,
        Signal::Stop => process::Signal::STOP,
        Signal::Continue => process::Signal::CONT,
    }
}

impl From<Errno> for Fault {
    fn from(errno: Errno) -> Self {
        if errno == Errno::SRCH { Self::Gone } else { Self::Code(errno.raw_os_error()) }
    }
}

/// Never 0, which is every process of this one's group, nor the first, nor
/// one that is negative, a group.
fn one(pid: u32) -> Result<Pid, Fault> {
    let pid = i32::try_from(pid).ok().filter(|pid| *pid > 1).and_then(Pid::from_raw);
    pid.ok_or(Fault::Gone)
}

pub fn send(pid: u32, to_send: Signal) -> Result<(), Fault> {
    Ok(process::kill_process(one(pid)?, signal(to_send))?)
}

pub fn send_to_group(group: u32, to_send: Signal) -> Result<(), Fault> {
    Ok(process::kill_process_group(one(group)?, signal(to_send))?)
}

pub fn session(pid: u32) -> Option<u32> {
    let session = process::getsid(Some(one(pid).ok()?)).ok()?;
    Some(session.as_raw_nonzero().get().cast_unsigned())
}

pub fn own_group() -> Option<u32> {
    Some(process::getpgrp().as_raw_nonzero().get().cast_unsigned())
}

pub fn set_nice(pid: u32, nice: i8) -> Result<(), Fault> {
    Ok(process::setpriority_process(Some(one(pid)?), i32::from(nice))?)
}
