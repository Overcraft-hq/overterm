//! The sockets a process holds, and how they are read where each has to be
//! asked for.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt;
use std::net::IpAddr;

use crate::process::Id;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Protocol {
    Tcp,
    Udp,
}

impl fmt::Display for Protocol {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Tcp => "tcp",
            Self::Udp => "udp",
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Ip(Protocol),
    Unix,
    /// Raw, the kernel's own and the like: no port.
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TcpState {
    Closed,
    Listen,
    SynSent,
    SynReceived,
    Established,
    CloseWait,
    FinWait1,
    Closing,
    LastAck,
    FinWait2,
    TimeWait,
}

impl TcpState {
    pub fn words(self) -> &'static str {
        match self {
            Self::Closed => "closed",
            Self::Listen => "listening",
            Self::SynSent => "connecting",
            Self::SynReceived => "accepting",
            Self::Established => "established",
            Self::CloseWait => "closing (its peer closed)",
            Self::FinWait1 | Self::FinWait2 | Self::Closing => "closing",
            Self::LastAck => "closing (last ack)",
            Self::TimeWait => "time wait",
        }
    }
}

/// The families a socket serves: one for `::` may serve both.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, PartialOrd, Ord)]
pub struct Families {
    pub v4: bool,
    pub v6: bool,
}

impl Families {
    pub const V4: Self = Self { v4: true, v6: false };
    pub const V6: Self = Self { v4: false, v6: true };
    pub const BOTH: Self = Self { v4: true, v6: true };

    pub fn with(self, other: Self) -> Self {
        Self { v4: self.v4 || other.v4, v6: self.v6 || other.v6 }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Socket {
    /// Its number in the process, where the system gives one.
    pub descriptor: Option<i32>,
    /// The system's mark of it, the same in every process that inherited it;
    /// 0 where there is none.
    pub handle: u64,
    pub kind: Kind,
    pub families: Families,
    /// `::ffff:127.0.0.1` is written as the `127.0.0.1` it means, so that the
    /// two ends of a connection are the same whatever each was made as.
    pub local: Option<IpAddr>,
    pub local_port: u16,
    pub remote: Option<IpAddr>,
    pub remote_port: u16,
    pub state: Option<TcpState>,
    /// Connections that the system took and the program hasn't yet, and how
    /// many it lets wait: one at its limit doesn't answer.
    pub waiting: Option<u32>,
    pub room: Option<u32>,
    /// Where one of a file system's listens.
    pub path: Option<String>,
}

impl Socket {
    pub fn new(kind: Kind) -> Self {
        Self {
            descriptor: None,
            handle: 0,
            kind,
            families: Families::default(),
            local: None,
            local_port: 0,
            remote: None,
            remote_port: 0,
            state: None,
            waiting: None,
            room: None,
            path: None,
        }
    }

    /// One that listens on TCP.
    pub fn listening(local: IpAddr, port: u16, families: Families) -> Self {
        Self {
            families,
            local: Some(local.to_canonical()),
            local_port: port,
            state: Some(TcpState::Listen),
            ..Self::new(Kind::Ip(Protocol::Tcp))
        }
    }

    pub fn protocol(&self) -> Option<Protocol> {
        match self.kind {
            Kind::Ip(protocol) => Some(protocol),
            _ => None,
        }
    }

    /// On TCP.
    pub fn is_listening(&self) -> bool {
        self.kind == Kind::Ip(Protocol::Tcp) && self.state == Some(TcpState::Listen)
    }

    /// A UDP server's: a port, and nobody at the other end.
    pub fn is_bound_udp(&self) -> bool {
        self.kind == Kind::Ip(Protocol::Udp) && self.local_port != 0 && self.remote_port == 0
    }

    pub fn is_listener(&self) -> bool {
        self.is_listening() || self.is_bound_udp()
    }

    pub fn is_unix_listener(&self) -> bool {
        self.kind == Kind::Unix && self.path.is_some()
    }

    fn holds(&self, protocol: Protocol, port: u16) -> bool {
        self.local_port == port
            && match protocol {
                Protocol::Tcp => self.is_listening(),
                Protocol::Udp => self.is_bound_udp(),
            }
    }
}

/// `TCP 127.0.0.1:3000, listening`, `UDP *:5353`,
/// `TCP 127.0.0.1:52000 → 127.0.0.1:3000, established`.
impl fmt::Display for Socket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let protocol = match self.kind {
            Kind::Ip(Protocol::Tcp) => "TCP",
            Kind::Ip(Protocol::Udp) => "UDP",
            Kind::Unix => {
                return match &self.path {
                    Some(path) => write!(f, "unix {path}, listening"),
                    None => f.write_str("unix socket"),
                };
            }
            Kind::Other => return f.write_str("socket"),
        };
        write!(f, "{protocol} {}", end(self.local, self.local_port))?;
        if self.remote_port != 0 {
            write!(f, " → {}", end(self.remote, self.remote_port))?;
        }
        match self.state {
            Some(state) => write!(f, ", {}", state.words()),
            None => Ok(()),
        }
    }
}

