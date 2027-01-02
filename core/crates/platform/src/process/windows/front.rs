//! What a terminal has in front. A console knows no such thing, only who is in
//! it, and that only from inside. So it is taken from how shells work: one
//! waits for a program it has started, unless told not to.

use super::id::{Running, everyone};
use super::windowed::One;
use crate::process::ProcessId;
use std::path::Path;

/// Programs that start others for a person and wait for them.
const SHELLS: &[&str] =
    &["cmd", "powershell", "pwsh", "bash", "sh", "zsh", "fish", "nu", "elvish", "xonsh", "yori"];

/// The console the system keeps for a program that has one of its own.
const CONSOLE: &str = "conhost.exe";

/// The newest program that `first`, the terminal's, waits for if it is a
/// shell, and so on through shells in shells; else `first` itself.
///
/// Not only what is in the terminal's job, which what Git's bash starts isn't.
pub(super) fn front(first: ProcessId) -> u32 {
    let everyone = everyone();
    let mut front = (first.pid, first.start);
    // The same shell as the terminal's, for which that one only waits.
    let mut itself = None;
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
            .filter_map(|one| One::of(one.pid))
            // One older than its parent had another, whose number it was.
            .filter(|one| !one.is_windowed && one.start >= front.1)
            .max_by_key(|one| one.start);
        let Some(next) = next else { break };
        if front.0 == first.pid && only_starts(first, next.pid, next.start) {
            itself = Some(next.pid);
        }
        front = (next.pid, next.start);
    }
    if itself == Some(front.0) { first.pid } else { front.0 }
}

/// Whether `first` is there only for the other to run: Git's `bin\bash.exe`
/// sets up what Git's programs need, starts `usr\bin\bash.exe` and waits. To a
/// person they are one shell.
fn only_starts(first: ProcessId, pid: u32, start: u64) -> bool {
    let programs = first.program().zip(ProcessId { pid, start, boot: 0 }.program());
    programs.is_some_and(|(first, other)| is_real_one(&first, &other))
}

fn is_real_one(first: &Path, other: &Path) -> bool {
    let real = first.parent().and_then(Path::parent).zip(first.file_name());
    real.is_some_and(|(root, name)| {
        root.join("usr").join("bin").join(name).as_os_str().eq_ignore_ascii_case(other)
    })
}

fn is_shell(file: &str) -> bool {
    let name = file.rsplit_once('.').map_or(file, |(name, _)| name);
    SHELLS.iter().any(|shell| name.eq_ignore_ascii_case(shell))
}
