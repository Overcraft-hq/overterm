//! What a group of tabs comes to, for the words beside its chip. Taken from a
//! reading that is there already: nothing is read for it.

use std::collections::{BTreeSet, HashSet};

use crate::context::TabId;
use crate::ring::Key;
use crate::snapshot::Snapshot;
use crate::text::{bytes, count};

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Totals {
    pub processes: usize,
    /// Those that listen on a TCP port.
    pub servers: usize,
    pub memory: u64,
    pub ports: BTreeSet<u16>,
    /// The most that any one of the tabs used within 15 minutes.
    pub peak: Option<f64>,
}

impl Totals {
    /// `None` where no pane of the tabs was read.
    pub fn of(tabs: &[TabId], snapshot: &Snapshot) -> Option<Self> {
        let mut totals = Self::default();
        let mut seen = HashSet::new();
        let mut is_read = false;
        for tab in tabs {
            for pane in snapshot.panes_of(*tab) {
                is_read = true;
                for id in pane.everything(snapshot).filter(|id| seen.insert(*id)) {
                    if snapshot.table.get(id).is_none() {
                        continue;
                    }
                    totals.processes += 1;
                    let Some(facts) = snapshot.facts.get(&id) else { continue };
                    totals.memory += facts.usage.map_or(0, |usage| usage.memory);
                    let ports = facts.ports();
                    totals.servers += usize::from(!ports.is_empty());
                    totals.ports.extend(ports);
                }
            }
            let strip = snapshot.history.cpu(Key::Tab(*tab), snapshot.now.continuous);
            let most = strip.into_iter().flatten().flatten().reduce(f64::max);
            totals.peak = totals.peak.into_iter().chain(most).reduce(f64::max);
        }
        is_read.then_some(totals)
    }

    /// `4 processes, 2 servers, 1.2 GB, :3000 :5173 — CPU at most 40% in
    /// 15 min`.
    pub fn text(&self) -> String {
        const PORTS: usize = 5;
        let mut words = vec![count(self.processes, "process", "processes")];
        if self.servers > 0 {
            words.push(count(self.servers, "server", "servers"));
        }
        words.push(bytes(self.memory));
        if !self.ports.is_empty() {
            let mut ports: Vec<String> =
                self.ports.iter().take(PORTS).map(|port| format!(":{port}")).collect();
            if self.ports.len() > PORTS {
                ports.push(format!("+{}", self.ports.len() - PORTS));
            }
            words.push(ports.join(" "));
        }
        let peak = self.peak.map(|cpu| format!(" — CPU at most {cpu:.0}% in 15 min"));
        words.join(", ") + &peak.unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made::{Program, Readings, one_pane, udp};
    use crate::process::Os;

    #[test]
    fn the_tabs_of_a_group_are_added_up() {
        let (computer, context) = one_pane(Os::Mac);
        let server = Program::new(1_102, 1_101, "acme-server").on(3);
        computer.add(server.listens("127.0.0.1", 5_173).socket(udp("127.0.0.1", 5_353)));
        let snapshot = Readings::of(&computer).everything(&context);
        let totals = Totals::of(&[TabId(1)], &snapshot).unwrap();
        assert_eq!(totals.text(), "2 processes, 1 server, 8 MB, :5173");
        assert_eq!(totals.peak, None);
        assert_eq!(Totals::of(&[TabId(9)], &snapshot), None);
        let ports = (3_000..3_007).collect();
        let many = Totals { memory: 1_288_490_189, peak: Some(40.4), ports, ..totals };
        let said = "1.2 GB, :3000 :3001 :3002 :3003 :3004 +2 — CPU at most 40% in 15 min";
        assert!(many.text().ends_with(said), "{}", many.text());
    }
}
