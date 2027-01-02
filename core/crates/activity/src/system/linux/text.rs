//! What the files of `/proc` say. Nothing here reads one, so that it is tested
//! on every system.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use crate::meters::{Core, Counters, Transfer};
use crate::process::{Id, Process, Status, User, Users};
use crate::sockets::{Families, Kind, Protocol, Socket, TcpState};

/// `/proc/<pid>/stat`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stat {
    pub pid: u32,
    /// At most 15 bytes, and whatever the program wrote there.
    pub name: String,
    pub state: char,
    pub parent: u32,
    pub group: u32,
    pub session: u32,
    pub terminal: Option<u64>,
    pub terminal_group: Option<u32>,
    /// In ticks: the program's and the system's for it.
    pub cpu: u64,
    pub priority: i32,
    pub nice: i8,
    pub threads: u32,
    /// In ticks since the computer started.
    pub start: u64,
    /// In pages.
    pub resident: u64,
    /// Where its stack begins, 0 where that isn't told.
    pub stack: u64,
}

impl Stat {
    pub fn read(text: &[u8]) -> Option<Self> {
        // The name is in brackets, and may have brackets, spaces and lines.
        let open = text.iter().position(|byte| *byte == b'(')?;
        let close = text.iter().rposition(|byte| *byte == b')')?;
        let pid = std::str::from_utf8(&text[..open]).ok()?.trim().parse().ok()?;
        let name = String::from_utf8_lossy(text.get(open + 1..close)?).into_owned();
        let rest = std::str::from_utf8(text.get(close + 1..)?).ok()?;
        let fields: Vec<&str> = rest.split_ascii_whitespace().collect();
        let number = |at: usize| fields.get(at)?.parse::<i64>().ok();
        let positive = |at| number(at).and_then(|number| u32::try_from(number).ok());
        let long = |at: usize| fields.get(at)?.parse::<u64>().ok();
        // As a signed number, whatever it means.
        let terminal = number(4)?.cast_unsigned() & 0xffff_ffff;
        Some(Self {
            pid,
            name,
            state: fields.first()?.chars().next()?,
            parent: positive(1)?,
            group: positive(2)?,
            session: positive(3)?,
            terminal: (terminal != 0).then_some(terminal),
            terminal_group: positive(5).filter(|group| *group != 0),
            cpu: long(11)?.saturating_add(long(12)?),
            priority: number(15).and_then(|number| i32::try_from(number).ok())?,
            nice: number(16).and_then(|number| i8::try_from(number).ok())?,
            threads: positive(17)?,
            start: long(19)?,
            resident: long(21)?,
            stack: long(25).unwrap_or(0),
        })
    }

    /// `ticks`: how many there are in a second.
    pub fn id(&self, ticks: u64) -> Id {
        Id::new(self.pid, microseconds(self.start, ticks))
    }

    /// `owner`: whom the process's folder belongs to, whose the process is.
    /// `status` for one of this user's.
    pub fn process(self, ticks: u64, owner: User, about: Option<About>) -> Process {
        // Of another user's nothing more is asked, and nothing more is said.
        // One of this user's that didn't tell isn't wholly theirs.
        let unknown = User(u32::MAX);
        let users = Users { effective: owner, real: unknown, saved: unknown };
        Process {
            id: self.id(ticks),
            parent: self.parent,
            group: self.group,
            terminal: self.terminal,
            terminal_group: self.terminal_group,
            users: about.map_or(users, |about| Users { effective: owner, ..about.users }),
            status: match self.state {
                'T' | 't' => Status::Stopped,
                'Z' | 'X' => Status::Zombie,
                _ => Status::Alive,
            },
            translated: false,
            traced: self.state == 't' || about.is_some_and(|about| about.traced),
            session_leader: self.session == self.pid,
            ignores_hang_up: about.is_some_and(|about| about.ignores_hang_up),
            nice: self.nice,
            short_name: self.name,
        }
    }
}

pub fn microseconds(ticks: u64, a_second: u64) -> u64 {
    let long = u128::from(ticks) * 1_000_000 / u128::from(a_second.max(1));
    u64::try_from(long).unwrap_or(u64::MAX)
}

/// What is taken from `/proc/<pid>/status`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct About {
    pub users: Users,
    pub traced: bool,
    pub ignores_hang_up: bool,
}

