//! What listens in other users' processes. Linux and Windows say it with
//! everything else, though Linux not which process it is. On macOS `nettop`
//! is asked, now and then: the one program that may tell. What it says is
//! only believed when it has all that this user is known to listen on.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::time::Duration;

use jiff::Timestamp;

use crate::process::Id;
use crate::snapshot::Snapshot;
use crate::sockets::{Families, Foreign, Kind, Protocol, Socket, TcpState};
use crate::text::count;

/// `nettop`, once: numbers and no names, and nothing but the state.
pub const NETTOP: &str = "/usr/bin/nettop";
pub const NETTOP_ARGUMENTS: [&str; 6] = ["-L", "1", "-n", "-x", "-J", "state"];

/// What `nettop` printed: what listens on TCP, and UDP ports with nobody at
/// the other end, each once. `None` for a text that isn't its own: nothing
/// is known then, which isn't the same as nothing.
pub fn read_nettop(text: &str) -> Option<Vec<Foreign>> {
    let mut lines = text.trim_end_matches(['\n', '\r']).lines();
    if lines.next()?.trim() != ",state," {
        return None;
    }
    let mut found: Vec<Foreign> = Vec::new();
    let mut seen = HashSet::new();
    let mut process: Option<(&str, u32)> = None;
    for line in lines {
        if !line.contains("<->") {
            // `name.pid,,`: a name may have dots and spaces.
            let (name, pid) = line.strip_suffix(",,")?.rsplit_once('.')?;
            let pid = pid.parse().ok().filter(|pid| *pid > 0)?;
            process = (!name.is_empty()).then_some((name, pid));
            process?;
            continue;
        }
        let (name, pid) = process?;
        let Some(socket) = flow(line.strip_suffix(',')?)? else { continue };
        if seen.insert((pid, socket.clone())) {
            let name = Some(name.to_owned());
            found.push(Foreign { socket, pid: Some(pid), name, user: None });
        }
    }
    Some(found)
}

/// `tcp4 127.0.0.1:8021<->*:*,Listen`, `udp6 *.5353<->*.*,`. The outer
/// `None` is a line that can't be read, the inner one a flow that listens for
/// nobody.
fn flow(line: &str) -> Option<Option<Socket>> {
    let (rest, state) = line.rsplit_once(',')?;
    let (protocol, ends) = rest.split_once(' ')?;
    let (local, remote) = ends.split_once("<->")?;
    let (protocol, families) = match protocol {
        "tcp4" => (Protocol::Tcp, Families::V4),
        "tcp6" => (Protocol::Tcp, Families::V6),
        "udp4" => (Protocol::Udp, Families::V4),
        "udp6" => (Protocol::Udp, Families::V6),
        _ => return Some(None),
    };
    let (address, port) = end(local, families)?;
    let listens = match protocol {
        Protocol::Tcp => state == "Listen",
        Protocol::Udp => matches!(remote, "*:*" | "*.*"),
    };
    let socket = Socket {
        families,
        local: Some(address),
        local_port: port,
        state: (protocol == Protocol::Tcp).then_some(TcpState::Listen),
        ..Socket::new(Kind::Ip(protocol))
    };
    Some((listens && port != 0).then_some(socket))
}

/// The port is behind the last `:` of an IPv4 address and the last `.` of an
/// IPv6 one, whose interface (`%en0`) is left out.
fn end(text: &str, families: Families) -> Option<(IpAddr, u16)> {
    let (host, port) = text.rsplit_once(if families.v6 { '.' } else { ':' })?;
    let port = if port == "*" { 0 } else { port.parse().ok()? };
    let host = host.split('%').next()?;
    let address = match host {
        "*" if families.v6 => Ipv6Addr::UNSPECIFIED.into(),
        "*" => Ipv4Addr::UNSPECIFIED.into(),
        host => host.parse::<IpAddr>().ok()?.to_canonical(),
    };
    Some((address, port))
}

/// What this user listens on over TCP, with every holder: what an answer has
/// to have, one holder of each.
pub type Expected = BTreeMap<u16, BTreeSet<u32>>;

