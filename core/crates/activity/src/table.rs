//! Every process at one moment, and who started whom.

use std::collections::HashMap;

use crate::process::{Id, Process};

/// Every process on the computer. A child hangs under the process with its
/// parent's number only when that one is no younger: a younger one took the
/// number of a parent that is gone, and the child is a root of its own.
#[derive(Debug, Clone, Default)]
pub struct Table {
    processes: Vec<Process>,
    by_pid: HashMap<u32, u32>,
    /// The children of `processes[i]`, oldest first:
    /// `children[starts[i]..starts[i + 1]]`.
    children: Vec<u32>,
    starts: Vec<u32>,
    parents: Vec<Option<u32>>,
}

/// No tree is deeper: a walk up or down ends whatever it is given.
const DEEPEST: usize = 4_096;

impl Table {
    pub fn new(mut processes: Vec<Process>) -> Self {
        processes.sort_unstable_by_key(|process| process.id);
        let by_pid: HashMap<u32, u32> =
            processes.iter().enumerate().map(|(at, process)| (process.id.pid, at as u32)).collect();
        let parents: Vec<Option<u32>> = processes
            .iter()
            .map(|process| {
                let parent = *by_pid.get(&process.parent)?;
                let above = &processes[parent as usize];
                (above.id.pid != process.id.pid && above.id.start <= process.id.start)
                    .then_some(parent)
            })
            .collect();
        let mut starts = vec![0_u32; processes.len() + 1];
        for parent in parents.iter().flatten() {
            starts[*parent as usize + 1] += 1;
        }
        for at in 1..starts.len() {
            starts[at] += starts[at - 1];
        }
        let mut next = starts.clone();
        let mut children = vec![0; parents.iter().flatten().count()];
        // The processes are oldest first, so each one's children are too.
        for (at, parent) in parents.iter().enumerate() {
            if let Some(parent) = parent {
                let place = &mut next[*parent as usize];
                children[*place as usize] = at as u32;
                *place += 1;
            }
        }
        Self { processes, by_pid, children, starts, parents }
    }

    /// Oldest first.
    pub fn processes(&self) -> &[Process] {
        &self.processes
    }

    pub fn len(&self) -> usize {
        self.processes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.processes.is_empty()
    }

    fn place(&self, id: Id) -> Option<usize> {
        let at = *self.by_pid.get(&id.pid)? as usize;
        (self.processes[at].id == id).then_some(at)
    }

    /// Whatever has this number now.
    pub fn with_pid(&self, pid: u32) -> Option<&Process> {
        self.by_pid.get(&pid).map(|at| &self.processes[*at as usize])
    }

    /// This very process, a zombie until it is collected.
    pub fn get(&self, id: Id) -> Option<&Process> {
        self.place(id).map(|at| &self.processes[at])
    }

    /// It is there and hasn't ended.
    pub fn is_live(&self, id: Id) -> bool {
        self.get(id).is_some_and(|process| !process.is_zombie())
    }

    pub fn parent(&self, id: Id) -> Option<&Process> {
        let parent = self.parents[self.place(id)?]?;
        Some(&self.processes[parent as usize])
    }

    /// Its parent, that one's, and so on.
    pub fn ancestors(&self, id: Id) -> impl Iterator<Item = &Process> {
        std::iter::successors(self.parent(id), |above| self.parent(above.id)).take(DEEPEST)
    }

    /// Oldest first.
    pub fn children(&self, id: Id) -> impl DoubleEndedIterator<Item = &Process> + Clone {
        let range = self
            .place(id)
            .map_or(0..0, |at| self.starts[at] as usize..self.starts[at + 1] as usize);
        self.children[range].iter().map(|at| &self.processes[*at as usize])
    }

    pub fn live_children(&self, id: Id) -> impl Iterator<Item = &Process> {
        self.children(id).filter(|child| !child.is_zombie())
    }

    /// Everything below it, nearest first, at most `most`.
    pub fn descendants(&self, id: Id, most: usize) -> Vec<&Process> {
        let mut found: Vec<&Process> = self.children(id).take(most).collect();
        let mut next = 0;
        while next < found.len() && found.len() < most {
            let room = most - found.len();
            found.extend(self.children(found[next].id).take(room));
            next += 1;
        }
        found
    }

    /// Everything below it, each followed by its own, oldest first: a tree as
    /// it is read from top to bottom.
    pub fn tree(&self, id: Id) -> Vec<Id> {
        let mut found = Vec::new();
        let mut waiting: Vec<Id> = self.children(id).rev().map(|child| child.id).collect();
        // Two that started at the same moment and name each other as parents
        // would go round for ever.
        while let (Some(next), true) = (waiting.pop(), found.len() < self.len()) {
            found.push(next);
            waiting.extend(self.children(next).rev().map(|child| child.id));
        }
        found
    }

    pub fn descends(&self, id: Id, from: Id) -> bool {
        self.ancestors(id).any(|above| above.id == from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made::process;

    fn pids<'a>(processes: impl IntoIterator<Item = &'a Process>) -> Vec<u32> {
        processes.into_iter().map(Process::pid).collect()
    }

    #[test]
    fn a_child_hangs_under_a_parent_no_younger_than_itself() {
        // 20's parent ended, and its number went to a process that is younger.
        let table = Table::new(vec![
            process(10, 100, 1),
            process(1, 0, 0),
            process(20, 50, 30),
            process(30, 60, 1),
        ]);
        assert!(table.parent(Id::new(20, 50)).is_none());
        assert_eq!(pids(table.children(Id::new(1, 0))), [30, 10]);
        assert_eq!(table.with_pid(30).unwrap().id.start, 60);
        assert!(table.get(Id::new(30, 61)).is_none(), "another one with that number");
    }

    #[test]
    fn a_tree_is_read_from_top_to_bottom() {
        let table = Table::new(vec![
            process(1, 1, 0),
            process(2, 2, 1),
            process(3, 3, 1),
            process(4, 4, 2),
            process(5, 5, 4),
        ]);
        let root = Id::new(1, 1);
        assert_eq!(table.tree(root).iter().map(|id| id.pid).collect::<Vec<_>>(), [2, 4, 5, 3]);
        assert_eq!(pids(table.descendants(root, 3)), [2, 3, 4]);
        assert_eq!(pids(table.ancestors(Id::new(5, 5))), [4, 2, 1]);
        assert!(table.descends(Id::new(5, 5), root) && !table.descends(root, root));
    }

    #[test]
    fn processes_that_name_each_other_end() {
        let table = Table::new(vec![process(2, 9, 3), process(3, 9, 2), process(4, 9, 4)]);
        let id = Id::new(2, 9);
        assert!(table.tree(id).len() <= 3);
        assert!(table.ancestors(id).count() <= DEEPEST);
        assert!(table.parent(Id::new(4, 9)).is_none());
    }
}
