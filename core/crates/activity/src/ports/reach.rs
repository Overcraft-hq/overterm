//! Who can reach a listener, and where a browser finds it: from the addresses
//! its sockets are bound to.

use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use crate::context::{Tab, TabId};
use crate::process::Id;
use crate::snapshot::Snapshot;
use crate::sockets::{Families, Protocol, Socket, is_link_local};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Reach {
    /// Loopback alone.
    ThisComputer,
    /// Every address: whatever has a way to this computer, which over IPv6
    /// may be the internet.
    Network,
    /// One address that isn't loopback: a network's, a tunnel's.
    Address,
}

/// What `sockets` of one port are together.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct Bound {
    /// The widest: `*`, `192.0.2.7`, `127.0.0.1`, `[::1]`.
    pub address: String,
    pub reach: Reach,
    pub families: Families,
    /// The host of its URL.
    pub host: Option<String>,
}

/// An address and the families its socket serves.
pub(crate) type Ends = Vec<(Option<IpAddr>, Families)>;

impl Bound {
    pub fn of(ends: &[(Option<IpAddr>, Families)]) -> Self {
        let addresses = || ends.iter().filter_map(|(address, _)| *address);
        let is_wild = addresses().any(|address| address.is_unspecified());
        let specific = addresses().find(|address| !address.is_loopback());
        let shown = if is_wild {
            None
        } else {
            specific.or(ends.first().and_then(|(address, _)| *address))
        };
        Self {
            address: shown.map_or_else(|| "*".to_owned(), written),
            reach: match (is_wild, specific) {
                (true, _) => Reach::Network,
                (false, Some(_)) => Reach::Address,
                (false, None) => Reach::ThisComputer,
            },
            families: ends.iter().fold(Families::default(), |all, (_, one)| all.with(*one)),
            host: host(ends),
        }
    }

    pub fn of_sockets<'a>(sockets: impl IntoIterator<Item = &'a Socket>) -> Self {
        Self::of(&ends(sockets))
    }

    /// What Docker publishes on `address`: nothing written is everywhere.
    pub fn published(address: &str) -> (Self, Ends) {
        let ends: Ends = match address {
            "" | "*" => vec![
                (Some(Ipv4Addr::UNSPECIFIED.into()), Families::V4),
                (Some(Ipv6Addr::UNSPECIFIED.into()), Families::V6),
            ],
            address => match address.parse::<IpAddr>().map(|address| address.to_canonical()) {
                Ok(address) => vec![(Some(address), family(address))],
                Err(_) => Vec::new(),
            },
        };
        (Self::of(&ends), ends)
    }
}

pub(crate) fn ends<'a>(sockets: impl IntoIterator<Item = &'a Socket>) -> Ends {
    sockets.into_iter().map(|socket| (socket.local, socket.families)).collect()
}

fn family(address: IpAddr) -> Families {
    if address.is_ipv4() { Families::V4 } else { Families::V6 }
}

/// As it stands before a port.
pub(crate) fn written(address: IpAddr) -> String {
    match address {
        IpAddr::V4(address) => address.to_string(),
        IpAddr::V6(address) => format!("[{address}]"),
    }
}

/// `localhost` only where both families answer, since a program may try the
/// one that doesn't and give up. Another address of loopback is an address of
/// its own: another checkout's server may have the port on `127.0.0.1`. One
/// that is only good with its interface's name is none for a browser.
fn host(ends: &[(Option<IpAddr>, Families)]) -> Option<String> {
    let (mut v4, mut v6, mut specific) = (false, false, None);
    for (address, families) in ends {
        match address {
            None => {}
            Some(IpAddr::V4(address))
                if address.is_unspecified() || *address == Ipv4Addr::LOCALHOST =>
            {
                v4 = true;
            }
            Some(IpAddr::V6(address)) if address.is_unspecified() => {
                v6 = true;
                v4 |= families.v4;
            }
            Some(IpAddr::V6(address)) if address.is_loopback() => v6 = true,
            Some(address) => specific = specific.or(Some(*address)),
        }
    }
    match (v4, v6) {
        (true, true) => Some("localhost".to_owned()),
        (true, false) => Some("127.0.0.1".to_owned()),
        (false, true) => Some("[::1]".to_owned()),
        (false, false) => specific.filter(|address| !is_link_local(*address)).map(written),
    }
}

/// A port that a pane's process listens on, for its pill.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Listening {
    pub holder: Id,
    pub process: String,
    pub port: u16,
    pub protocol: Protocol,
    pub address: String,
    pub families: Families,
    pub reach: Reach,
    /// `localhost`, `127.0.0.1`, `[::1]`. `None` where a browser can't reach
    /// it.
    pub host: Option<String>,
}

impl Listening {
    /// `None` for UDP, too.
    pub fn url(&self) -> Option<String> {
        url(self.protocol, self.host.as_deref(), self.port)
    }

    /// What a pill says: `localhost:3000`.
    pub fn endpoint(&self) -> String {
        format!("{}:{}", self.host.as_ref().unwrap_or(&self.address), self.port)
    }

    pub fn said_reach(&self) -> String {
        self.reach.words(&self.address)
    }

    fn of(id: Id, protocol: Protocol, port: u16, snapshot: &Snapshot) -> Option<Self> {
        let sockets = snapshot.facts.get(&id)?.sockets.as_ref()?;
        let held: Vec<&Socket> = sockets.holding(protocol, port).collect();
        if held.is_empty() {
            return None;
        }
        let Bound { address, reach, families, host } = Bound::of_sockets(held);
        let process = snapshot.name(id).to_owned();
        Some(Self { holder: id, process, port, protocol, address, families, reach, host })
    }
}

