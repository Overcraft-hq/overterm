//! What Windows' structures say, taken from their bytes. Where a field lies is
//! from the system's headers (`winternl.h`, `iprtrmib.h`) and, for the list of
//! processes, as it has been in every 64-bit Windows. Nothing here asks the
//! system, so that it is tested on every one.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use zeroize::Zeroizing;

use crate::meters::Core;
use crate::process::{Id, User};
use crate::process::{Process, Status, Users};
use crate::sockets::{Families, Kind, Protocol, Socket, TcpState};
use crate::system::bytes::Record;

/// Bytes as the system filled them, and where they were then: a text in them
/// is an address.
#[derive(Clone, Copy)]
pub struct Block<'a> {
    pub bytes: &'a [u8],
    pub base: u64,
}

impl Block<'_> {
    /// `UNICODE_STRING`: a length in bytes, and an address in this block.
    /// Empty when it isn't in it.
    pub fn wide(self, at: usize) -> Zeroizing<Vec<u16>> {
        let length = usize::from(Record(self.bytes).u16(at));
        let from = Record(self.bytes).u64(at + 8).checked_sub(self.base);
        let from = from.and_then(|from| usize::try_from(from).ok());
        let text = from.and_then(|from| self.bytes.get(from..from.checked_add(length)?));
        let units = text.unwrap_or_default().as_chunks::<2>().0;
        Zeroizing::new(units.iter().map(|unit| u16::from_ne_bytes(*unit)).collect())
    }

    /// `TOKEN_USER`: the address of a user's identifier, whose length is in
    /// it.
    pub fn user(self) -> Option<Vec<u8>> {
        let from = usize::try_from(Record(self.bytes).u64(0).checked_sub(self.base)?).ok()?;
        let rest = self.bytes.get(from..)?;
        let parts = usize::from(*rest.get(1)?);
        rest.get(..8 + parts * 4).map(<[u8]>::to_vec)
    }
}

/// Something that a process has open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Held {
    pub number: u32,
    /// Which kind of the system's things it is: a number that changes with the version.
    pub kind: u32,
}

/// `PROCESS_HANDLE_SNAPSHOT_INFORMATION`: their count, and 40 bytes for each.
pub fn handles(bytes: &[u8]) -> Vec<Held> {
    const HEAD: usize = 16;
    const ENTRY: usize = 40;
    let count = usize::try_from(Record(bytes).u64(0)).unwrap_or(0);
    let entries = bytes.get(HEAD..).unwrap_or_default().as_chunks::<ENTRY>().0;
    let held = |it: &[u8; ENTRY]| Held { number: Record(it).u32(0), kind: Record(it).u32(28) };
    entries.iter().take(count).map(held).collect()
}

/// A process as the list has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub id: Id,
    pub parent: u32,
    /// Its file, without the folder.
    pub name: String,
    pub threads: u32,
    pub running_threads: u32,
    /// Every thread is stopped from outside, as Windows does to apps that are
    /// out of sight.
    pub is_suspended: bool,
    pub priority: i32,
    /// In nanoseconds.
    pub cpu: u64,
    /// In bytes: what is in memory and nobody else's, and all in memory.
    pub memory: u64,
    pub resident: u64,
}

impl Entry {
    pub fn process(self, user: User) -> Process {
        let status = match self {
            // Ended, and somebody holds on to it still. What the system
            // itself runs beside its kernel has none either.
            Self { threads: 0, parent, .. } if parent != SYSTEM => Status::Zombie,
            Self { is_suspended: true, .. } => Status::Stopped,
            _ => Status::Alive,
        };
        process(self.id, self.parent, user, status, self.name)
    }
}

/// The kernel's own.
const SYSTEM: u32 = 4;

pub fn process(id: Id, parent: u32, user: User, status: Status, short_name: String) -> Process {
    Process {
        id,
        parent,
        // Windows has none of these.
        group: id.pid,
        terminal: None,
        terminal_group: None,
        users: Users { effective: user, real: user, saved: user },
        status,
        translated: false,
        traced: false,
        session_leader: false,
        ignores_hang_up: false,
        nice: 0,
        short_name,
    }
}

