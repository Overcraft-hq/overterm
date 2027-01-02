//! What runs in one tab, for who looks at it closely: each pane's processes as
//! a tree, what they use together, and the ports they listen on. Taken from a
//! reading of that tab alone, with [`TabRuns::focus`] looked at closely.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::context::TabId;
use crate::ports::{Listening, listening};
use crate::process::Id;
use crate::ring::Key;
use crate::snapshot::{Folder, PaneSlice, Snapshot};
use crate::usage::Usage;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct TabRuns {
    /// In the order of the context's.
    pub panes: Vec<PaneRuns>,
    pub ports: Vec<Listening>,
    /// 100 is one core. `None` while nothing has a rate.
    pub cpu: Option<f64>,
    pub memory: u64,
    pub resident: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PaneRuns {
    pub tag: Arc<str>,
    pub lines: Vec<Line>,
    /// New ones that the next reading names.
    pub waiting: usize,
}

/// One process under its parent.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub id: Id,
    pub depth: usize,
    pub name: String,
    /// The pane's shell itself.
    pub is_shell: bool,
    /// It carries the pane's mark outside of its tree: it was put in the
    /// background for good, or its parent ended.
    pub has_left: bool,
    /// As every command line, without what is secret in it.
    pub command: Option<String>,
    pub folder: Option<String>,
    pub cpu: Option<f64>,
    pub usage: Option<Usage>,
}

impl TabRuns {
    /// The most processes that are looked at closely: those a list has room
    /// for.
    const CLOSELY: usize = 64;

    /// `None` where no pane of the tab was read.
    pub fn of(tab: TabId, snapshot: &Snapshot) -> Option<Self> {
        let panes: Vec<PaneRuns> =
            snapshot.panes_of(tab).map(|pane| PaneRuns::of(pane, snapshot)).collect();
        if panes.is_empty() {
            return None;
        }
        // One may carry the mark of one pane and run in another's tree.
        let mut seen = HashSet::new();
        let lines = panes.iter().flat_map(|it| &it.lines).filter(|it| seen.insert(it.id));
        let mut all = Self::default();
        for line in lines {
            all.cpu = all.cpu.into_iter().chain(line.cpu).reduce(|a, b| a + b);
            let usage = line.usage.unwrap_or_default();
            all.memory += usage.memory;
            all.resident += usage.resident;
        }
        let ids: Vec<Id> = panes.iter().flat_map(|it| &it.lines).map(|it| it.id).collect();
        all.ports = listening(&ids, true, snapshot);
        Some(Self { panes, ..all })
    }

    /// What the next readings are to look at closely, for the folders and for
    /// what the shells use.
    pub fn focus(&self) -> HashSet<Id> {
        let lines = self.panes.iter().flat_map(|it| &it.lines);
        lines.map(|it| it.id).take(Self::CLOSELY).collect()
    }
}

impl PaneRuns {
    fn of(pane: &PaneSlice, snapshot: &Snapshot) -> Self {
        // The `login` that a shell runs under says nothing.
        let root = pane.root.filter(|root| snapshot.name(*root) != "login");
        let mut depths: HashMap<Id, usize> = HashMap::new();
        let mut line = |id: Id, has_left: bool| {
            let parent = snapshot.table.parent(id).and_then(|it| depths.get(&it.id));
            let depth = parent.map_or(0, |depth| depth + 1);
            depths.insert(id, depth);
            let facts = snapshot.facts.get(&id);
            let folder = facts.and_then(|it| match &it.folder {
                Some(Folder::Path(path)) => Some(path.to_string()),
                _ => None,
            });
            Line {
                id,
                depth,
                name: snapshot.name(id).to_owned(),
                is_shell: pane.is_session(id, snapshot),
                has_left,
                command: facts.and_then(|it| it.command()).map(|it| it.text().to_owned()),
                folder,
                cpu: facts.and_then(|it| it.rates).map(|it| it.cpu),
                usage: facts.and_then(|it| it.usage),
            }
        };
        let inside = root.into_iter().chain(pane.tree.iter().copied());
        let mut lines: Vec<Line> = inside.map(|id| line(id, false)).collect();
        lines.extend(pane.tagged.iter().map(|id| line(*id, pane.is_known)));
        // One that ended since the list was made is nothing to show.
        lines.retain(|it| snapshot.table.get(it.id).is_some_and(|it| !it.is_zombie()));
        Self { tag: pane.tag.clone(), lines, waiting: pane.waiting }
    }
}