impl Reach {
    pub(crate) fn words(self, address: &str) -> String {
        match self {
            Self::ThisComputer => "This computer".to_owned(),
            Self::Network => "Network".to_owned(),
            Self::Address => format!("Network · {address}"),
        }
    }
}

pub(crate) fn url(protocol: Protocol, host: Option<&str>, port: u16) -> Option<String> {
    let host = host.filter(|_| protocol == Protocol::Tcp)?;
    Some(format!("http://{host}:{port}"))
}

/// What `processes` listen on, by port: a process's v4 and v6 together. With
/// `udp`, its bound UDP too.
pub fn listening(processes: &[Id], udp: bool, snapshot: &Snapshot) -> Vec<Listening> {
    let mut seen = HashSet::new();
    let mut found: Vec<Listening> = Vec::new();
    for id in processes.iter().filter(|id| seen.insert(**id)) {
        let Some(sockets) = snapshot.facts.get(id).and_then(|facts| facts.sockets.as_ref()) else {
            continue;
        };
        let mut ports: Vec<(Protocol, u16)> = sockets
            .listeners()
            .filter_map(|socket| Some((socket.protocol()?, socket.local_port)))
            .filter(|(protocol, _)| udp || *protocol == Protocol::Tcp)
            .collect();
        ports.sort_unstable();
        ports.dedup();
        let ports = ports.into_iter();
        found.extend(
            ports.filter_map(|(protocol, port)| Listening::of(*id, protocol, port, snapshot)),
        );
    }
    found.sort_by_key(|port| (port.port, port.holder.pid, port.protocol));
    found
}

/// This user's processes that hold a port, the oldest first: a server's
/// workers share its socket, and a child has its parent's.
pub fn holders(protocol: Protocol, port: u16, snapshot: &Snapshot) -> Vec<Listening> {
    let mut found: Vec<Listening> = snapshot
        .facts
        .keys()
        .filter_map(|id| Listening::of(*id, protocol, port, snapshot))
        .collect();
    found.sort_by_key(|port| port.holder);
    found
}

/// The first of `tabs` with a process that listens on `port`, for Docker,
/// which couldn't publish on it.
pub fn tab_holding(port: u16, tabs: &[Tab], snapshot: &Snapshot) -> Option<(TabId, Listening)> {
    tabs.iter().find_map(|tab| {
        let placed: Vec<Id> = snapshot.panes_of(tab.id).flat_map(|pane| pane.placed()).collect();
        let held =
            listening(&placed, false, snapshot).into_iter().find(|held| held.port == port)?;
        Some((tab.id, held))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Written as in the data: `127.0.0.1`, and `::+4` for one that serves
    /// both families.
    fn read(ends: &[&str]) -> Bound {
        let ends: Ends = ends
            .iter()
            .map(|text| {
                let (address, both) = match text.strip_suffix("+4") {
                    Some(address) => (address, true),
                    None => (*text, false),
                };
                let address: IpAddr = address.parse().unwrap();
                (Some(address), if both { Families::BOTH } else { family(address) })
            })
            .collect();
        Bound::of(&ends)
    }

    #[test]
    fn a_url_names_an_address_that_answers() {
        let hosts: [(&[&str], Option<&str>, Reach, &str); 11] = [
            (&["127.0.0.1", "::1"], Some("localhost"), Reach::ThisComputer, "127.0.0.1"),
            (&["127.0.0.1"], Some("127.0.0.1"), Reach::ThisComputer, "127.0.0.1"),
            (&["::1"], Some("[::1]"), Reach::ThisComputer, "[::1]"),
            (&["::+4"], Some("localhost"), Reach::Network, "*"),
            (&["::"], Some("[::1]"), Reach::Network, "*"),
            (&["0.0.0.0"], Some("127.0.0.1"), Reach::Network, "*"),
            (&["192.0.2.7"], Some("192.0.2.7"), Reach::Address, "192.0.2.7"),
            (&["2001:db8::7"], Some("[2001:db8::7]"), Reach::Address, "[2001:db8::7]"),
            // It needs its interface's name.
            (&["fe80::1"], None, Reach::Address, "[fe80::1]"),
            // An alias of loopback: 127.0.0.1 doesn't reach it.
            (&["127.0.0.2"], Some("127.0.0.2"), Reach::ThisComputer, "127.0.0.2"),
            (&["127.0.0.1", "192.0.2.7"], Some("127.0.0.1"), Reach::Address, "192.0.2.7"),
        ];
        for (ends, host, reach, address) in hosts {
            let bound = read(ends);
            assert_eq!(bound.host.as_deref(), host, "{ends:?}");
            assert_eq!(bound.reach, reach, "{ends:?}");
            assert_eq!(bound.address, address, "{ends:?}");
        }
    }

    #[test]
    fn a_published_port_is_where_docker_says() {
        let of = |address| {
            let (bound, _) = Bound::published(address);
            (bound.host, bound.reach, bound.families)
        };
        let host = |host: &str| Some(host.to_owned());
        assert_eq!(of(""), (host("localhost"), Reach::Network, Families::BOTH));
        assert_eq!(of("0.0.0.0"), (host("127.0.0.1"), Reach::Network, Families::V4));
        assert_eq!(of("::"), (host("[::1]"), Reach::Network, Families::V6));
        assert_eq!(of("192.0.2.4"), (host("192.0.2.4"), Reach::Address, Families::V4));
        assert_eq!(of("fe80::1").0, None);
    }
}
