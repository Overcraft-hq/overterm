//! What a Stop, a Suspend or a close of a whole pane acts on.

use std::collections::{HashMap, HashSet};

use crate::command::Write;
use crate::policy::words;
use crate::process::{Id, Process};
use crate::signal::Aim;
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

impl PaneSet {
    /// What is stopped to suspend a pane, in that order: its shell first. If that
    /// saw its job stop it would take the terminal back, and the job would go on
    /// in the background. `Err`: why nothing is, in words.
    pub fn to_suspend(
        slice: &PaneSlice,
        snapshot: &Snapshot,
        checkouts: &[String],
    ) -> Result<Vec<Aim>, &'static str> {
        // Which of them is the shell, to be stopped first, nobody could say.
        if !slice.is_known {
            return Err("What runs in it isn’t known yet.");
        }
        // The shell may be what was started in the pane, or be under a `login`,
        // which is the system's.
        let shell = slice.root.filter(|root| snapshot.name(*root) != "login");
        let members = Self::of(slice, snapshot, None, checkouts).members;
        let is_ours = |id: &Id| {
            let process = snapshot.table.get(*id);
            process.is_some_and(|it| it.is_wholly_own(snapshot.user) && !it.is_zombie())
        };
        let ids: Vec<Id> = shell.into_iter().chain(members).filter(is_ours).collect();
        let writes = |id: &Id| {
            let command = snapshot.program(*id).and_then(|it| it.command.as_ref());
            matches!(command.and_then(|it| it.write()), Some(Write::Terraform(_)))
        };
        if ids.iter().any(writes) {
            return Err(words::TERRAFORM_SUSPEND);
        }
        let path = |id| snapshot.program(id).and_then(|it| it.path.clone());
        Ok(ids.into_iter().map(|id| Aim::new(id, path(id))).collect())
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

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::made::{Computer, Done, Program, Readings, one_pane};
    use crate::process::Os;
    use crate::signal::Signal;
    use crate::signals::{Signals, Started};
    use crate::survivors::Survivors;

    fn to_suspend(
        computer: &Computer,
        context: &crate::context::Context,
    ) -> Result<Vec<u32>, &'static str> {
        let snapshot = Readings::of(computer).everything(context);
        let aims = PaneSet::to_suspend(&snapshot.panes[0], &snapshot, &[])?;
        Ok(aims.into_iter().map(|it| it.id.pid).collect())
    }

    /// Stopped the other way round, the shell would see its job stop.
    #[test]
    fn the_shell_stops_first_and_goes_on_last() {
        for has_login in [true, false] {
            let (computer, mut context) = one_pane(Os::Mac);
            if !has_login {
                // It is what was started in the pane.
                let snapshot = Readings::of(&computer).everything(&context);
                context.panes[0].root = snapshot.table.with_pid(1_101).map(|it| it.id);
            }
            computer.add(Program::new(1_102, 1_101, "job").on(3));
            computer.add(Program::new(1_103, 1_102, "worker").on(3));
            computer.add(Program::new(1_104, 1_101, "other").on(3));
            // It chose to go on without the pane.
            computer.add(Program::new(1_200, 1, "server").tag("pane-a").nohup());
            let snapshot = Readings::of(&computer).everything(&context);
            let aims = PaneSet::to_suspend(&snapshot.panes[0], &snapshot, &[]).unwrap();
            assert_eq!(
                aims[0].path.as_deref(),
                snapshot.program(aims[0].id).unwrap().path.as_deref()
            );
            let started = Started::of(&context, HashSet::new());
            let signals = Signals::made(&computer, 1_000, move || started.clone(), false);
            signals.suspend(&aims);
            signals.send_to_each(Signal::Continue, &aims);
            let order = [1_101, 1_102, 1_103, 1_104];
            let stops = order.map(|pid| Done::Sent(pid, Signal::Stop));
            let mut goes_on = order.map(|pid| Done::Sent(pid, Signal::Continue));
            goes_on.reverse();
            assert_eq!(computer.done(), [stops, goes_on].concat(), "{has_login}");
        }
    }

    /// Its shell could be any of them, and has to stop first.
    #[test]
    fn nothing_is_done_to_a_pane_that_isnt_known_yet() {
        let (computer, mut context) = one_pane(Os::Linux);
        let zsh = |it: &mut Program| it.markers.get_or_insert_default().tab = Some("pane-a".into());
        computer.update(1_101, zsh);
        computer.add(Program::new(1_102, 1_101, "job").on(3).tag("pane-a"));
        let root = context.panes[0].root.take();
        assert!(to_suspend(&computer, &context).is_err());
        let snapshot = Readings::of(&computer).everything(&context);
        assert!(Survivors::of(&["pane-a"], &snapshot, &context).is_empty());
        context.panes[0].root = root;
        assert_eq!(to_suspend(&computer, &context), Ok(vec![1_101, 1_102]));
    }

    /// Stopped, it would hold its state's lock for as long.
    #[test]
    fn a_terraform_write_is_left_alone() {
        let (computer, context) = one_pane(Os::Mac);
        assert_eq!(to_suspend(&computer, &context), Ok(vec![1_101]));
        computer.add(Program::new(1_102, 1_101, "terraform").on(3).words("terraform plan"));
        assert_eq!(to_suspend(&computer, &context), Ok(vec![1_101, 1_102]));
        computer.add(Program::new(1_103, 1_101, "terraform").on(3).words("terraform apply"));
        assert_eq!(to_suspend(&computer, &context), Err(words::TERRAFORM_SUSPEND));
    }
}
