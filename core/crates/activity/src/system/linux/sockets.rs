//! Sockets on Linux: the system's tables say what each is and whose, and a
//! process's descriptors which are its own.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use super::here::{Folder, Linux, whole};
use super::text;
use crate::process::{Id, User};
use crate::sockets::{Descriptors, Foreign, Kind, Protocol, Scan, Socket, SocketReader, Sockets};

/// A hundred thousand sockets.
const LONGEST: u64 = 16 << 20;

const TABLES: [(&str, Protocol); 4] = [
    ("/proc/net/tcp", Protocol::Tcp),
    ("/proc/net/tcp6", Protocol::Tcp),
    ("/proc/net/udp", Protocol::Udp),
    ("/proc/net/udp6", Protocol::Udp),
];

/// Every socket of the computer, by its number.
#[derive(Default)]
pub struct Tables {
    ip: HashMap<u64, (Socket, User)>,
    /// Those that listen, by path.
    unix: HashMap<u64, Option<String>>,
}

impl Tables {
    pub fn read() -> Self {
        let mut tables = Self::of_kind(|_| true).unwrap_or_default();
        let unix = whole("/proc/net/unix", LONGEST).unwrap_or_default();
        tables.unix = text::unix_sockets(&unix).collect();
        tables
    }

    /// `None`: none of them could be read.
    pub fn of(protocol: Protocol) -> Option<Self> {
        Self::of_kind(|one| one == protocol)
    }

    fn of_kind(is_wanted: impl Fn(Protocol) -> bool) -> Option<Self> {
        let mut ip = HashMap::new();
        let mut is_read = false;
        for (path, protocol) in TABLES.into_iter().filter(|(_, one)| is_wanted(*one)) {
            // There is none for IPv6 where it is off.
            let Some(table) = whole(path, LONGEST) else { continue };
            is_read = true;
            // One that waits for its end belongs to nobody, and has no number.
            let sockets = text::sockets(&table, protocol).filter(|(socket, _)| socket.handle != 0);
            ip.extend(sockets.map(|one| (one.0.handle, one)));
        }
        text::settle_families(&mut ip);
        is_read.then(|| Self { ip, unix: HashMap::new() })
    }

    pub fn socket(&self, number: u64, descriptor: i32) -> Option<Socket> {
        let socket = match (self.ip.get(&number), self.unix.get(&number)) {
            (Some((socket, _)), _) => socket.clone(),
            (None, Some(path)) => {
                Socket { handle: number, path: path.clone(), ..Socket::new(Kind::Unix) }
            }
            (None, None) => return None,
        };
        Some(Socket { descriptor: Some(descriptor), ..socket })
    }

    pub fn has_listener(&self, protocol: Protocol, port: u16) -> bool {
        self.listeners()
            .any(|(socket, _)| socket.local_port == port && socket.protocol() == Some(protocol))
    }

    fn listeners(&self) -> impl Iterator<Item = &(Socket, User)> {
        self.ip.values().filter(|(socket, _)| socket.is_listener())
    }
}

/// What a process has open. Which of it are sockets is known only when each is
/// looked at, so all of it is given for sockets.
pub struct Links(pub Linux);

struct Looked {
    links: Links,
    tables: Tables,
    /// Of the process that was listed last.
    folder: RefCell<Option<(u32, Folder)>>,
}

impl Descriptors for Looked {
    fn list(&self, id: Id) -> Option<(usize, Vec<i32>)> {
        let folder = self.links.0.of(id)?;
        let all = folder.descriptors()?;
        *self.folder.borrow_mut() = Some((id.pid, folder));
        Some((all.len(), all))
    }

    fn socket(&self, pid: u32, descriptor: i32) -> Option<Socket> {
        let folder = self.folder.borrow();
        let (_, folder) = folder.as_ref().filter(|(of, _)| *of == pid)?;
        self.tables.socket(text::socket_number(&folder.descriptor(descriptor)?)?, descriptor)
    }
}

pub struct Reader {
    scan: Scan<Looked>,
    /// The listeners whose holder was found in this reading.
    held: HashSet<u64>,
}

impl Reader {
    pub fn new(links: Links) -> Self {
        let looked = Looked { links, tables: Tables::default(), folder: RefCell::new(None) };
        Self { scan: Scan::new(looked), held: HashSet::new() }
    }
}

impl SocketReader for Reader {
    fn begin(&mut self, live: &HashSet<Id>) {
        self.scan.descriptors_mut().tables = Tables::read();
        self.held.clear();
        self.scan.begin(live);
    }

    fn read(&mut self, id: Id) -> Option<Sockets> {
        let read = self.scan.read(id)?;
        self.held.extend(read.listeners().map(|socket| socket.handle));
        self.scan.descriptors_mut().folder = RefCell::new(None);
        Some(read)
    }

    /// Whose they are, and no more: which process has one, only root is told.
    /// This user's own are among them where a process doesn't let even its
    /// own user look.
    fn others(&mut self) -> Vec<Foreign> {
        let tables = &self.scan.descriptors_mut().tables;
        let unheld = tables.listeners().filter(|(socket, _)| !self.held.contains(&socket.handle));
        let mut others: Vec<Foreign> = unheld
            .map(|(socket, user)| Foreign {
                socket: socket.clone(),
                pid: None,
                name: None,
                user: Some(*user),
            })
            .collect();
        others.sort_by_key(|one| (one.socket.local_port, one.socket.handle));
        others
    }
}