fn end(address: Option<IpAddr>, port: u16) -> String {
    match address.filter(|address| !address.is_unspecified()) {
        None => format!("*:{port}"),
        Some(IpAddr::V6(address)) => format!("[{address}]:{port}"),
        Some(address) => format!("{address}:{port}"),
    }
}

/// `fe80::/10` needs the interface to be reached.
pub(crate) fn is_link_local(address: IpAddr) -> bool {
    matches!(address, IpAddr::V6(address) if address.is_unicast_link_local())
}

/// One process's sockets, as far as they were read.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct Sockets {
    /// TCP and UDP, and those of a file system that listen.
    pub all: Vec<Socket>,
    /// Everything it holds open, of any kind.
    pub descriptors: Option<usize>,
    /// How many of those are sockets of a file system.
    pub unix: usize,
    /// It holds more than are read at once.
    pub bound: Option<Bound>,
}

impl Sockets {
    pub fn listeners(&self) -> impl Iterator<Item = &Socket> {
        self.all.iter().filter(|socket| socket.is_listener())
    }

    pub fn listens_on_tcp(&self) -> bool {
        self.all.iter().any(Socket::is_listening)
    }

    pub fn holding(&self, protocol: Protocol, port: u16) -> impl Iterator<Item = &Socket> {
        self.all.iter().filter(move |socket| socket.holds(protocol, port))
    }

    /// The TCP ports it listens on, each once.
    pub fn ports(&self) -> Vec<u16> {
        let ports: BTreeSet<u16> =
            self.all.iter().filter(|socket| socket.is_listening()).map(|s| s.local_port).collect();
        ports.into_iter().collect()
    }
}

/// A process with too many to read at once: they are read in turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Bound {
    pub sockets: usize,
    pub at_once: usize,
    /// Readings until each was read.
    pub readings: usize,
    /// Readings until those that listen are read again.
    pub listeners: u64,
}

/// Reads sockets, one reading after the other. It keeps what it needs of the
/// last; a [`System`](crate::system::System) makes it, the sampler has it.
pub trait SocketReader: Send {
    /// A new reading. What isn't in `live` is forgotten.
    fn begin(&mut self, live: &HashSet<Id>);

    /// `None` where this user may not know, or it is gone.
    fn read(&mut self, id: Id) -> Option<Sockets>;

    /// What listens in processes that this user can't read, as far as the
    /// system says so without being asked for each.
    fn others(&mut self) -> Vec<Foreign> {
        Vec::new()
    }
}

/// A listener of somebody else's process.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Foreign {
    pub socket: Socket,
    pub pid: Option<u32>,
    /// Its program's name, where only that is known.
    pub name: Option<String>,
    pub user: Option<crate::process::User>,
}

/// What a process holds open, for a system where each has to be asked about.
pub trait Descriptors: Send {
    /// How many there are, and which are sockets. `None` where it can't be
    /// known.
    fn list(&self, id: Id) -> Option<(usize, Vec<i32>)>;

    fn socket(&self, pid: u32, descriptor: i32) -> Option<Socket>;
}

/// Reads every socket by its number, bounded: a process may have tens of
/// thousands.
///
/// A process's sockets are read again when the count of what it holds open
/// changed, and else every [`AGAIN`](Self::AGAIN) readings, since one closed
/// and another opened leave the count as it was. No more than
/// [`AT_ONCE`](Self::AT_ONCE) of one process are read at a time, the next
/// reading going on where the last ended; those that listen are kept
/// meanwhile, and looked at again.
pub struct Scan<D> {
    descriptors: D,
    reading: u64,
    processes: HashMap<Id, Known>,
    at_once: usize,
}