/// What an agent and all that it started use together, for a list of all agents.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AgentUses {
    /// 100 is one core. `None` while nothing has a rate.
    pub cpu: Option<f64>,
    /// `None` where the system says nothing of any of them.
    pub memory: Option<u64>,
    /// What they serve: TCP alone.
    pub ports: Vec<Listening>,
    /// The last 15 minutes, a cell for each 15 seconds; empty before there is any.
    pub cpu_cells: Vec<Option<f64>>,
    pub memory_cells: Vec<Option<f64>>,
}

impl AgentUses {
    /// Of a reading with the agent's pane in it.
    pub fn of(agent: Id, snapshot: &Snapshot) -> Self {
        /// As many as its history counts.
        const MOST: usize = 2_000;
        let below = snapshot.table.descendants(agent, MOST);
        let ids: Vec<Id> = std::iter::once(agent).chain(below.iter().map(|it| it.id)).collect();
        let facts = || ids.iter().filter_map(|id| snapshot.facts.get(id));
        let (key, now) = (Key::Agent(agent), snapshot.now.continuous);
        Self {
            cpu: facts().filter_map(|it| it.rates).map(|it| it.cpu).reduce(|a, b| a + b),
            memory: facts().filter_map(|it| it.usage).map(|it| it.memory).reduce(|a, b| a + b),
            ports: listening(&ids, false, snapshot),
            cpu_cells: snapshot.history.cpu(key, now).unwrap_or_default(),
            memory_cells: snapshot.history.memory(key, now).unwrap_or_default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::Pane;
    use crate::made::{Program, Readings, one_pane, udp};
    use crate::process::Os;
    use crate::snapshot::{Demand, Level};

    fn said(pane: &PaneRuns) -> Vec<String> {
        let line = |it: &Line| {
            let marks = [(it.is_shell, " shell"), (it.has_left, " left")];
            let marks = marks.iter().filter(|it| it.0).map(|it| it.1).collect::<String>();
            format!("{}{}{marks}", "  ".repeat(it.depth), it.name)
        };
        pane.lines.iter().map(line).collect()
    }

    fn demand(tab: u64, focus: HashSet<Id>) -> Demand {
        Demand::of(&[Level::Panes(Some([TabId(tab)].into())), Level::Focus(focus)])
    }

    /// The first reading may come before the system has said which process the
    /// shell is.
    #[test]
    fn nothing_has_left_a_pane_that_isnt_known_yet() {
        let (computer, mut context) = one_pane(Os::Linux);
        let shell = context.panes[0].root.take();
        computer.update(1_101, |it| it.markers.get_or_insert_default().tab = Some("pane-a".into()));
        computer.add(Program::new(1_102, 1_101, "node").on(3).tag("pane-a"));
        computer.add(Program::new(1_300, 1, "worker").tag("pane-a"));
        let mut readings = Readings::of(&computer);
        let first = readings.next(&demand(1, HashSet::new()), &context);
        let runs = TabRuns::of(TabId(1), &first).unwrap();
        assert_eq!(said(&runs.panes[0]), ["zsh", "  node", "worker"]);
        context.panes[0].root = shell;
        let next = readings.next(&demand(1, HashSet::new()), &context);
        let runs = TabRuns::of(TabId(1), &next).unwrap();
        assert_eq!(said(&runs.panes[0]), ["zsh shell", "  node", "worker left"]);
        // It has ended, and its pane is still there: what is left has left.
        computer.remove(1_100);
        computer.remove(1_101);
        computer.remove(1_102);
        let last = readings.next(&demand(1, HashSet::new()), &context);
        assert_eq!(said(&TabRuns::of(TabId(1), &last).unwrap().panes[0]), ["worker left"]);
    }

    #[test]
    fn an_agent_uses_what_it_started_uses() {
        let (computer, context) = one_pane(Os::Mac);
        let agent = computer.add(Program::new(1_102, 1_101, "claude").on(3));
        let server = Program::new(1_103, 1_102, "node").on(3);
        computer.add(server.listens("127.0.0.1", 5_173).socket(udp("0.0.0.0", 5_353)));
        // The shell's own, and none of the agent's.
        computer.add(Program::new(1_104, 1_101, "watch").on(3).listens("127.0.0.1", 9_000));
        let mut readings = Readings::of(&computer);
        readings.next(&demand(1, HashSet::new()), &context);
        computer.advance(std::time::Duration::from_secs(2));
        let read = readings.next(&demand(1, HashSet::new()), &context);
        let uses = AgentUses::of(agent, &read);
        assert_eq!(uses.ports.iter().map(|it| it.port).collect::<Vec<_>>(), [5_173]);
        // Four each.
        assert_eq!((uses.memory, uses.cpu.is_some()), (Some(8 << 20), true));
        assert!(uses.cpu_cells.iter().any(Option::is_some));
        // One that is gone: nothing is known of it, which isn't zero.
        let gone = AgentUses::of(Id::new(9_999, 1), &read);
        assert_eq!(gone, AgentUses::default());
    }

    #[test]
    fn each_pane_has_its_tree() {
        let (computer, mut context) = one_pane(Os::Mac);
        let npm = Program::new(1_102, 1_101, "npm").on(3).words("npm run dev --token s3cret");
        computer.add(npm);
        let server = Program::new(1_103, 1_102, "node").on(3).folder("/work/shop");
        computer.add(server.listens("127.0.0.1", 5_173).socket(udp("0.0.0.0", 5_353)));
        // Another pane of the tab, whose program is the shell itself.
        let shell = computer.add(Program::new(1_200, 1_000, "zsh").on(4));
        let (tag, tab) = ("pane-b".into(), TabId(1));
        context.panes.push(Pane { tag, tab, root: Some(shell), terminal: Some(4) });
        // Put in the background there, with one of its own, and its parent gone.
        computer.add(Program::new(1_300, 1, "worker").tag("pane-b"));
        computer.add(Program::new(1_301, 1_300, "helper"));
        let mut readings = Readings::of(&computer);
        let first = readings.next(&demand(1, HashSet::new()), &context);
        let runs = TabRuns::of(TabId(1), &first).unwrap();
        assert_eq!(said(&runs.panes[0]), ["zsh shell", "  npm", "    node"]);
        assert_eq!(said(&runs.panes[1]), ["zsh shell", "worker left", "  helper left"]);
        let ports: Vec<_> = runs.ports.iter().map(|it| (it.endpoint(), it.url())).collect();
        let url = Some("http://127.0.0.1:5173".to_owned());
        assert_eq!(ports[0], ("127.0.0.1:5173".into(), url));
        assert_eq!((ports.len(), &ports[1].1), (2, &None));
        let command = runs.panes[0].lines[1].command.as_deref().unwrap();
        assert!(command.starts_with("npm run dev") && !command.contains("s3cret"), "{command}");
        // Looked at closely: the shells' use, and where each works.
        assert_eq!(runs.focus().len(), 6);
        readings.next(&demand(1, runs.focus()), &context);
        readings.wait_for_folders();
        let close = readings.next(&demand(1, runs.focus()), &context);
        let runs = TabRuns::of(TabId(1), &close).unwrap();
        assert_eq!(runs.panes[0].lines[2].folder.as_deref(), Some("/work/shop"));
        let each: u64 =
            runs.panes.iter().flat_map(|it| &it.lines).map(|it| it.usage.unwrap().memory).sum();
        assert!(runs.memory == each && each > 0);
        // A tab that nobody read.
        assert_eq!(TabRuns::of(TabId(9), &close), None);
    }
}
