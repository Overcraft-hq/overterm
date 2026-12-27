//! What a Stop, a Suspend or a close of a whole pane acts on.

use std::collections::{HashMap, HashSet};

use crate::process::{Id, Process};
use crate::snapshot::{PaneSlice, Snapshot};

/// Why a process that a pane shows isn't in its set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Exclusion {
    /// It chose to outlive its terminal (`nohup`): it is picked alone.
    IgnoresHangUp,
    /// It hangs on another terminal: a session of tmux's.
    OtherTerminal,
    /// Started to go on without the pane.
    Detached,
    /// An app started from it (`code .`).
    App,
    /// It is in another pane's tree.
    AnotherPane,
    /// It is below one that is left out.
    Below,
}

/// A pane's set: what is below its root, then what carries its tag outside
/// it, less what isn't the pane's to end. The tag alone says little: tmux
/// gives the first pane's to every session it ever has, an agent of ssh's
/// carries it for weeks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaneSet {
    /// Parents first.
    pub members: Vec<Id>,
    pub left_out: Vec<(Id, Exclusion)>,
}

impl PaneSet {
    pub fn exclusion(&self, id: Id) -> Option<Exclusion> {
        self.left_out.iter().find(|(out, _)| *out == id).map(|(_, why)| *why)
    }

    /// `terminal`: the pane's own, where the app knows it.
    pub fn of(
        slice: &PaneSlice,
        snapshot: &Snapshot,
        terminal: Option<u64>,
        checkouts: &[String],
    ) -> Self {
        let table = &*snapshot.table;
        let of = |id: &Id| table.get(*id).and_then(|process| process.terminal);
        let terminal = terminal
            .or_else(|| of(slice.root.as_ref()?))
            .or_else(|| slice.tree.iter().find_map(of));
        let others: HashSet<Id> = snapshot
            .panes
            .iter()
            .filter(|other| other.tag != slice.tag)
            .flat_map(|other| other.tree.iter().copied())
            .collect();
        let mut out: HashMap<Id, Exclusion> = HashMap::new();
        let mut set = Self { members: Vec::new(), left_out: Vec::new() };
        for (at, id) in slice.placed().enumerate() {
            let in_tree = at < slice.tree.len();
            let Some(process) = table.get(id) else { continue };
            let reason = if !in_tree && others.contains(&id) {
                Some(Exclusion::AnotherPane)
            } else if table.parent(id).is_some_and(|parent| out.contains_key(&parent.id)) {
                Some(Exclusion::Below)
            } else {
                exclusion(process, snapshot, in_tree, terminal, checkouts)
            };
            match reason {
                Some(reason) => {
                    out.insert(id, reason);
                    set.left_out.push((id, reason));
                }
                None => set.members.push(id),
            }
        }
        set
    }
}

fn exclusion(
    process: &Process,
    snapshot: &Snapshot,
    in_tree: bool,
    terminal: Option<u64>,
    checkouts: &[String],
) -> Option<Exclusion> {
    if process.ignores_hang_up {
        return Some(Exclusion::IgnoresHangUp);
    }
    if let (Some(own), Some(pane)) = (process.terminal, terminal)
        && own != pane
    {
        return Some(Exclusion::OtherTerminal);
    }
    // Where the pane's terminal isn't known, nothing is said of terminals.
    let off_the_pane = match terminal {
        Some(terminal) => process.terminal != Some(terminal),
        None => !in_tree,
    };
    if !off_the_pane {
        return None;
    }
    let words = snapshot.program(process.id).map(|program| &program.words);
    if words.is_some_and(|words| words.is_detached) {
        return Some(Exclusion::Detached);
    }
    // It has terminals of its own to give, whatever it is called.
    let gives_terminals = || {
        snapshot
            .table
            .children(process.id)
            .any(|child| child.terminal.is_some() && child.terminal != terminal)
    };
    if !in_tree && terminal.is_some() && gives_terminals() {
        return Some(Exclusion::Detached);
    }
    words.is_some_and(|words| words.is_app_outside(checkouts)).then_some(Exclusion::App)
}