impl About {
    pub fn read(text: &[u8]) -> Option<Self> {
        let text = String::from_utf8_lossy(text);
        let field = |name: &str| {
            text.lines().find_map(|line| line.strip_prefix(name)?.strip_prefix(':')).map(str::trim)
        };
        let mut users = field("Uid")?.split_ascii_whitespace().map(|user| user.parse().map(User));
        let mut user = || users.next()?.ok();
        let (real, effective, saved) = (user()?, user()?, user()?);
        const HANG_UP: u64 = 1;
        let ignored = field("SigIgn").and_then(|bits| u64::from_str_radix(bits, 16).ok());
        Some(Self {
            users: Users { effective, real, saved },
            traced: field("TracerPid").is_some_and(|tracer| tracer != "0"),
            ignores_hang_up: ignored.is_some_and(|ignored| ignored & HANG_UP != 0),
        })
    }
}

/// `/proc/<pid>/statm`: pages in memory, and those of them that others may
/// have too.
pub fn memory(text: &[u8]) -> Option<(u64, u64)> {
    let text = std::str::from_utf8(text).ok()?;
    let mut fields = text.split_ascii_whitespace().skip(1).map(str::parse);
    Some((fields.next()?.ok()?, fields.next()?.ok()?))
}

/// `/proc/<pid>/io`: what really came from a disk and went to one.
pub fn transfer(text: &[u8]) -> Option<Transfer<u64>> {
    let text = std::str::from_utf8(text).ok()?;
    let field = |name: &str| {
        text.lines().find_map(|line| line.strip_prefix(name)?.strip_prefix(": "))?.parse().ok()
    };
    Some(Transfer { into: field("read_bytes")?, out: field("write_bytes")? })
}

/// The device's name in `/dev`, by its number as `stat` has it.
pub fn terminal_name(terminal: u64) -> Option<String> {
    let major = terminal >> 8 & 0xfff;
    let minor = terminal & 0xff | terminal >> 12 & 0xf_ff00;
    match major {
        4 if minor < 64 => Some(format!("tty{minor}")),
        4 => Some(format!("ttyS{}", minor - 64)),
        136..=143 => Some(format!("pts/{}", (major - 136) * 256 + minor)),
        _ => None,
    }
}

/// `/etc/passwd`.
pub fn user_name(text: &str, user: User) -> Option<String> {
    text.lines().find_map(|line| {
        let mut fields = line.split(':');
        let name = fields.next()?;
        (fields.nth(1)?.parse() == Ok(user.0) && !name.is_empty()).then(|| name.to_owned())
    })
}

/// `/proc/net/tcp` and the three like it: each socket with the user who made
/// it, by the number a descriptor's link has.
pub fn sockets(text: &str, protocol: Protocol) -> impl Iterator<Item = (Socket, User)> {
    text.lines().skip(1).filter_map(move |line| socket(line, protocol))
}

fn socket(line: &str, protocol: Protocol) -> Option<(Socket, User)> {
    let mut fields = line.split_ascii_whitespace().skip(1);
    let (local, local_port) = end(fields.next()?)?;
    let (remote, remote_port) = end(fields.next()?)?;
    let state = u8::from_str_radix(fields.next()?, 16).ok()?;
    let (_, waiting) = fields.next()?.split_once(':')?;
    let user = User(fields.nth(2)?.parse().ok()?);
    let inode = fields.nth(1)?.parse().ok()?;
    let state = (protocol == Protocol::Tcp).then(|| tcp_state(state)).flatten();
    let is_listening = state == Some(TcpState::Listen);
    let families = match local {
        IpAddr::V4(_) => Families::V4,
        // It takes IPv4 too, unless it was told not to. The file doesn't say;
        // when IPv4 has a listener of its own there, this one can't have.
        IpAddr::V6(address) if address.is_unspecified() => Families::BOTH,
        IpAddr::V6(_) => Families::V6,
    };
    let socket = Socket {
        handle: inode,
        families,
        local: Some(local),
        local_port,
        remote: (remote_port != 0).then_some(remote),
        remote_port,
        state,
        waiting: is_listening.then(|| u32::from_str_radix(waiting, 16).ok()).flatten(),
        ..Socket::new(Kind::Ip(protocol))
    };
    Some((socket, user))
}

