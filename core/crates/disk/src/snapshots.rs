//! The snapshots that Time Machine keeps on the Mac's own disk. They are listed
//! and never touched: macOS removes them by itself when it needs the room.

use std::path::Path;
use std::time::Duration;

use jiff::civil::DateTime;
use overterm_platform::process::{Cancel, Command, Environment, Keep, Processes, Run};

use crate::system::Os;

pub const NOT_READ: &str = "tmutil didn’t answer: the snapshots aren’t read";

/// Of a list longer than this the rest is left out.
const LONGEST: usize = 200_000;
const PATIENCE: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    /// `com.apple.TimeMachine.2026-12-08-101500.local`
    pub name: String,
    /// In the computer's own time, as its name says it.
    pub at: Option<DateTime>,
}

/// What there is to say of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Snapshots {
    /// The system has none of this kind.
    Absent,
    /// Why they aren't known.
    Unread(&'static str),
    Listed(Vec<Snapshot>),
}

/// Asks `tmutil` for those of the system's disk: `/usr/bin/tmutil`, or a
/// stand-in. It lists them without asking the person for anything. Blocks, for
/// five seconds at most.
pub fn read(processes: &Processes, environment: &Environment, tmutil: &Path) -> Snapshots {
    if Os::HERE != Os::Mac {
        return Snapshots::Absent;
    }
    let command =
        Command::new(tmutil, environment.clone()).args(["listlocalsnapshots", "/"]).directory("/");
    let run = Run::new(command).timeout(Some(PATIENCE)).keep_stdout(Keep::First(LONGEST));
    match processes.run(run, &Cancel::default()) {
        Ok(ended) if ended.succeeded() => {
            Snapshots::Listed(listed(&String::from_utf8_lossy(&ended.stdout)))
        }
        _ => Snapshots::Unread(NOT_READ),
    }
}

/// One a line, under a line that says of which disk.
fn listed(said: &str) -> Vec<Snapshot> {
    let names = said.lines().map(str::trim).filter(|line| line.starts_with("com.apple."));
    names.map(|name| Snapshot { name: name.to_owned(), at: at(name) }).collect()
}

fn at(name: &str) -> Option<DateTime> {
    name.split('.').find_map(|part| DateTime::strptime("%Y-%m-%d-%H%M%S", part).ok())
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    #[test]
    fn a_snapshot_is_told_by_its_name() {
        let all = listed(
            "Snapshots for disk /:\n\
             com.apple.TimeMachine.2026-12-08-101500.local\n\
             com.apple.os.update-0A1B2C\n\n",
        );
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].at, Some(date(2026, 12, 8).at(10, 15, 0, 0)));
        assert_eq!(all[1].at, None);
        assert!(listed("tmutil: no such disk").is_empty());
    }
}
