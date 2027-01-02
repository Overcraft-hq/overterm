//! What it takes to change another process. Only
//! [`Signals`](crate::signals::Signals) has it: every check is made there.

use super::System;
use crate::signal::{Priority, Signal};

pub trait Control: System {
    /// Holds on to whatever has this number now, and to nothing that has it
    /// later. `None` where that can't be had.
    fn pin(&self, pid: u32) -> Option<Box<dyn Pinned + '_>>;

    /// By its number, for a system that has nothing better.
    fn send(&self, pid: u32, signal: Signal) -> Result<(), Fault>;

    fn send_to_group(&self, group: u32, signal: Signal) -> Result<(), Fault>;

    fn session(&self, pid: u32) -> Option<u32>;

    /// This process: nothing is ever sent to it. A made-up computer has a number of
    /// its own for it, or one of its programs could have the number of the test itself.
    fn own(&self) -> u32 {
        std::process::id()
    }

    /// The group this process is in.
    fn own_group(&self) -> Option<u32>;

    fn set_priority(&self, pid: u32, priority: Priority) -> Result<(), Fault>;

    /// Asks an app to quit as its menu does, if the app that has this number
    /// runs `path`. False when nobody was asked.
    fn quit(&self, _pid: u32, _path: &str, _force: bool) -> bool {
        false
    }
}

pub trait Pinned {
    /// The file it runs. `None` when it is gone, or its file is.
    fn path(&self) -> Option<String>;

    fn send(&self, signal: Signal) -> Result<(), Fault>;

    /// Whether it runs the program still that it ran when it was pinned.
    /// `None` when it has ended.
    fn is_same(&self) -> Option<bool>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// Nobody was reached.
    Gone,
    /// This system has no such thing.
    Missing,
    /// The system's number for why.
    Code(i32),
}
