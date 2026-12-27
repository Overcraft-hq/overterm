//! "Tell me when": a process ends, a port begins to listen, a port is let go.
//! Said once, whether or not the page is on screen. It is kept in memory
//! alone.

use std::time::Duration;

use jiff::Timestamp;

use crate::context::{TabId, Title};
use crate::ports::{PortKind, PortOwner, PortRow, holders};
use crate::process::Id;
use crate::snapshot::Snapshot;
use crate::sockets::Protocol;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wait {
    Ends {
        id: Id,
        name: Title,
    },
    /// `opens`: and its address is opened then.
    Listens {
        port: u16,
        protocol: Protocol,
        opens: bool,
    },
    Frees {
        port: u16,
        protocol: Protocol,
    },
}

impl Wait {
    /// `“acme-server” (pid 4242) to end`, `:3000 to listen, then open it`.
    pub fn said(&self) -> String {
        match self {
            Self::Ends { id, name } => format!("{} (pid {}) to end", name.quoted(), id.pid),
            Self::Listens { port, protocol, opens } => {
                let then = if *opens { ", then open it" } else { "" };
                format!("{} to listen{then}", written(*port, *protocol))
            }
            Self::Frees { port, protocol } => format!("{} to be free", written(*port, *protocol)),
        }
    }

    /// What there is to say, once it came true.
    fn outcome(&self, snapshot: &Snapshot) -> Option<String> {
        match self {
            Self::Ends { id, name } => {
                let is_gone = snapshot.table.get(*id).is_none();
                is_gone.then(|| format!("{} (pid {}) ended", name.quoted(), id.pid))
            }
            Self::Listens { port, protocol, .. } => {
                let found = holders(*protocol, *port, snapshot);
                let holder = found.first()?;
                let (name, pid) = (&holder.process, holder.holder.pid);
                Some(format!(":{port} is listening — “{name}” (pid {pid})"))
            }
            Self::Frees { port, protocol } => {
                let is_free = holders(*protocol, *port, snapshot).is_empty();
                is_free.then(|| format!(":{port} is free"))
            }
        }
    }
}

