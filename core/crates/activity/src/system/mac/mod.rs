//! macOS: `sysctl` for the list of processes and their arguments, `libproc`
//! for what each uses and has open, Mach and IOKit for the computer.

mod arguments;
mod calls;
mod control;
mod counters;
mod iokit;
pub(crate) mod launchd;
mod port;
mod record;

use std::collections::HashMap;
use std::io;

use jiff::Timestamp;
use libc::c_int;
use zeroize::Zeroizing;

use super::bytes::Record;
use super::{Arguments, Holds, Identity, Listed, Open, System, Wants};
use crate::meters::{Counters, SleepHold};
use crate::process::{Id, Os, Process, Signing, User};
use crate::snapshot::{Constants, Now};
use crate::sockets::{Descriptors, Protocol, Scan, Socket, SocketReader};
use crate::usage::Usage;

/// Of `proc_pidfdinfo`.
const FILE_PATH: c_int = 2;
const SOCKET_ENDS: c_int = 3;
/// Kinds of descriptors.
const A_FILE: u32 = 1;
const A_SOCKET: u32 = 2;

pub fn running_apps() -> HashMap<u32, String> {
    let running = objc2_app_kit::NSWorkspace::sharedWorkspace().runningApplications();
    let bundle = |app: &objc2_app_kit::NSRunningApplication| {
        // One that ended as it was asked has -1.
        let pid = u32::try_from(app.processIdentifier()).ok()?;
        Some((pid, app.bundleURL()?.path()?.to_string()))
    };
    running.iter().filter_map(|app| bundle(&app)).collect()
}

pub struct Mac {
    user: User,
}

impl Mac {
    pub fn new() -> Self {
        Self { user: User(calls::user()) }
    }
}

impl System for Mac {
    fn os(&self) -> Os {
        Os::Mac
    }

    fn user(&self) -> User {
        self.user
    }

    fn now(&self) -> Now {
        let wall = Timestamp::now();
        Now {
            clock: u64::try_from(wall.as_microsecond()).unwrap_or(0),
            uptime: calls::clock(libc::CLOCK_UPTIME_RAW),
            continuous: calls::clock(libc::CLOCK_MONOTONIC_RAW),
            wall,
        }
    }

    fn processes(&self) -> Option<Vec<Listed>> {
        let name = [libc::CTL_KERN, libc::KERN_PROC, libc::KERN_PROC_ALL];
        // More may start between the two calls: with a tenth more room, and
        // again when that isn't enough.
        for _ in 0..4 {
            let needed = calls::sysctl(&name, None).ok()?;
            let mut found = vec![0; needed + needed / 10 + record::PROCESS];
            match calls::sysctl(&name, Some(&mut found)) {
                Ok(filled) => {
                    let all = found.get(..filled)?.as_chunks::<{ record::PROCESS }>().0;
                    let listed = |bytes: &[u8; record::PROCESS]| {
                        let process = record::process(Record(bytes))?;
                        Some(Listed { process, usage: None })
                    };
                    return Some(all.iter().filter_map(listed).collect());
                }
                Err(error) if error.raw_os_error() == Some(libc::ENOMEM) => {}
                Err(_) => return None,
            }
        }
        None
    }

    fn process(&self, pid: u32) -> Option<Process> {
        let number = c_int::try_from(pid).ok()?;
        let name = [libc::CTL_KERN, libc::KERN_PROC, libc::KERN_PROC_PID, number];
        let mut found = [0; record::PROCESS];
        // Of a number that nobody has it says nothing, and that it did well.
        let filled = calls::sysctl(&name, Some(&mut found)).ok()?;
        let process = (filled == found.len()).then(|| record::process(Record(&found)))??;
        (process.pid() == pid).then_some(process)
    }

    fn usage(&self, id: Id, _: Option<&Usage>) -> Option<Usage> {
        let found = calls::structure::<{ record::TASK }>(id.pid, libc::PROC_PIDTASKALLINFO)?;
        let time = calls::clock(libc::CLOCK_UPTIME_RAW);
        let task = record::task(Record(&found));
        if task.start != id.start {
            return None;
        }
        const WITH_ENERGY: c_int = 6;
        const WITHOUT: c_int = 4;
        let (found, has_energy) =
            match calls::resources::<{ record::RESOURCES }>(id.pid, WITH_ENERGY) {
                Ok(found) => (found, true),
                Err(error) if error.kind() == io::ErrorKind::InvalidInput => {
                    (calls::resources(id.pid, WITHOUT).ok()?, false)
                }
                Err(_) => return None,
            };
        let resources = record::resources(Record(&found));
        Some(Usage {
            time,
            cpu: calls::nanoseconds(task.cpu),
            memory: resources.footprint,
            resident: task.resident,
            threads: task.threads,
            running_threads: Some(task.running_threads),
            priority: Some(task.priority),
            energy: has_energy.then_some(resources.energy),
            idle_wakeups: Some(resources.idle_wakeups),
            interrupt_wakeups: Some(resources.interrupt_wakeups),
            disk_read: Some(resources.disk_read),
            disk_written: Some(resources.disk_written),
        })
    }

    fn identity(&self, id: Id) -> Identity {
        const RESTRICTED: u32 = 0x800;
        const APPLES: u32 = 0x400_0000;
        let signing =
            |flags| Signing { system: flags & APPLES != 0, restricted: flags & RESTRICTED != 0 };
        let identity = Identity {
            name: calls::name(id.pid),
            path: calls::path(id.pid),
            signing: calls::signature(id.pid).map(signing),
        };
        self.of(id, identity).unwrap_or_default()
    }

