//! What Clean Up Merged says of a merged worktree that stays because something
//! runs in it, and when the person may have that stopped and the worktree
//! removed after all. The window finds both out, asks and stops.

use crate::text;

/// A merged worktree that is kept.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Held {
    pub name: String,
    /// What runs in it, each in its own words: `node (pid 4000) — runs in it`.
    pub processes: Vec<String>,
    /// So many of them may be asked to end.
    pub stoppable: usize,
    /// All that runs in it is listed.
    pub is_complete: bool,
    /// Something in it isn't committed: it couldn't be removed.
    pub is_dirty: bool,
}

/// So many processes are named under one.
const NAMED: usize = 5;

impl Held {
    /// `2 processes run in it`.
    pub fn reason(&self) -> String {
        let count = self.processes.len() as u64;
        text::count(count, "process runs in it", "processes run in it")
    }

    /// Why stopping them and removing it isn't offered; `None`: it is.
    pub fn not_offered(&self) -> Option<&'static str> {
        if !self.is_complete {
            Some("the listing may be incomplete — it stays")
        } else if self.is_dirty {
            Some("it has uncommitted changes — it stays")
        } else if self.processes.is_empty() || self.stoppable < self.processes.len() {
            Some("not every one can be stopped here — it stays")
        } else {
            None
        }
    }

    /// It, and what runs in it below.
    pub fn lines(&self) -> Vec<String> {
        let mut lines = vec![format!("• {} — {}:", text::shown(&self.name), self.reason())];
        let processes = self.processes.iter().take(NAMED);
        lines.extend(processes.map(|one| format!("    {}", text::shown(one))));
        if self.processes.len() > NAMED {
            lines.push(format!("    …and {} more", self.processes.len() - NAMED));
        }
        lines.extend(self.not_offered().map(|why| format!("    ({why})")));
        lines
    }
}

/// What the box beside the question says of those that are offered. It isn't
/// ticked by itself. `None`: none is.
pub fn stop_and_remove(kept: &[Held]) -> Option<String> {
    let offered: Vec<&Held> = kept.iter().filter(|held| held.not_offered().is_none()).collect();
    let processes: usize = offered.iter().map(|held| held.processes.len()).sum();
    let processes = match processes {
        1 => "its process".to_owned(),
        count => format!("their {count} processes"),
    };
    let which = match offered[..] {
        [] => return None,
        [one] => format!("“{}”", text::shown(&one.name)),
        _ => format!("{} kept worktrees", offered.len()),
    };
    Some(format!("Also stop {processes} and remove {which}…"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(count: usize) -> Held {
        let line = |at| format!("node (pid {}) — runs in it", 4000 + at);
        Held {
            name: "web".to_owned(),
            processes: (0..count).map(line).collect(),
            stoppable: count,
            is_complete: true,
            is_dirty: false,
        }
    }

    #[test]
    fn what_runs_in_it_is_listed_under_it() {
        let two = [
            "• web — 2 processes run in it:",
            "    node (pid 4000) — runs in it",
            "    node (pid 4001) — runs in it",
        ];
        assert_eq!(held(2).lines(), two);
        let many = held(7).lines();
        assert_eq!((many.len(), many[6].as_str()), (7, "    …and 2 more"));
        assert_eq!(held(1).reason(), "1 process runs in it");
    }

    #[test]
    fn it_is_offered_only_where_all_of_them_can_be_stopped() {
        assert_eq!(held(2).not_offered(), None);
        for (one, why) in [
            (
                Held { is_complete: false, ..held(2) },
                "    (the listing may be incomplete — it stays)",
            ),
            (
                Held { stoppable: 1, ..held(2) },
                "    (not every one can be stopped here — it stays)",
            ),
            (Held { is_dirty: true, ..held(2) }, "    (it has uncommitted changes — it stays)"),
        ] {
            assert_eq!(one.lines().last().unwrap(), why);
            assert_eq!(stop_and_remove(&[one]), None);
        }
        assert!(held(0).not_offered().is_some());
    }

    #[test]
    fn the_box_says_what_it_stops() {
        let said = |kept: &[Held]| stop_and_remove(kept).unwrap();
        assert_eq!(said(&[held(1)]), "Also stop its process and remove “web”…");
        let dirty = Held { is_dirty: true, ..held(3) };
        assert_eq!(
            said(&[held(2), dirty, held(1)]),
            "Also stop their 3 processes and remove 2 kept worktrees…"
        );
        assert_eq!(stop_and_remove(&[]), None);
    }
}