/// `among`: only of these.
pub fn expected(snapshot: &Snapshot, among: Option<&HashSet<Id>>) -> Expected {
    let mut expected = Expected::new();
    for (id, facts) in &snapshot.facts {
        let is_own = snapshot.table.get(*id).is_some_and(|process| process.is_own(snapshot.user));
        if is_own && among.is_none_or(|among| among.contains(id)) {
            for port in facts.ports() {
                expected.entry(port).or_default().insert(id.pid);
            }
        }
    }
    expected
}

/// What an answer is worth.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// It has all that this user listens on.
    Checked,
    /// There was nothing to compare it with.
    Unchecked,
    /// It lacks this many of the user's own: it wasn't shown everything.
    Blind(usize),
    /// There was none, and why.
    Failed(String),
}

/// One answer of `nettop`'s.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    pub listeners: Vec<Foreign>,
    pub outcome: Outcome,
    /// When it was asked.
    pub at: Timestamp,
    expected: Expected,
}

impl Asked {
    /// How long it is waited for, and how much it may say.
    pub const TIME: Duration = Duration::from_secs(5);
    pub const LONGEST: usize = 1 << 20;

    pub fn new(printed: Result<&str, String>, at: Timestamp, expected: Expected) -> Self {
        let read = printed.and_then(|text| {
            read_nettop(text).ok_or_else(|| "nettop’s answer couldn’t be read".to_owned())
        });
        match read {
            Ok(listeners) => {
                let outcome = check(&listeners, &expected);
                Self { listeners, outcome, at, expected }
            }
            Err(why) => Self { listeners: Vec::new(), outcome: Outcome::Failed(why), at, expected },
        }
    }

    pub fn is_believed(&self) -> bool {
        matches!(self.outcome, Outcome::Checked | Outcome::Unchecked)
    }

    /// Checked again with what this user still listens on: one that was
    /// closed meanwhile proves nothing.
    pub fn checked_again(&self, now: &Expected) -> Self {
        if matches!(self.outcome, Outcome::Failed(_)) {
            return self.clone();
        }
        let still: Expected = self
            .expected
            .iter()
            .filter_map(|(port, pids)| {
                let both: BTreeSet<u32> = pids.intersection(now.get(port)?).copied().collect();
                (!both.is_empty()).then_some((*port, both))
            })
            .collect();
        Self { outcome: check(&self.listeners, &still), ..self.clone() }
    }
}

fn check(listeners: &[Foreign], expected: &Expected) -> Outcome {
    if expected.is_empty() {
        return Outcome::Unchecked;
    }
    let has = |port: u16, pids: &BTreeSet<u32>| {
        listeners.iter().any(|listener| {
            listener.socket.is_listening()
                && listener.socket.local_port == port
                && listener.pid.is_some_and(|pid| pids.contains(&pid))
        })
    };
    match expected.iter().filter(|(port, pids)| !has(**port, pids)).count() {
        0 => Outcome::Checked,
        missing => Outcome::Blind(missing),
    }
}

/// How the list of ports knows what others listen on.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Others {
    /// Nobody asked: only this user's are shown.
    #[default]
    Off,
    /// The system says it with every reading. Linux doesn't say which
    /// process it is.
    Known { with_process: bool },
    /// It can't be asked here, and why.
    Unavailable(String),
    /// The first answer isn't there yet.
    Reading,
    /// The last answer, and how often one is asked for.
    Asked { asked: Asked, every: Duration },
}