/// `0100007F:1F90`: the address in the processor's own order, four bytes at a
/// time.
fn end(text: &str) -> Option<(IpAddr, u16)> {
    let (address, port) = text.split_once(':')?;
    let port = u16::from_str_radix(port, 16).ok()?;
    let word =
        |at: usize| u32::from_str_radix(address.get(at..at + 8)?, 16).ok().map(u32::to_ne_bytes);
    let address: IpAddr = match address.len() {
        8 => Ipv4Addr::from(word(0)?).into(),
        32 => {
            let words = [word(0)?, word(8)?, word(16)?, word(24)?];
            let mut octets = [0; 16];
            for (into, from) in octets.iter_mut().zip(words.as_flattened()) {
                *into = *from;
            }
            Ipv6Addr::from(octets).into()
        }
        _ => return None,
    };
    Some((address.to_canonical(), port))
}

fn tcp_state(state: u8) -> Option<TcpState> {
    Some(match state {
        1 => TcpState::Established,
        2 => TcpState::SynSent,
        3 | 12 => TcpState::SynReceived,
        4 => TcpState::FinWait1,
        5 => TcpState::FinWait2,
        6 => TcpState::TimeWait,
        7 => TcpState::Closed,
        8 => TcpState::CloseWait,
        9 => TcpState::LastAck,
        10 => TcpState::Listen,
        11 => TcpState::Closing,
        _ => return None,
    })
}

/// A listener on every IPv6 address is one on IPv4's too only while nobody
/// else is there.
pub fn settle_families(sockets: &mut HashMap<u64, (Socket, User)>) {
    let on_v4: std::collections::HashSet<(Kind, u16)> = sockets
        .values()
        .filter(|(socket, _)| socket.is_listener() && socket.families == Families::V4)
        .filter(|(socket, _)| socket.local.is_some_and(|local| local.is_unspecified()))
        .map(|(socket, _)| (socket.kind, socket.local_port))
        .collect();
    for (socket, _) in sockets.values_mut().filter(|(socket, _)| socket.families == Families::BOTH)
    {
        if on_v4.contains(&(socket.kind, socket.local_port)) {
            socket.families = Families::V6;
        }
    }
}

/// `/proc/net/unix`: each socket's number, with the path of one that listens.
pub fn unix_sockets(text: &str) -> impl Iterator<Item = (u64, Option<String>)> {
    const LISTENS: u64 = 0x1_0000;
    text.lines().skip(1).filter_map(|line| {
        let mut fields = line.splitn(7, ' ');
        let flags = u64::from_str_radix(fields.nth(3)?, 16).ok()?;
        let rest = fields.nth(2)?.trim_start();
        // The number is filled up to five letters, and a path may have spaces.
        let (number, path) = match rest.split_once(' ') {
            Some((number, path)) => (number, Some(path)),
            None => (rest, None),
        };
        let path = path.filter(|path| !path.is_empty() && flags & LISTENS != 0);
        Some((number.parse().ok()?, path.map(str::to_owned)))
    })
}

/// `socket:[4242]`.
pub fn socket_number(link: &[u8]) -> Option<u64> {
    let number = link.strip_prefix(b"socket:[")?.strip_suffix(b"]")?;
    std::str::from_utf8(number).ok()?.parse().ok()
}

/// A link to a file that was deleted since says so behind its path.
pub fn path(link: &[u8]) -> Option<String> {
    let link = link.strip_suffix(b" (deleted)").unwrap_or(link);
    link.starts_with(b"/").then(|| String::from_utf8_lossy(link).into_owned())
}

/// `pipe:[12]` is a pipe, `anon_inode:[eventfd]` an eventfd.
pub fn kind(link: &[u8]) -> String {
    let link = String::from_utf8_lossy(link);
    match link.split_once(':') {
        Some(("anon_inode", what)) => what.trim_matches(['[', ']']).to_owned(),
        Some((kind, _)) => kind.to_owned(),
        None => link.into_owned(),
    }
}

/// The files that say how the computer is, as they are.
#[derive(Debug, Default)]
pub struct Computer {
    pub stat: String,
    pub memory: String,
    pub load: String,
    pub network: String,
    pub disks: String,
}

impl Computer {
    /// `is_disk`: a whole one, and one that isn't made of others: what a part
    /// of it did is told of the whole too.
    pub fn counters(&self, is_disk: impl Fn(&str) -> bool) -> Option<Counters> {
        let memory = |name: &str| -> Option<u64> {
            let line = self.memory.lines().find_map(|line| line.strip_prefix(name))?;
            let kilobytes = line.strip_prefix(':')?.trim().strip_suffix(" kB")?;
            Some(kilobytes.parse::<u64>().ok()? * 1024)
        };
        let all = memory("MemTotal")?;
        let cached = memory("Cached")?
            + memory("Buffers").unwrap_or(0)
            + memory("SReclaimable").unwrap_or(0);
        let free = memory("MemFree")?;
        let swap = memory("SwapTotal");
        Some(Counters {
            cores: self.cores(),
            memory: all,
            // As `free` has it.
            app: all.saturating_sub(memory("MemAvailable").unwrap_or(free + cached)),
            // Shared memory is counted with the files, and can't be let go.
            cached: cached.saturating_sub(memory("Shmem").unwrap_or(0)),
            swap,
            swap_used: swap.zip(memory("SwapFree")).map(|(swap, free)| swap.saturating_sub(free)),
            load: self.load(),
            network: Some(self.network()),
            disk: self.disks(is_disk),
            ..Counters::default()
        })
    }