    fn arguments(&self, id: Id, wants: Wants) -> Arguments {
        let read = || {
            let pid = c_int::try_from(id.pid).ok()?;
            let name = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid];
            let most = calls::number(c"kern.argmax").map_or(1 << 20, |most| most as usize);
            let first = (calls::sysctl(&name, None).ok()? + SLACK).min(most);
            // One that is too small is filled with the end of it, and nothing
            // says so. So one that comes back full isn't believed.
            for room in [first, most] {
                let mut region = Zeroizing::new(vec![0; room]);
                let filled = calls::sysctl(&name, Some(&mut region)).ok()?;
                if filled < room {
                    return arguments::read(&region[..filled], wants);
                }
            }
            None
        };
        read().and_then(|read| self.of(id, read)).unwrap_or_default()
    }

    fn folder(&self, id: Id) -> Option<String> {
        const LENGTH: usize = record::FOLDER.1;
        let found = calls::structure::<LENGTH>(id.pid, libc::PROC_PIDVNODEPATHINFO)?;
        self.of(id, Record(&found).text(record::FOLDER.0, record::LONGEST_PATH)?)
    }

    fn open(&self, id: Id, ends: bool) -> Option<Vec<Open>> {
        let mut all = calls::descriptors(id.pid)?;
        all.sort_unstable();
        let mut left = crate::open::OpenFiles::MOST;
        let open = |(number, kind)| {
            let holds = match kind {
                A_FILE => Holds::File,
                A_SOCKET => {
                    let is_read = ends && left > 0;
                    left = left.saturating_sub(1);
                    let socket = is_read.then(|| Files.socket(id.pid, number)).flatten();
                    Holds::Socket(socket.map(Box::new))
                }
                kind => Holds::Other(kind_name(kind)),
            };
            Open { number, holds }
        };
        self.of(id, all.into_iter().map(open).collect())
    }

    fn open_path(&self, id: Id, number: i32) -> Option<String> {
        const LENGTH: usize = record::FILE.1;
        let found = calls::descriptor::<LENGTH>(id.pid, number, FILE_PATH)?;
        self.of(id, Record(&found).text(record::FILE.0, record::LONGEST_PATH)?)
    }

    fn sockets(&self) -> Box<dyn SocketReader> {
        Box::new(Scan::new(Files))
    }

    fn is_taken(&self, port: u16, protocol: Protocol) -> Option<bool> {
        Some(port::is_taken(port, protocol))
    }

    fn counters(&self) -> Option<Counters> {
        counters::read()
    }

    fn responsible(&self, id: Id) -> Option<u32> {
        self.of(id, calls::responsible(id.pid)?)
    }

    fn awake(&self) -> Option<HashMap<u32, SleepHold>> {
        iokit::awake()
    }

    fn terminal_name(&self, terminal: u64) -> Option<String> {
        calls::device_name(u32::try_from(terminal).ok()?.cast_signed())
    }

    fn user_name(&self, user: User) -> Option<String> {
        calls::user_name(user.0)
    }

    fn constants(&self) -> Constants {
        let first = calls::number(c"net.inet.ip.portrange.first");
        let first = first.and_then(|first| u16::try_from(first).ok()).filter(|first| *first > 0);
        let default = Constants::default();
        Constants {
            first_ephemeral_port: first.unwrap_or(default.first_ephemeral_port),
            processes: calls::number(c"kern.maxprocperuid"),
            ..default
        }
    }
}

/// What a process's arguments may grow between asking how long they are and
/// reading them.
const SLACK: usize = 4_096;

impl Mac {
    /// `found`, if what was read by number just now was read of this process.
    fn of<T>(&self, id: Id, found: T) -> Option<T> {
        self.process(id.pid).filter(|process| process.id == id).map(|_| found)
    }
}

fn kind_name(kind: u32) -> String {
    match kind {
        3 => "shared memory".to_owned(),
        4 => "semaphore".to_owned(),
        5 => "kqueue".to_owned(),
        6 => "pipe".to_owned(),
        7 => "file system events".to_owned(),
        9 => "network policy".to_owned(),
        10 => "channel".to_owned(),
        11 => "nexus".to_owned(),
        other => format!("kind {other}"),
    }
}

struct Files;

impl Descriptors for Files {
    fn list(&self, id: Id) -> Option<(usize, Vec<i32>)> {
        // What it says of itself is a quarter of the price of the whole.
        const LENGTH: usize = 136;
        let itself = calls::structure::<LENGTH>(id.pid, libc::PROC_PIDTBSDINFO)?;
        if record::start(Record(&itself)) != id.start {
            return None;
        }
        let all = calls::descriptors(id.pid)?;
        let sockets = all.iter().filter(|(_, kind)| *kind == A_SOCKET);
        Some((all.len(), sockets.map(|(number, _)| *number).collect()))
    }

    fn socket(&self, pid: u32, descriptor: i32) -> Option<Socket> {
        let found = calls::descriptor::<{ record::SOCKET }>(pid, descriptor, SOCKET_ENDS)?;
        Some(record::socket(Record(&found), descriptor))
    }
}

#[cfg(test)]
mod tests;
