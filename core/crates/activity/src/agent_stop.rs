//! What an agent may stop by itself: only what it started, found below it in
//! the process tree. A pane's tag isn't enough, which a tmux and an app that
//! were started from the pane carry too.

use std::collections::HashMap;
use std::time::Duration;

use crate::process::Id;
use crate::signal::Signal;
use crate::snapshot::Snapshot;

/// How far up an agent is looked for.
const DEPTH: usize = 64;

/// The process that an agent named. `start`: as it was told it, so that a
/// number that somebody else has by now isn't taken for it.
pub fn named(pid: i64, start: Option<u64>, snapshot: &Snapshot) -> Result<Id, String> {
    let process = u32::try_from(pid)
        .ok()
        .filter(|pid| *pid > 1)
        .and_then(|pid| snapshot.table.with_pid(pid))
        .ok_or_else(|| format!("pid {pid} isn’t running: nothing was asked."))?;
    if start.is_some_and(|start| start != process.id.start) {
        return Err(format!("pid {pid} is another process now: nothing was asked."));
    }
    Ok(process.id)
}

/// Why the agent of the pane with this tag may not stop `id`.
pub fn refusal(id: Id, tag: &str, snapshot: &Snapshot) -> Option<&'static str> {
    let Some((agent, _)) = snapshot.pane(tag).and_then(|pane| pane.agent) else {
        return Some(
            "No agent runs in your pane now: Overterm stops a process only for the agent that \
             started it.",
        );
    };
    if id == agent {
        return Some("That’s you: Overterm doesn’t stop the agent asking.");
    }
    let is_below = snapshot.table.ancestors(id).take(DEPTH).any(|above| above.id == agent);
    (!is_below).then_some(
        "Not yours: only what you started — your own processes, under you in your pane — can be \
         stopped this way. Ask the person about anything else.",
    )
}

/// Whom agents asked to end, and when: only those may be killed, and soon
/// after.
#[derive(Debug, Clone, Default)]
pub struct Asked(HashMap<Id, u64>);

impl Asked {
    pub const WINDOW: Duration = Duration::from_secs(120);

    /// `now`: on any clock in microseconds that only goes forward.
    pub fn sent(&mut self, id: Id, now: u64) {
        self.0.retain(|_, sent| is_recent(*sent, now));
        self.0.insert(id, now);
    }

    /// Was `id` asked to end by an agent a short while ago?
    pub fn is_recent(&self, id: Id, now: u64) -> bool {
        self.0.get(&id).is_some_and(|sent| is_recent(*sent, now))
    }

    pub fn refusal(&self, signal: Signal, id: Id, now: u64) -> Option<&'static str> {
        (signal == Signal::Kill && !self.is_recent(id, now)).then_some(
            "KILL only after a TERM: call proc_stop with TERM first, and KILL only if it is still \
             running within two minutes.",
        )
    }
}

fn is_recent(sent: u64, now: u64) -> bool {
    now.saturating_sub(sent) < Asked::WINDOW.as_micros() as u64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made::{Program, Readings, one_pane};
    use crate::process::Os;

    #[test]
    fn an_agent_stops_only_what_it_started() {
        let (computer, context) = one_pane(Os::Mac);
        let agent = computer.add(Program::new(1_110, 1_101, "claude").on(3));
        let server = computer.add(Program::new(1_111, 1_110, "acme-server").on(3).group(1_110));
        let worker = computer.add(Program::new(1_112, 1_111, "acme-worker"));
        let job = computer.add(Program::new(1_120, 1_101, "acme-job").on(3));
        let tmux = computer.add(Program::new(1_130, 1, "tmux").tag("pane-a"));
        let snapshot = Readings::of(&computer).everything(&context);
        assert_eq!(refusal(server, "pane-a", &snapshot), None);
        assert_eq!(refusal(worker, "pane-a", &snapshot), None);
        assert!(refusal(agent, "pane-a", &snapshot).unwrap().starts_with("That’s you"));
        for other in [job, tmux, Id::new(1_101, 1_101_000)] {
            assert!(refusal(other, "pane-a", &snapshot).unwrap().starts_with("Not yours"));
        }
        assert!(refusal(server, "pane-b", &snapshot).unwrap().starts_with("No agent"));

        assert_eq!(named(1_111, None, &snapshot), Ok(server));
        assert_eq!(named(1_111, Some(server.start), &snapshot), Ok(server));
        assert!(named(1_111, Some(7), &snapshot).unwrap_err().contains("another process now"));
        for pid in [-1_111, 0, 1, 9_999, i64::MAX] {
            assert!(named(pid, None, &snapshot).unwrap_err().contains("isn’t running"), "{pid}");
        }
    }

    #[test]
    fn an_agent_kills_only_what_it_asked_to_end() {
        let (one, other) = (Id::new(1_111, 1), Id::new(1_111, 2));
        let mut asked = Asked::default();
        assert!(asked.refusal(Signal::Kill, one, 0).is_some());
        assert_eq!(asked.refusal(Signal::Terminate, one, 0), None);
        asked.sent(one, 1_000_000);
        assert_eq!(asked.refusal(Signal::Kill, one, 120_999_999), None);
        assert!(asked.refusal(Signal::Kill, one, 121_000_000).is_some());
        // The number isn't the process.
        assert!(asked.refusal(Signal::Kill, other, 2_000_000).is_some());
        asked.sent(other, 200_000_000);
        assert_eq!(asked.0.len(), 1);
    }
}
