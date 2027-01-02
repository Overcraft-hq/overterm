//! What the switcher lists: the ports by their number, then the busiest
//! processes.

use crate::context::TabId;
use crate::page::Page;
use crate::ports::{PortKind, PortRow};
use crate::process::{Id, Os};

#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    Port(Box<PortRow>),
    Process(Id),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub title: String,
    pub subtitle: String,
    pub tab: Option<TabId>,
    pub target: Target,
}

/// The busiest that are listed.
const BUSIEST: usize = 10;

impl Entry {
    /// Every listener, those that the page folds too.
    pub fn all(page: &Page) -> Vec<Self> {
        let mut ports: Vec<&PortRow> =
            page.listeners.iter().filter(|row| row.kind == PortKind::Listener).collect();
        ports.sort_by_key(|row| (row.port, row.protocol));
        let ports = ports.into_iter().map(|row| {
            let place = row.title.as_ref().map(|title| format!(" — {}", title.quoted()));
            let place = place.unwrap_or_default();
            Self {
                title: format!(":{} {}", row.port, row.said_name()),
                subtitle: format!("{} · {}{place}", row.said_protocol(), row.said_reach()),
                tab: row.tab,
                target: Target::Port(Box::new(row.clone())),
            }
        });
        let mut busiest: Vec<_> =
            page.rows.iter().filter_map(|row| Some((row.cpu()?, row))).collect();
        busiest.sort_by(|one, two| two.0.total_cmp(&one.0));
        let busiest = busiest.into_iter().take(BUSIEST).map(|(cpu, row)| {
            let place = row.title.as_ref().map(|title| format!(" — {}", title.quoted()));
            let place = place.unwrap_or_default();
            Self {
                title: row.name().to_owned(),
                subtitle: format!("{cpu:.1}% CPU · pid {}{place}", row.id().pid),
                tab: row.tab,
                target: Target::Process(row.id()),
            }
        });
        ports.chain(busiest).collect()
    }

    /// Whether it is meant by what was typed: a port by its number or how that
    /// begins (`51`, `:5173`, `5353/udp`), anything by words of its lines.
    pub fn is_meant(&self, typed: &str) -> bool {
        let typed = typed.trim().to_lowercase();
        let number = typed.strip_prefix(':').unwrap_or(&typed);
        let (number, protocol) = number.split_once('/').unwrap_or((number, ""));
        let is_number = !number.is_empty() && number.bytes().all(|it| it.is_ascii_digit());
        if let (Target::Port(row), true) = (&self.target, is_number) {
            let said = row.protocol.map(|it| it.to_string()).unwrap_or_default();
            return row.port.to_string().starts_with(number) && said.starts_with(protocol);
        }
        let lines = format!("{} {}", self.title, self.subtitle).to_lowercase();
        typed.split_whitespace().all(|word| lines.contains(word))
    }

    /// What else can be asked for from here, which asks first as the page
    /// does.
    pub fn second(&self, os: Os) -> Option<String> {
        match &self.target {
            Target::Port(row) => row.step(os).map(|_| format!("Free :{}…", row.port)),
            Target::Process(_) => Some(format!("Stop {}…", self.title)),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::page::View;
    use crate::page::tests::{Shown, WEB, small};

    #[test]
    fn the_ports_come_first_and_then_the_busiest() {
        let mut shown = Shown::new(small());
        shown.next();
        shown.computer.work(1_102, Duration::from_millis(400));
        shown.computer.advance(Duration::from_secs(1));
        shown.next();
        let entries = Entry::all(&shown.page(&View::default()));
        let titles: Vec<&str> = entries.iter().take(4).map(|entry| &*entry.title).collect();
        assert_eq!(titles, [":5173 node", ":5353 globex-agent", ":8080 globex-agent", "node"]);
        assert_eq!(entries[0].subtitle, "tcp · This computer — “web”");
        assert_eq!(entries[3].subtitle, "40.0% CPU · pid 1102 — “web”");
        assert_eq!((entries[0].tab, entries[3].tab), (Some(WEB), Some(WEB)));
        assert_eq!(entries[0].second(Os::Mac).as_deref(), Some("Free :5173…"));
        assert_eq!(entries[3].second(Os::Mac).as_deref(), Some("Stop node…"));
        assert!(entries.len() <= 3 + BUSIEST);

        let meant = |typed: &str| {
            let found = entries.iter().filter(|entry| entry.is_meant(typed));
            found.map(|entry| &*entry.title).collect::<Vec<_>>()
        };
        assert_eq!(meant(" ").len(), entries.len());
        assert_eq!(meant("51")[0], ":5173 node");
        assert_eq!(meant(":5353/udp"), [":5353 globex-agent"]);
        assert_eq!(meant(":5353/tcp"), [""; 0]);
        assert_eq!(meant("Node web"), [":5173 node", "node"]);
        assert_eq!(meant("1102"), ["node"]);
    }
}