impl Others {
    /// For the line below the list.
    pub fn sentence(&self) -> Option<String> {
        const WHOSE: &str = "Other users’ listeners";
        Some(match self {
            Self::Off => return None,
            Self::Known { with_process: true } => format!("{WHOSE} are shown too"),
            Self::Known { with_process: false } => format!(
                "{WHOSE} are shown too, without the process: the system doesn’t say whose it is"
            ),
            Self::Unavailable(why) => format!("{WHOSE}: {why}"),
            Self::Reading => format!("{WHOSE}: reading…"),
            Self::Asked { asked, every } => {
                let every = every.as_secs();
                match &asked.outcome {
                    Outcome::Checked => format!(
                        "{WHOSE} are read through nettop every {every} s, checked against yours"
                    ),
                    Outcome::Unchecked => format!(
                        "{WHOSE} are read through nettop every {every} s — unchecked: you have \
                         none to compare with"
                    ),
                    Outcome::Blind(missing) => format!(
                        "{WHOSE}: unknown — nettop’s answer lacks {} of yours",
                        count(*missing, "listener", "listeners")
                    ),
                    Outcome::Failed(why) => format!("{WHOSE}: unknown — {why}"),
                }
            }
        })
    }

    pub(super) fn listeners<'a>(&'a self, snapshot: &'a Snapshot) -> (&'a [Foreign], Timestamp) {
        match self {
            Self::Known { .. } => (&snapshot.foreign, snapshot.now.wall),
            Self::Asked { asked, .. } if asked.is_believed() => (&asked.listeners, asked.at),
            _ => (&[], snapshot.now.wall),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PRINTED: &str = include_str!("../../tests/data/nettop.txt");

    fn expected(ports: &[(u16, &[u32])]) -> Expected {
        ports.iter().map(|(port, pids)| (*port, pids.iter().copied().collect())).collect()
    }

    #[test]
    fn what_nettop_prints_is_read() {
        let found = read_nettop(PRINTED).unwrap();
        let said: Vec<String> = found
            .iter()
            .map(|one| {
                format!("{} {} {}", one.name.as_ref().unwrap(), one.pid.unwrap(), one.socket)
            })
            .collect();
        assert_eq!(
            said,
            [
                "launchd 1 TCP 127.0.0.1:8021, listening",
                "launchd 1 TCP [::1]:8021, listening",
                "acme-daemon 311 UDP *:5353",
                "acme-daemon 311 UDP *:5353",
                "Globex Helper (Renderer) 2042 TCP [fe80::1]:7000, listening",
                "fake.server.v2 4242 TCP *:3000, listening",
            ]
        );
        assert_eq!(found[2].socket.families, Families::V4);
        assert_eq!(found[3].socket.families, Families::V6);
    }

    #[test]
    fn anything_else_is_not_known() {
        for text in [
            "",
            "time,state,\nacme.1,,\n",
            ",state,\ntcp4 127.0.0.1:80<->*:*,Listen,\n",
            ",state,\nacme,,\n",
            ",state,\nacme.12,,\ntcp4 127.0.0.1-80<->*:*,Listen,\n",
            ",state,\nacme.12,,\nnetstat: sysctl: Operation not permitted\n",
        ] {
            assert_eq!(read_nettop(text), None, "{text:?}");
        }
        assert_eq!(read_nettop(",state,\n"), Some(vec![]), "nothing listens");
    }

    #[test]
    fn an_answer_is_held_against_what_is_known() {
        let at = Timestamp::UNIX_EPOCH;
        let of = |expected: Expected| Asked::new(Ok(PRINTED), at, expected);
        assert_eq!(of(expected(&[(3000, &[4242, 4243])])).outcome, Outcome::Checked);
        assert_eq!(of(expected(&[])).outcome, Outcome::Unchecked);
        let mine = expected(&[(3000, &[4242]), (3001, &[4300])]);
        assert_eq!(of(mine).outcome, Outcome::Blind(1));
        assert_eq!(of(expected(&[(3000, &[999])])).outcome, Outcome::Blind(1));

        let blind = Asked::new(Ok(",state,\n"), at, expected(&[(3001, &[4300])]));
        assert!(!blind.is_believed(), "no listener at all is no answer");
        let again = blind.checked_again(&expected(&[]));
        assert_eq!(again.outcome, Outcome::Unchecked, "it was closed meanwhile");
        assert!(again.is_believed());
        let failed = Asked::new(Err("nettop failed (exit 1)".to_owned()), at, expected(&[]));
        assert!(!failed.is_believed());
        assert!(!Asked::new(Ok("garbage"), at, expected(&[])).is_believed());
    }
}