    fn cores(&self) -> Vec<Core> {
        let core = |line: &str| {
            let line = line.strip_prefix("cpu")?;
            if !line.starts_with(|first: char| first.is_ascii_digit()) {
                return None;
            }
            // user, nice, system, idle, waiting for a disk, two kinds of
            // interrupts, taken by the host. Guests' are in the first two.
            let ticks = line.split_ascii_whitespace().skip(1).take(8);
            let ticks: Vec<u64> = ticks.map(|ticks| ticks.parse().unwrap_or(0)).collect();
            let all: u64 = ticks.iter().sum();
            let idle: u64 = ticks.iter().skip(3).take(2).sum();
            Some(Core { busy: all - idle, all })
        };
        self.stat.lines().filter_map(core).collect()
    }

    fn load(&self) -> Option<[f64; 3]> {
        let mut load = self.load.split_ascii_whitespace().map(str::parse);
        let mut next = || load.next()?.ok();
        Some([next()?, next()?, next()?])
    }

    fn network(&self) -> Transfer<u64> {
        let mut sum = Transfer::<u64>::default();
        for line in self.network.lines() {
            let Some((name, counts)) = line.split_once(':') else { continue };
            if name.trim() == "lo" {
                continue;
            }
            let mut counts = counts.split_ascii_whitespace().map(str::parse::<u64>);
            let (Some(Ok(into)), Some(Ok(out))) = (counts.next(), counts.nth(7)) else { continue };
            sum.into = sum.into.wrapping_add(into);
            sum.out = sum.out.wrapping_add(out);
        }
        sum
    }

    fn disks(&self, is_disk: impl Fn(&str) -> bool) -> Option<Transfer<u64>> {
        /// Whatever the disk's own are.
        const SECTOR: u64 = 512;
        let mut sum = None;
        for line in self.disks.lines() {
            let mut fields = line.split_ascii_whitespace().skip(2);
            if !fields.next().is_some_and(&is_disk) {
                continue;
            }
            let mut fields = fields.map(str::parse::<u64>);
            let (Some(Ok(read)), Some(Ok(written))) = (fields.nth(2), fields.nth(3)) else {
                continue;
            };
            let sum: &mut Transfer<u64> = sum.get_or_insert_default();
            sum.into = sum.into.wrapping_add(read.wrapping_mul(SECTOR));
            sum.out = sum.out.wrapping_add(written.wrapping_mul(SECTOR));
        }
        sum
    }
}

/// A disk by its name: not one in memory, and not one that lies on others.
pub fn is_disk(name: &str) -> bool {
    !["loop", "ram", "zram", "dm-", "md", "sr", "fd", "nbd"]
        .iter()
        .any(|kind| name.starts_with(kind))
}

/// A command line as `/proc` has it: words with a NUL after each. A program
/// that wrote a title over them leaves one word, with NULs behind it; Chromium
/// writes all its words into one, with spaces.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Words {
    /// As they are.
    Plain,
    /// One text over all of them.
    Title,
    /// One text with the words in it.
    Joined,
}

/// `file`: the program's, by its name.
pub fn words(bytes: &[u8], file: Option<&str>) -> Words {
    let end = bytes.iter().position(|byte| *byte == 0).unwrap_or(bytes.len());
    let (first, rest) = bytes.split_at(end);
    if !first.contains(&b' ') || rest.iter().any(|byte| *byte != 0) {
        return Words::Plain;
    }
    let first = first.split(|byte| *byte == b' ').next().unwrap_or(first);
    let name = first.rsplit(|byte| *byte == b'/').next().unwrap_or(first);
    match file {
        Some(file) if file.as_bytes() == name => Words::Joined,
        // It can't be told.
        None if first.starts_with(b"/") => Words::Joined,
        _ => Words::Title,
    }
}

#[cfg(test)]
mod tests;