/// `SYSTEM_PROCESS_INFORMATION`, each with its threads behind it and the way
/// to the next.
pub fn processes(block: Block) -> Vec<Entry> {
    const HEAD: usize = 0x100;
    const THREAD: usize = 0x50;
    const RUNS: u32 = 2;
    const WAITS: u32 = 5;
    const FOR_BEING_SUSPENDED: u32 = 5;
    let mut all = Vec::new();
    let mut at = 0;
    while let Some(rest) = block.bytes.get(at..).filter(|rest| rest.len() >= HEAD) {
        let record = Record(rest);
        let threads = record.u32(0x04);
        let states = rest[HEAD..].as_chunks::<THREAD>().0.iter().take(threads as usize);
        let states = states.map(|thread| (Record(thread).u32(0x44), Record(thread).u32(0x48)));
        let states: Vec<(u32, u32)> = states.collect();
        let pid = record.u64(0x50) as u32;
        // Number 0 is the time that nobody used.
        if pid != 0 {
            all.push(Entry {
                id: Id::new(pid, microseconds(record.u64(0x20))),
                parent: record.u64(0x58) as u32,
                name: String::from_utf16_lossy(&block.wide(at + 0x38)),
                threads,
                running_threads: states.iter().filter(|state| state.0 == RUNS).count() as u32,
                is_suspended: !states.is_empty()
                    && states.iter().all(|state| *state == (WAITS, FOR_BEING_SUSPENDED)),
                priority: record.i32(0x48),
                cpu: record.u64(0x28).saturating_add(record.u64(0x30)).saturating_mul(100),
                memory: record.u64(0x08),
                resident: record.u64(0x90),
            });
        }
        match record.u32(0) as usize {
            0 => break,
            next => at += next,
        }
    }
    all
}

/// From tenths of a microsecond since 1601 to microseconds since 1970.
pub fn microseconds(time: u64) -> u64 {
    const BETWEEN: u64 = 11_644_473_600_000_000;
    (time / 10).saturating_sub(BETWEEN)
}

/// `SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION`. The system's time has the idle
/// one in it.
pub fn cores(bytes: &[u8]) -> Vec<Core> {
    let core = |bytes: &[u8; 48]| {
        let [idle, system, programs] = [0, 8, 16].map(|at| Record(bytes).u64(at));
        let all = system.saturating_add(programs);
        Core { busy: all.saturating_sub(idle), all }
    };
    bytes.as_chunks().0.iter().map(core).collect()
}

/// `SYSTEM_PAGEFILE_INFORMATION`: pages in use, and of how many.
pub fn page_files(bytes: &[u8]) -> (u64, u64) {
    let (mut used, mut all) = (0, 0);
    let mut at = 0;
    while let Some(rest) = bytes.get(at..).filter(|rest| rest.len() >= 32) {
        all += u64::from(Record(rest).u32(4));
        used += u64::from(Record(rest).u32(8));
        match Record(rest).u32(0) as usize {
            0 => break,
            next => at += next,
        }
    }
    (used, all)
}

/// Which table it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Table {
    pub protocol: Protocol,
    pub is_v6: bool,
}

impl Table {
    pub const ALL: [Self; 4] = [
        Self { protocol: Protocol::Tcp, is_v6: false },
        Self { protocol: Protocol::Tcp, is_v6: true },
        Self { protocol: Protocol::Udp, is_v6: false },
        Self { protocol: Protocol::Udp, is_v6: true },
    ];

    /// `MIB_TCPTABLE_OWNER_PID` and the three like it: a count, and that many
    /// rows, each socket with its process.
    pub fn read(self, bytes: &[u8]) -> Vec<(u32, Socket)> {
        let count = Record(bytes).u32(0) as usize;
        let length = match (self.protocol, self.is_v6) {
            (Protocol::Tcp, false) => 24,
            (Protocol::Tcp, true) => 56,
            (Protocol::Udp, false) => 12,
            (Protocol::Udp, true) => 28,
        };
        let rows = bytes.get(4..).unwrap_or_default().chunks_exact(length).take(count);
        rows.map(|row| self.row(Record(row))).collect()
    }