#[derive(Default)]
struct Known {
    count: Option<usize>,
    sockets: BTreeMap<i32, Socket>,
    unix: HashSet<i32>,
    /// Where to go on.
    next: i32,
    /// Still to be read until each was.
    left: usize,
    /// The readings when each had been read, and when those that listen were.
    whole: Option<u64>,
    listeners: Option<u64>,
}

impl<D: Descriptors> Scan<D> {
    pub const AT_ONCE: usize = 2_000;
    /// Ten seconds at the usual pace.
    pub const AGAIN: u64 = 5;

    pub fn new(descriptors: D) -> Self {
        Self::with(descriptors, Self::AT_ONCE)
    }

    pub fn with(descriptors: D, at_once: usize) -> Self {
        Self { descriptors, reading: 0, processes: HashMap::new(), at_once: at_once.max(1) }
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn descriptors_mut(&mut self) -> &mut D {
        &mut self.descriptors
    }

    fn is_due(&self, last: Option<u64>) -> bool {
        last.is_none_or(|last| self.reading - last >= Self::AGAIN)
    }

    fn refresh(&self, pid: u32, descriptor: i32, known: &mut Known) {
        known.sockets.remove(&descriptor);
        known.unix.remove(&descriptor);
        let Some(socket) = self.descriptors.socket(pid, descriptor) else { return };
        let keep = match socket.kind {
            Kind::Ip(_) => true,
            Kind::Unix => {
                known.unix.insert(descriptor);
                socket.path.is_some()
            }
            Kind::Other => false,
        };
        if keep {
            known.sockets.insert(descriptor, socket);
        }
    }
}

impl<D: Descriptors> SocketReader for Scan<D> {
    fn begin(&mut self, live: &HashSet<Id>) {
        self.reading += 1;
        self.processes.retain(|id, _| live.contains(id));
    }

    fn read(&mut self, id: Id) -> Option<Sockets> {
        let mut known = self.processes.remove(&id).unwrap_or_default();
        let (count, mut sockets) = self.descriptors.list(id)?;
        sockets.sort_unstable();
        let is_there = |descriptor: &i32| sockets.binary_search(descriptor).is_ok();
        known.sockets.retain(|descriptor, _| is_there(descriptor));
        known.unix.retain(is_there);
        known.left = known.left.min(sockets.len());
        let changed = known.count != Some(count);
        known.count = Some(count);

        let mut reads = 0;
        let bounded = sockets.len() > self.at_once;
        if bounded {
            // What the last reading saw of the rest is old by now.
            known.sockets.retain(|_, socket| socket.is_listener());
            if self.is_due(known.listeners) {
                known.listeners = Some(self.reading);
                let listeners: Vec<i32> =
                    known.sockets.keys().copied().take(self.at_once).collect();
                for descriptor in listeners {
                    self.refresh(id.pid, descriptor, &mut known);
                    reads += 1;
                }
            }
        }
        if changed || (known.left == 0 && self.is_due(known.whole)) {
            known.left = sockets.len();
        }
        let going_on = known.left > 0;
        let mut at = sockets.partition_point(|descriptor| *descriptor < known.next);
        while known.left > 0 && reads < self.at_once {
            let descriptor = sockets[at % sockets.len()];
            self.refresh(id.pid, descriptor, &mut known);
            at = at % sockets.len() + 1;
            known.left -= 1;
            reads += 1;
        }
        known.next = sockets.get(at).copied().unwrap_or(0);
        if (going_on && known.left == 0) || sockets.is_empty() {
            known.whole = Some(self.reading);
        }

        let found = Sockets {
            all: known.sockets.values().cloned().collect(),
            descriptors: Some(count),
            unix: known.unix.len(),
            bound: bounded.then(|| Bound {
                sockets: sockets.len(),
                at_once: self.at_once,
                readings: sockets.len().div_ceil(self.at_once),
                listeners: Self::AGAIN,
            }),
        };
        self.processes.insert(id, known);
        Some(found)
    }
}

#[cfg(test)]
mod tests {
    use std::net::{Ipv4Addr, Ipv6Addr};
    use std::sync::{Arc, Mutex};

    use super::*;

    /// One process's sockets, how many other descriptors it has, and how
    /// many were asked about.
    type State = (BTreeMap<i32, Socket>, usize, usize);

    #[derive(Clone, Default)]
    struct Made(Arc<Mutex<State>>);

