//! What macOS' structures say, taken from their bytes. Where a field lies is
//! from the system's headers (`sys/sysctl.h`, `sys/proc_info.h`,
//! `sys/resource.h`) and the same on Apple silicon and Intel.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use crate::process::{Id, Process, Status, User, Users};
use crate::sockets::{Families, Kind, Protocol, Socket, TcpState};

/// A structure as the kernel filled it. What lies beyond its end reads as 0.
#[derive(Clone, Copy)]
pub struct Record<'a>(pub &'a [u8]);

impl Record<'_> {
    fn bytes<const N: usize>(self, at: usize) -> [u8; N] {
        let found = self.0.get(at..).and_then(|rest| rest.first_chunk());
        found.copied().unwrap_or([0; N])
    }

    pub fn u8(self, at: usize) -> u8 {
        u8::from_ne_bytes(self.bytes(at))
    }

    pub fn u16(self, at: usize) -> u16 {
        u16::from_ne_bytes(self.bytes(at))
    }

    pub fn u32(self, at: usize) -> u32 {
        u32::from_ne_bytes(self.bytes(at))
    }

    pub fn i32(self, at: usize) -> i32 {
        i32::from_ne_bytes(self.bytes(at))
    }

    pub fn u64(self, at: usize) -> u64 {
        u64::from_ne_bytes(self.bytes(at))
    }

    /// Up to its NUL. `None` when there is nothing.
    pub fn text(self, at: usize, longest: usize) -> Option<String> {
        let rest = self.0.get(at..)?;
        let bytes = &rest[..longest.min(rest.len())];
        let text = bytes.split(|byte| *byte == 0).next().unwrap_or(bytes);
        (!text.is_empty()).then(|| String::from_utf8_lossy(text).into_owned())
    }
}

/// `kinfo_proc`.
pub const PROCESS: usize = 648;

const TRACED: u32 = 0x800;
const TRANSLATED: u32 = 0x2_0000;
const SESSION_LEADER: u32 = 0x2;
/// `SIGHUP`'s place in a set of signals.
const HANG_UP: u32 = 1;

pub fn process(record: Record) -> Option<Process> {
    let pid = u32::try_from(record.i32(40)).ok()?;
    let flags = record.u32(32);
    let terminal = Some(record.i32(572)).filter(|device| *device != -1);
    let short_name = record.text(243, 17).unwrap_or_default();
    Some(Process {
        id: Id::new(pid, record.u64(0) * 1_000_000 + u64::from(record.u32(8))),
        parent: record.u32(560),
        group: record.u32(564),
        terminal: terminal.map(|device| u64::from(device.cast_unsigned())),
        terminal_group: terminal.and_then(|_| u32::try_from(record.i32(576)).ok()),
        users: Users {
            effective: User(record.u32(420)),
            real: User(record.u32(392)),
            saved: User(record.u32(396)),
        },
        status: match record.u8(36) {
            4 => Status::Stopped,
            5 => Status::Zombie,
            _ => Status::Alive,
        },
        translated: flags & TRANSLATED != 0,
        traced: flags & TRACED != 0,
        session_leader: record.u32(612) & SESSION_LEADER != 0,
        ignores_hang_up: record.u32(232) & HANG_UP != 0,
        nice: i8::from_ne_bytes([record.u8(242)]),
        short_name,
    })
}

/// `proc_taskallinfo`: when it started, and what its threads used.
pub const TASK: usize = 232;

pub struct Task {
    pub start: u64,
    /// In the processor's ticks.
    pub cpu: u64,
    pub resident: u64,
    pub threads: u32,
    pub running_threads: u32,
    pub priority: i32,
}

/// When a process started, as its `proc_bsdinfo` has it.
pub fn start(record: Record) -> u64 {
    record.u64(120) * 1_000_000 + record.u64(128)
}

pub fn task(record: Record) -> Task {
    Task {
        start: start(record),
        cpu: record.u64(152).wrapping_add(record.u64(160)),
        resident: record.u64(144),
        threads: record.u32(220),
        running_threads: record.u32(224),
        priority: record.i32(228),
    }
}

/// `rusage_info_v6`. An older system fills only its beginning, without the
/// energy.
pub const RESOURCES: usize = 464;

pub struct Resources {
    pub idle_wakeups: u64,
    pub interrupt_wakeups: u64,
    pub footprint: u64,
    pub disk_read: u64,
    pub disk_written: u64,
    pub energy: u64,
}

pub fn resources(record: Record) -> Resources {
    Resources {
        idle_wakeups: record.u64(32),
        interrupt_wakeups: record.u64(40),
        footprint: record.u64(72),
        disk_read: record.u64(144),
        disk_written: record.u64(152),
        energy: record.u64(336),
    }
}

/// `socket_fdinfo`.
pub const SOCKET: usize = 792;

const UDP: i32 = 17;
const UNIX: i32 = 1;
/// `SO_ACCEPTCONN`: it listens.
const ACCEPTS: u16 = 0x2;

pub fn socket(record: Record, descriptor: i32) -> Socket {
    let (family, protocol) = (record.i32(184), record.i32(180));
    let kind = match record.i32(256) {
        1 if protocol == UDP => Kind::Ip(Protocol::Udp),
        2 => Kind::Ip(Protocol::Tcp),
        3 => Kind::Unix,
        _ if family == UNIX => Kind::Unix,
        _ => Kind::Other,
    };
    let mut socket = Socket {
        descriptor: Some(descriptor),
        handle: record.u64(160),
        waiting: Some(record.u16(194).into()),
        room: Some(record.u16(198).into()),
        ..Socket::new(kind)
    };
    match kind {
        Kind::Ip(protocol) => {
            let served = record.u8(288);
            socket.families = Families { v4: served & 1 != 0, v6: served & 2 != 0 };
            // One made for IPv6 that serves only IPv4, since its other end is
            // one, keeps the addresses as an IPv4 one does.
            let address = |at| match socket.families {
                Families::V4 => IpAddr::V4(Ipv4Addr::from(record.bytes::<4>(at + 12))),
                _ => IpAddr::V6(Ipv6Addr::from(record.bytes::<16>(at))).to_canonical(),
            };
            (socket.local, socket.remote) = (Some(address(312)), Some(address(296)));
            // In the network's order, in the first two bytes of a number.
            let port = |at| u16::from_be_bytes(record.bytes(at));
            (socket.local_port, socket.remote_port) = (port(268), port(264));
            if protocol == Protocol::Tcp {
                socket.state = state(record.i32(344));
            }
        }
        Kind::Unix if record.u16(188) & ACCEPTS != 0 => socket.path = record.text(282, 104),
        _ => {}
    }
    socket
}

fn state(number: i32) -> Option<TcpState> {
    Some(match number {
        0 => TcpState::Closed,
        1 => TcpState::Listen,
        2 => TcpState::SynSent,
        3 => TcpState::SynReceived,
        4 => TcpState::Established,
        5 => TcpState::CloseWait,
        6 => TcpState::FinWait1,
        7 => TcpState::Closing,
        8 => TcpState::LastAck,
        9 => TcpState::FinWait2,
        10 => TcpState::TimeWait,
        _ => return None,
    })
}

/// Where the path of a `proc_vnodepathinfo` lies, its working folder's, and
/// how long the structure is.
pub const FOLDER: (usize, usize) = (152, 2_352);
/// The same of a `vnode_fdinfowithpath`.
pub const FILE: (usize, usize) = (176, 1_200);
pub const LONGEST_PATH: usize = 1_024;