    fn row(self, row: Record) -> (u32, Socket) {
        let v4 = |at| IpAddr::V4(Ipv4Addr::from(row.bytes::<4>(at)));
        let v6 = |at| IpAddr::V6(Ipv6Addr::from(row.bytes::<16>(at)));
        // As they are on the wire, in the first two of four bytes.
        let port = |at| u16::from_be_bytes(row.bytes::<2>(at));
        let ((local, local_port), far, pid) = match (self.protocol, self.is_v6) {
            (Protocol::Tcp, false) => {
                ((v4(4), port(8)), Some((v4(12), port(16), row.u32(0))), row.u32(20))
            }
            (Protocol::Tcp, true) => {
                ((v6(0), port(20)), Some((v6(24), port(44), row.u32(48))), row.u32(52))
            }
            (Protocol::Udp, false) => ((v4(0), port(4)), None, row.u32(8)),
            (Protocol::Udp, true) => ((v6(0), port(20)), None, row.u32(24)),
        };
        let state = far.and_then(|(.., state)| tcp_state(state));
        // One that listens has something there that means nothing.
        let far = far.filter(|(_, port, _)| *port != 0 && state != Some(TcpState::Listen));
        let socket = Socket {
            families: if self.is_v6 { Families::V6 } else { Families::V4 },
            local: Some(local.to_canonical()),
            local_port,
            remote: far.map(|(address, ..)| address.to_canonical()),
            remote_port: far.map_or(0, |(_, port, _)| port),
            state,
            ..Socket::new(Kind::Ip(self.protocol))
        };
        (pid, socket)
    }
}

fn tcp_state(state: u32) -> Option<TcpState> {
    Some(match state {
        1 | 12 => TcpState::Closed,
        2 => TcpState::Listen,
        3 => TcpState::SynSent,
        4 => TcpState::SynReceived,
        5 => TcpState::Established,
        6 => TcpState::FinWait1,
        7 => TcpState::FinWait2,
        8 => TcpState::CloseWait,
        9 => TcpState::Closing,
        10 => TcpState::LastAck,
        11 => TcpState::TimeWait,
        _ => return None,
    })
}

/// A command line is one text here, and each program cuts it into words by
/// itself: nearly all as Microsoft's own C library does, which this is.
pub fn words(line: &[u16]) -> Vec<String> {
    const QUOTE: u16 = b'"' as u16;
    const BACKSLASH: u16 = b'\\' as u16;
    let is_space = |unit: &u16| [u16::from(b' '), u16::from(b'\t')].contains(unit);
    let mut words = Vec::new();
    // The program: nothing in it stands for something else.
    let (first, mut rest) = match line.strip_prefix(&[QUOTE]) {
        Some(line) => {
            let end = line.iter().position(|unit| *unit == QUOTE).unwrap_or(line.len());
            (&line[..end], line.get(end + 1..).unwrap_or_default())
        }
        None => line.split_at(line.iter().position(is_space).unwrap_or(line.len())),
    };
    if !line.is_empty() {
        words.push(String::from_utf16_lossy(first));
    }
    // As long as it can be: one that grows leaves a copy behind.
    let mut word = Zeroizing::new(Vec::with_capacity(rest.len()));
    loop {
        rest = &rest[rest.iter().position(|unit| !is_space(unit)).unwrap_or(rest.len())..];
        if rest.is_empty() {
            return words;
        }
        let mut is_quoted = false;
        while let Some(unit) = rest.first().copied() {
            if is_space(&unit) && !is_quoted {
                break;
            }
            let backslashes = rest.iter().take_while(|unit| **unit == BACKSLASH).count();
            if rest.get(backslashes) == Some(&QUOTE) {
                // Before a quote two are one, and one left over takes the
                // quote's meaning away.
                word.extend(std::iter::repeat_n(BACKSLASH, backslashes / 2));
                rest = &rest[backslashes + 1..];
                if backslashes % 2 == 1 {
                    word.push(QUOTE);
                } else if is_quoted && rest.first() == Some(&QUOTE) {
                    word.push(QUOTE);
                    rest = &rest[1..];
                } else {
                    is_quoted = !is_quoted;
                }
            } else {
                let taken = backslashes.max(1);
                word.extend_from_slice(&rest[..taken]);
                rest = &rest[taken..];
            }
        }
        words.push(String::from_utf16_lossy(&word));
        word.clear();
    }
}

#[cfg(test)]
mod tests;
