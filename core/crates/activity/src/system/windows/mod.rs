//! Windows: one call for all processes with their times, a command line by a
//! call of its own, sockets by the system's tables.
//!
//! What a process belongs to is known by the marks in its environment, as on
//! the other systems, and here nothing else would do: Git's shells start each
//! program outside of the terminal's job and through a process that is gone
//! by then. There is no call for an environment, so it is read where it lies
//! in the process's memory: of this user's processes alone, once each, and
//! nothing is kept of it but the marks. Git's own programs (`sleep`, `ssh`,
//! a script's `sh`) don't have them there when another of Git's started them:
//! who did isn't known then, and is said not to be.

#[cfg(windows)]
#[allow(unsafe_code, reason = "Windows' calls")]
mod calls;
#[cfg(windows)]
mod control;
#[cfg(windows)]
mod files;
#[cfg_attr(not(windows), allow(dead_code, reason = "tested on every system"))]
mod record;

#[cfg(windows)]
pub use self::here::Windows;

#[cfg(windows)]
mod here {
    use std::collections::{HashMap, HashSet};
    use std::sync::{Arc, Mutex, PoisonError};
    use std::time::Duration;

    use jiff::Timestamp;

    use super::calls::{self, Handle, Rights};
    use super::files;
    use super::record::{self, Entry, Table};
    use crate::command::RawArguments;
    use crate::meters::{Counters, Transfer};
    use crate::origin::Markers;
    use crate::process::{Id, Os, Process, Status, User};
    use crate::snapshot::Now;
    use crate::sockets::{Foreign, Protocol, Socket, SocketReader, Sockets};
    use crate::system::{Arguments, Identity, Listed, Open, System, Wants};
    use crate::terraform::selects_wide;
    use crate::text::file_name;
    use crate::usage::Usage;

    pub struct Windows {
        /// This user's identifier.
        own: Option<Vec<u8>>,
        /// Whose each process is: that never changes.
        users: Mutex<HashMap<Id, User>>,
    }

    impl Windows {
        pub fn new() -> Self {
            Self { own: calls::own_user(), users: Mutex::default() }
        }

        /// It, if it is this process.
        pub(super) fn of(id: Id, rights: Rights) -> Option<Handle> {
            calls::open(id.pid, rights).ok().filter(|handle| started(handle) == Some(id.start))
        }

        /// One that can't be asked is somebody else's: another user's, or one
        /// that runs as administrator. Neither may be ended from here.
        fn user_of(&self, id: Id, handle: Option<&Handle>) -> User {
            let mut users = self.users.lock().unwrap_or_else(PoisonError::into_inner);
            *users.entry(id).or_insert_with(|| {
                let opened = match handle {
                    Some(_) => None,
                    None => Self::of(id, Rights::Ask),
                };
                let user = handle.or(opened.as_ref()).and_then(calls::user);
                if user.is_some() && user == self.own { User::ME } else { User::OTHER }
            })
        }

        fn list() -> Option<Vec<Entry>> {
            let found = calls::system(calls::PROCESSES).ok()?;
            Some(record::processes(found.block())).filter(|all| !all.is_empty())
        }
    }

    fn started(handle: &Handle) -> Option<u64> {
        calls::started(handle).map(record::microseconds)
    }

    impl System for Windows {
        fn os(&self) -> Os {
            Os::Windows
        }

        fn user(&self) -> User {
            User::ME
        }

        fn now(&self) -> Now {
            let wall = Timestamp::now();
            Now {
                clock: u64::try_from(wall.as_microsecond()).unwrap_or(0),
                uptime: calls::awake(),
                continuous: calls::since_start(),
                wall,
            }
        }

        fn processes(&self) -> Option<Vec<Listed>> {
            let entries = Self::list()?;
            let time = calls::awake();
            let live: HashSet<Id> = entries.iter().map(|entry| entry.id).collect();
            let mut users = self.users.lock().unwrap_or_else(PoisonError::into_inner);
            users.retain(|id, _| live.contains(id));
            drop(users);
            let listed = |entry: Entry| {
                let usage = Usage {
                    time,
                    cpu: entry.cpu,
                    memory: entry.memory,
                    resident: entry.resident,
                    threads: entry.threads,
                    running_threads: Some(entry.running_threads),
                    priority: Some(entry.priority),
                    // What it reads and writes is counted over files, pipes and
                    // the network alike: not what a disk did.
                    ..Usage::default()
                };
                let user = self.user_of(entry.id, None);
                Listed { process: entry.process(user), usage: Some(usage) }
            };
            Some(entries.into_iter().map(listed).collect())
        }

        fn process(&self, pid: u32) -> Option<Process> {
            let asked = calls::open(pid, Rights::Ask).ok().and_then(|handle| {
                let id = Id::new(pid, started(&handle)?);
                let parent = calls::parent(&handle)?;
                let user = self.user_of(id, Some(&handle));
                let is_ended = calls::has_ended(&handle);
                let status = if is_ended { Status::Zombie } else { Status::Alive };
                let name = calls::path(&handle).map(|path| file_name(&path).to_owned());
                Some(record::process(id, parent, user, status, name?))
            });
            // One that may not be opened is in the list all the same.
            asked.or_else(|| {
                let entry = Self::list()?.into_iter().find(|entry| entry.id.pid == pid)?;
                let user = self.user_of(entry.id, None);
                Some(entry.process(user))
            })
        }