    impl Descriptors for Made {
        fn list(&self, id: Id) -> Option<(usize, Vec<i32>)> {
            let made = self.0.lock().unwrap();
            (id.pid == 7).then(|| (made.0.len() + made.1, made.0.keys().copied().collect()))
        }

        fn socket(&self, _: u32, descriptor: i32) -> Option<Socket> {
            let mut made = self.0.lock().unwrap();
            made.2 += 1;
            made.0.get(&descriptor).cloned()
        }
    }

    const ID: Id = Id { start: 1, pid: 7 };

    fn listener(port: u16) -> Socket {
        Socket::listening(Ipv4Addr::LOCALHOST.into(), port, Families::V4)
    }

    fn connection(port: u16) -> Socket {
        Socket { state: Some(TcpState::Established), remote_port: 443, ..listener(port) }
    }

    impl Made {
        fn asked(&self) -> usize {
            std::mem::take(&mut self.0.lock().unwrap().2)
        }

        fn put(&self, descriptor: i32, socket: Socket) {
            self.0.lock().unwrap().0.insert(descriptor, socket);
        }
    }

    fn read(scan: &mut Scan<Made>) -> Sockets {
        scan.begin(&HashSet::from([ID]));
        scan.read(ID).unwrap()
    }

    #[test]
    fn sockets_are_read_again_when_the_count_changed_and_now_and_then() {
        let made = Made::default();
        made.put(3, listener(3000));
        made.put(4, connection(50_000));
        let mut scan = Scan::new(made.clone());
        assert_eq!(read(&mut scan).ports(), [3000]);
        assert_eq!(made.asked(), 2);
        // The same count: nothing is asked, until it has been a while.
        made.put(3, listener(4000));
        for _ in 0..4 {
            assert_eq!(read(&mut scan).ports(), [3000]);
        }
        assert_eq!(made.asked(), 0);
        assert_eq!(read(&mut scan).ports(), [4000]);
        made.put(5, listener(5000));
        assert_eq!(read(&mut scan).ports(), [4000, 5000]);
        assert!(scan.read(Id::new(8, 1)).is_none());
    }

    #[test]
    fn a_process_with_many_is_read_in_turn_and_its_listeners_stay() {
        let made = Made::default();
        for descriptor in 0..25 {
            made.put(descriptor, connection(1_000 + descriptor as u16));
        }
        made.put(2, listener(3000));
        let mut scan = Scan::with(made.clone(), 10);
        let mut seen = HashSet::new();
        for reading in 0..3 {
            let sockets = read(&mut scan);
            assert!(made.asked() <= 10);
            assert_eq!(sockets.ports(), [3000], "reading {reading}");
            seen.extend(sockets.all.iter().filter_map(|socket| socket.descriptor.or(Some(0))));
            let bound = Bound { sockets: 25, at_once: 10, readings: 3, listeners: 5 };
            assert_eq!(sockets.bound, Some(bound));
        }
        // It stopped listening: seen at the latest when those are due.
        made.0.lock().unwrap().0.insert(2, connection(3000));
        let still: Vec<_> = (0..5).map(|_| read(&mut scan).ports().len()).collect();
        assert_eq!(still.last(), Some(&0), "{still:?}");
    }

    #[test]
    fn a_socket_is_said_in_words() {
        let mut udp = Socket::new(Kind::Ip(Protocol::Udp));
        udp.local_port = 5353;
        assert_eq!(udp.to_string(), "UDP *:5353");
        assert_eq!(listener(3000).to_string(), "TCP 127.0.0.1:3000, listening");
        let v6 = Socket::listening(Ipv6Addr::LOCALHOST.into(), 80, Families::V6);
        assert_eq!(v6.to_string(), "TCP [::1]:80, listening");
        let mapped = Ipv4Addr::LOCALHOST.to_ipv6_mapped();
        assert_eq!(Socket::listening(mapped.into(), 80, Families::V6).local, listener(80).local);
        let peer = Socket { remote: listener(1).local, ..connection(52_000) };
        assert_eq!(peer.to_string(), "TCP 127.0.0.1:52000 → 127.0.0.1:443, established");
        let mut unix = Socket::new(Kind::Unix);
        assert_eq!(unix.to_string(), "unix socket");
        unix.path = Some("/tmp/acme.sock".into());
        assert_eq!(unix.to_string(), "unix /tmp/acme.sock, listening");
    }
}