/// `:3000`, `:5353/udp`.
fn written(port: u16, protocol: Protocol) -> String {
    match protocol {
        Protocol::Tcp => format!(":{port}"),
        Protocol::Udp => format!(":{port}/udp"),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Watch {
    pub number: u64,
    pub wait: Wait,
    /// Where it is said. `None`: wherever the person is then.
    pub tab: Option<TabId>,
    pub since: Timestamp,
}

impl Watch {
    /// What is opened once it listens.
    pub fn url(&self) -> Option<String> {
        match self.wait {
            Wait::Listens { port, protocol: Protocol::Tcp, opens: true } => {
                Some(format!("http://localhost:{port}"))
            }
            _ => None,
        }
    }
}

/// Every watch of the app's.
#[derive(Debug, Clone, Default)]
pub struct Watches {
    watches: Vec<Watch>,
    last: u64,
}

impl Watches {
    pub const MOST: usize = 10;
    pub const LONGEST: Duration = Duration::from_secs(4 * 3_600);

    /// How often a reading is asked for while something is watched: each is a
    /// full one, so not often while nobody looks.
    pub fn pace(is_page_shown: bool) -> Duration {
        Duration::from_secs(if is_page_shown { 5 } else { 15 })
    }

    pub fn all(&self) -> &[Watch] {
        &self.watches
    }

    pub fn is_empty(&self) -> bool {
        self.watches.is_empty()
    }

    /// `snapshot`: of now. It says whether a port to be freed is held at all;
    /// the error, why there is no watch.
    pub fn add(
        &mut self,
        wait: Wait,
        tab: Option<TabId>,
        snapshot: &Snapshot,
    ) -> Result<u64, String> {
        if let Wait::Frees { port, protocol } = wait
            && holders(protocol, port, snapshot).is_empty()
        {
            // Another user's holder isn't seen, so it would be "free" at once.
            return Err(format!(
                "Nothing of yours listens on {} now. Activity sees only your own processes’ \
                 ports, so it can’t tell when another’s is let go.",
                written(port, protocol)
            ));
        }
        if self.watches.iter().any(|watch| watch.wait == wait) {
            return Err("Already watched.".to_owned());
        }
        if self.watches.len() >= Self::MOST {
            return Err(format!("{} watches already: stop one first.", Self::MOST));
        }
        self.last += 1;
        self.watches.push(Watch { number: self.last, wait, tab, since: snapshot.now.wall });
        Ok(self.last)
    }

    pub fn cancel(&mut self, number: u64) {
        self.watches.retain(|watch| watch.number != number);
    }

    /// Those that came true, with what is said, each once. One that waited too
    /// long is given up.
    pub fn check(&mut self, snapshot: &Snapshot) -> Vec<(Watch, String)> {
        let mut came = Vec::new();
        self.watches.retain(|watch| {
            if let Some(said) = watch.wait.outcome(snapshot) {
                came.push((watch.clone(), said));
                return false;
            }
            let waited = snapshot.now.wall.duration_since(watch.since);
            Duration::try_from(waited).unwrap_or_default() < Self::LONGEST
        });
        came
    }
}

/// Whether a port can be watched until it is free: only one that a process of
/// this user's holds.
pub fn may_watch_free(row: &PortRow) -> bool {
    let is_others =
        matches!(&row.owner, PortOwner::OtherUser(_) | PortOwner::Held(_) | PortOwner::System);
    row.kind == PortKind::Listener && row.holder.is_some() && row.user.is_none() && !is_others
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made::{Bullets, Program, Readings, one_pane};
    use crate::process::Os;

    const TCP: Protocol = Protocol::Tcp;

    fn frees(port: u16) -> Wait {
        Wait::Frees { port, protocol: TCP }
    }

    #[test]
    fn a_watch_is_said_once_and_gone() {
        let (computer, context) = one_pane(Os::Mac);
        let server = Program::new(1_102, 1_101, "acme-server").listens("127.0.0.1", 5_173);
        let id = computer.add(server);
        let mut readings = Readings::of(&computer);
        let before = readings.everything(&context);
        let mut watches = Watches::default();
        let ends = Wait::Ends { id, name: Title::masked("acme-server", &Bullets) };
        assert_eq!(ends.said(), "“acme-server” (pid 1102) to end");
        let listens = Wait::Listens { port: 3_000, protocol: TCP, opens: true };
        assert_eq!(listens.said(), ":3000 to listen, then open it");
        watches.add(ends, Some(TabId(1)), &before).unwrap();
        watches.add(listens, None, &before).unwrap();
        watches.add(frees(5_173), None, &before).unwrap();
        assert_eq!(watches.add(frees(5_173), None, &before), Err("Already watched.".into()));
        let refused = watches.add(frees(4_999), None, &before).unwrap_err();
        assert!(refused.starts_with("Nothing of yours listens on :4999 now."));
        assert_eq!(watches.all()[1].url().as_deref(), Some("http://localhost:3000"));
        assert!(watches.check(&before).is_empty());

        computer.remove(1_102);
        computer.add(Program::new(1_200, 1, "acme-api").listens("127.0.0.1", 3_000));
        computer.advance(Duration::from_secs(1));
        let said = watches.check(&readings.everything(&context));
        let said: Vec<&str> = said.iter().map(|(_, said)| said.as_str()).collect();
        let all = [
            "“acme-server” (pid 1102) ended",
            ":3000 is listening — “acme-api” (pid 1200)",
            ":5173 is free",
        ];
        assert_eq!(said, all);
        assert!(watches.is_empty());
    }

    #[test]
    fn a_watch_is_given_up_after_some_hours_and_there_are_only_so_many() {
        let (computer, context) = one_pane(Os::Mac);
        let mut readings = Readings::of(&computer);
        let snapshot = readings.everything(&context);
        let mut watches = Watches::default();
        for port in 0..10 {
            let wait = Wait::Listens { port: 4_000 + port, protocol: TCP, opens: false };
            watches.add(wait, None, &snapshot).unwrap();
        }
        let more = Wait::Listens { port: 5_000, protocol: TCP, opens: false };
        let refused = watches.add(more.clone(), None, &snapshot);
        assert_eq!(refused, Err("10 watches already: stop one first.".into()));
        watches.cancel(3);
        assert_eq!(watches.add(more, None, &snapshot), Ok(11));
        computer.advance(Watches::LONGEST);
        assert!(watches.check(&readings.everything(&context)).is_empty() && watches.is_empty());
    }

    #[test]
    fn only_a_port_of_this_users_can_be_waited_for() {
        let holder = Some(Id::new(1_102, 1));
        let row = |owner| PortRow { holder, owner, ..PortRow::new(PortKind::Listener, "".into()) };
        assert!(may_watch_free(&row(PortOwner::Pane)));
        assert!(!may_watch_free(&row(PortOwner::System)));
        let mut others = row(PortOwner::Elsewhere);
        others.user = Some("root".into());
        assert!(!may_watch_free(&others));
        // A container's, that nobody here is seen to hold.
        let mut published = row(PortOwner::Pane);
        published.holder = None;
        assert!(!may_watch_free(&published));
    }
}
