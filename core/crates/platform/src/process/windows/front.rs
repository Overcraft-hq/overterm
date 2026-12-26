//! What a terminal has in front. A console knows no such thing, only who is in
//! it, and that only from inside. So it is taken from how shells work: one
//! waits for a program it has started, unless told not to.

use super::id::{Running, everyone};
use super::job::Job;
use super::windowed::One;
use crate::process::ProcessId;

/// Programs that start others for a person and wait for them.
const SHELLS: &[&str] =
    &["cmd", "powershell", "pwsh", "bash", "sh", "zsh", "fish", "nu", "elvish", "xonsh", "yori"];

/// The console the system keeps for a program that has one of its own.
const CONSOLE: &str = "conhost.exe";

/// The newest program that `first`, the terminal's, waits for if it is a
/// shell, and so on through shells in shells; else `first` itself.
pub(super) fn front(first: ProcessId, job: &Job) -> u32 {
    let everyone = everyone();
    let mut front = (first.pid, first.start);
    // Nobody has that many shells in each other.
    for _ in 0..32 {
        let of_front = |one: &&Running| one.parent == front.0;
        if !everyone.iter().any(|one| one.pid == front.0 && is_shell(&one.name)) {
            break;
        }
        let is_elsewhere = |pid| {
            everyone.iter().any(|one| one.parent == pid && one.name.eq_ignore_ascii_case(CONSOLE))
        };
        let next = everyone
            .iter()
            .filter(of_front)
            .filter(|one| !is_elsewhere(one.pid))
            .filter_map(|one| One::of(one.pid, job))
            // One older than its parent had another, whose number it was.
            .filter(|one| !one.is_windowed && one.start >= front.1)
            .max_by_key(|one| one.start);
        let Some(next) = next else { break };
        front = (next.pid, next.start);
    }
    front.0
}

fn is_shell(file: &str) -> bool {
    let name = file.rsplit_once('.').map_or(file, |(name, _)| name);
    SHELLS.iter().any(|shell| name.eq_ignore_ascii_case(shell))
}