        fn usage(&self, id: Id, listed: Option<&Usage>) -> Option<Usage> {
            if let Some(listed) = listed {
                return Some(*listed);
            }
            let time = calls::awake();
            let entry = Self::list()?.into_iter().find(|entry| entry.id == id)?;
            Some(Usage {
                time,
                cpu: entry.cpu,
                memory: entry.memory,
                resident: entry.resident,
                threads: entry.threads,
                running_threads: Some(entry.running_threads),
                priority: Some(entry.priority),
                ..Usage::default()
            })
        }

        fn identity(&self, id: Id) -> Identity {
            let path = Self::of(id, Rights::Ask).and_then(|handle| calls::path(&handle));
            Identity { name: None, path, signing: None }
        }

        fn arguments(&self, id: Id, wants: Wants) -> Arguments {
            let command = || {
                let line = calls::command_line(&Self::of(id, Rights::Ask)?)?;
                Some(RawArguments::new(record::words(&line)))
            };
            let environment = || calls::environment(&Self::of(id, Rights::Read)?).ok();
            let markers = || Markers::read_wide(&environment()?);
            let terraform = || selects_wide(&environment()?);
            Arguments {
                command: wants.command.then(command).flatten(),
                markers: wants.markers.then(markers).flatten(),
                terraform: wants.terraform.then(terraform).flatten(),
            }
        }

        /// Only the process's own memory says it, of which nothing is read but
        /// the few entries of its environment.
        fn folder(&self, _: Id) -> Option<String> {
            None
        }

        fn tells_folders(&self) -> bool {
            false
        }

        /// The folder that a process works in is one that it has open.
        fn tells_who_is_inside(&self) -> bool {
            true
        }

        fn open(&self, id: Id, _ends: bool) -> Option<Vec<Open>> {
            files::open(&Self::of(id, Rights::Files)?)
        }

        fn open_path(&self, id: Id, number: i32) -> Option<String> {
            let process = Self::of(id, Rights::Files)?;
            calls::place(&calls::held(&process, u32::try_from(number).ok()?)?)
        }

        fn sockets(&self) -> Box<dyn SocketReader> {
            Box::new(Reader::default())
        }

        fn is_taken(&self, port: u16, protocol: Protocol) -> Option<bool> {
            let tables = Table::ALL.into_iter().filter(|table| table.protocol == protocol);
            let read: Vec<Vec<(u32, Socket)>> = tables.filter_map(sockets).collect();
            let is_it = |socket: &Socket| socket.local_port == port && socket.is_listener();
            (!read.is_empty()).then(|| read.iter().flatten().any(|(_, socket)| is_it(socket)))
        }

        fn counters(&self) -> Option<Counters> {
            let memory = calls::memory().ok()?;
            let files = calls::system(calls::PAGE_FILES).ok();
            let files = files.map(|found| record::page_files(found.block().bytes));
            let cores = calls::cores().unwrap_or_default();
            Some(Counters {
                cores: cores.iter().flat_map(|group| record::cores(group.block().bytes)).collect(),
                memory: memory.all,
                app: memory.all.saturating_sub(memory.free),
                cached: memory.cached,
                swap: files.map(|(_, all)| all * memory.page),
                swap_used: files.map(|(used, _)| used * memory.page),
                up: Some(Duration::from_nanos(calls::since_start())),
                low_power: calls::saves_power(),
                network: calls::network().ok().map(|(into, out)| Transfer { into, out }),
                ..Counters::default()
            })
        }

        fn terminal_name(&self, _: u64) -> Option<String> {
            None
        }

        fn user_name(&self, user: User) -> Option<String> {
            if user == User::ME { calls::user_name() } else { Some("another user".to_owned()) }
        }
    }

    fn sockets(table: Table) -> Option<Vec<(u32, Socket)>> {
        Some(table.read(calls::sockets(table).ok()?.block().bytes))
    }

    /// The system's tables say everybody's, each with its process's number.
    #[derive(Default)]
    struct Reader {
        by_process: HashMap<u32, Vec<Socket>>,
        live: HashSet<Id>,
        read: HashSet<u32>,
        failed: bool,
    }

    impl SocketReader for Reader {
        fn begin(&mut self, live: &HashSet<Id>) {
            self.by_process.clear();
            self.read.clear();
            self.live.clone_from(live);
            let mut tables = 0;
            for (pid, socket) in
                Table::ALL.into_iter().filter_map(sockets).inspect(|_| tables += 1).flatten()
            {
                self.by_process.entry(pid).or_default().push(socket);
            }
            self.failed = tables == 0;
        }

        fn read(&mut self, id: Id) -> Option<Sockets> {
            if self.failed || !self.live.contains(&id) {
                return None;
            }
            self.read.insert(id.pid);
            let all = self.by_process.get(&id.pid).cloned().unwrap_or_default();
            Some(Sockets { all, ..Sockets::default() })
        }

        fn others(&mut self) -> Vec<Foreign> {
            let others = self.by_process.iter().filter(|(pid, _)| !self.read.contains(pid));
            let mut found: Vec<Foreign> = others
                .flat_map(|(pid, sockets)| sockets.iter().map(move |socket| (*pid, socket)))
                .filter(|(_, socket)| socket.is_listener())
                .map(|(pid, socket)| Foreign {
                    socket: socket.clone(),
                    pid: Some(pid),
                    name: None,
                    user: None,
                })
                .collect();
            found.sort_by_key(|one| (one.socket.local_port, one.pid));
            found
        }
    }

    /// For [`System`]'s callers on more than one thread.
    const _: fn() = || {
        fn is_shared<T: Send + Sync>() {}
        is_shared::<Arc<Windows>>();
    };
}

#[cfg(all(test, windows))]
mod tests;
