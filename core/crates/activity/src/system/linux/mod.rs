//! Linux: `/proc` alone, and no program started.
//!
//! A process's folder there is opened once and everything read below it: the
//! folder is that process's as long as it is open, whoever gets its number
//! later.

#[cfg(target_os = "linux")]
mod control;
#[cfg(target_os = "linux")]
mod sockets;
#[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "tested on every system"))]
mod text;

#[cfg(target_os = "linux")]
pub use self::here::Linux;

#[cfg(target_os = "linux")]
mod here {
    use std::fs::{self, File};
    use std::io::Read;
    use std::os::fd::OwnedFd;
    use std::path::Path;
    use std::time::Duration;

    use jiff::Timestamp;
    use rustix::fs::{AtFlags, Mode, OFlags};
    use rustix::io::Errno;
    use rustix::time::ClockId;
    use zeroize::Zeroizing;

    use super::sockets::{Links, Reader, Tables};
    use super::text::{self, About, Computer, Stat, Words};
    use crate::command::{LONGEST, RawArguments};
    use crate::meters::Counters;
    use crate::origin::Markers;
    use crate::process::{Id, Os, Process, User};
    use crate::snapshot::{Constants, Now};
    use crate::sockets::{Protocol, SocketReader};
    use crate::system::{Arguments, Holds, Identity, Listed, Open, System, Wants};
    use crate::terraform::selects;
    use crate::usage::Usage;

    /// No file of a few lines has more, and hardly any as much as the second.
    const SMALL: usize = 64 * 1024;
    const FEW: usize = 4 * 1024;
    /// What a process may be given at its start, at most.
    const ENVIRONMENT: usize = 6 * 1024 * 1024;

    pub struct Linux {
        pub(super) user: User,
        /// How many there are to a second.
        ticks: u64,
        page: u64,
    }

    /// A process's folder in `/proc`, which is nobody else's later.
    pub struct Folder(OwnedFd);

    impl Folder {
        pub fn open(pid: u32) -> Option<Self> {
            let flags = OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC;
            rustix::fs::open(format!("/proc/{pid}"), flags, Mode::empty()).ok().map(Self)
        }

        fn file(&self, name: &str) -> Result<File, Errno> {
            let flags = OFlags::RDONLY | OFlags::CLOEXEC;
            rustix::fs::openat(&self.0, name, flags, Mode::empty()).map(File::from)
        }

        /// A file of a few lines, which the system writes as one: a read that
        /// fills less than it could has it all. Three calls a file and not
        /// eight, some thousands of times a reading.
        pub fn read(&self, name: &str) -> Option<Vec<u8>> {
            let file = self.file(name).ok()?;
            let mut found = Vec::with_capacity(FEW);
            loop {
                match rustix::io::read(&file, rustix::buffer::spare_capacity(&mut found)) {
                    Ok(0) => break,
                    Ok(_) if found.len() < found.capacity() || found.len() >= SMALL => break,
                    Ok(_) => found.reserve(found.capacity()),
                    Err(Errno::INTR) => {}
                    Err(_) => return None,
                }
            }
            Some(found)
        }

        /// What may hold a secret: read into one place that is wiped, and not
        /// more than `most` of it. With whether there was more.
        fn read_secret(&self, name: &str, most: usize) -> Option<(Zeroizing<Vec<u8>>, bool)> {
            for room in [SMALL, most].into_iter().filter(|room| *room <= most) {
                let mut file = self.file(name).ok()?;
                // As long as it will be: one that grows leaves a copy behind.
                let mut found = Zeroizing::new(vec![0; room]);
                let mut filled = 0;
                while filled < room {
                    match file.read(&mut found[filled..]) {
                        Ok(0) => break,
                        Ok(more) => filled += more,
                        Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                        Err(_) => return None,
                    }
                }
                let is_longer = filled == room;
                if !is_longer || room == most {
                    found.truncate(filled);
                    return Some((found, is_longer));
                }
            }
            None
        }

        pub fn link(&self, name: &str) -> Option<Vec<u8>> {
            let link = rustix::fs::readlinkat(&self.0, name, Vec::with_capacity(256)).ok()?;
            Some(link.into_bytes())
        }

        /// Whom the process belongs to.
        fn owner(&self) -> Option<User> {
            rustix::fs::statat(&self.0, "", AtFlags::EMPTY_PATH)
                .ok()
                .map(|found| User(found.st_uid))
        }

        pub fn stat(&self) -> Option<Stat> {
            Stat::read(&self.read("stat")?)
        }

        /// The numbers of what it has open, in order.
        pub fn descriptors(&self) -> Option<Vec<i32>> {
            let mut all = self.numbers("fd")?;
            all.sort_unstable();
            Some(all)
        }

        pub fn threads(&self) -> Vec<u32> {
            self.numbers("task").unwrap_or_default()
        }

        fn numbers<T: std::str::FromStr>(&self, name: &str) -> Option<Vec<T>> {
            let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
            let folder = rustix::fs::openat(&self.0, name, flags, Mode::empty()).ok()?;
            let entries = rustix::fs::Dir::new(folder).ok()?.map_while(Result::ok);
            Some(
                entries.filter_map(|entry| entry.file_name().to_str().ok()?.parse().ok()).collect(),
            )
        }

        pub fn descriptor(&self, number: i32) -> Option<Vec<u8>> {
            self.link(&format!("fd/{number}"))
        }
    }

    pub fn whole(path: &str, most: u64) -> Option<String> {
        let mut found = Vec::new();
        File::open(path).ok()?.take(most).read_to_end(&mut found).ok()?;
        Some(String::from_utf8_lossy(&found).into_owned())
    }

    fn small(path: &str) -> Option<String> {
        whole(path, SMALL as u64)
    }

    fn clock(clock: ClockId) -> u64 {
        let time = rustix::time::clock_gettime(clock);
        time.tv_sec.cast_unsigned() * 1_000_000_000 + time.tv_nsec.cast_unsigned()
    }

    impl Linux {
        pub fn new() -> Self {
            Self {
                user: User(rustix::process::geteuid().as_raw()),
                ticks: rustix::param::clock_ticks_per_second(),
                page: rustix::param::page_size() as u64,
            }
        }

        /// Its folder, if it is this process's.
        pub(super) fn of(&self, id: Id) -> Option<Folder> {
            let folder = Folder::open(id.pid)?;
            (folder.stat()?.id(self.ticks) == id).then_some(folder)
        }

        fn read(&self, pid: u32) -> Option<Process> {
            let folder = Folder::open(pid)?;
            let owner = folder.owner()?;
            let stat = folder.stat()?;
            let is_own = owner == self.user;
            let about = is_own.then(|| About::read(&folder.read("status")?)).flatten();
            Some(stat.process(self.ticks, owner, about))
        }

        fn measure(&self, folder: &Folder, stat: &Stat) -> Option<Usage> {
            let (resident, shared) = text::memory(&folder.read("statm")?)?;
            Some(Usage {
                time: clock(ClockId::Monotonic),
                cpu: text::microseconds(stat.cpu, self.ticks).saturating_mul(1_000),
                memory: resident.saturating_sub(shared) * self.page,
                resident: resident * self.page,
                threads: stat.threads,
                priority: Some(stat.priority),
                ..Usage::default()
            })
        }
    }

    impl System for Linux {
        fn os(&self) -> Os {
            Os::Linux
        }

        fn user(&self) -> User {
            self.user
        }

        fn now(&self) -> Now {
            // Since the computer started, and on while it sleeps: what a
            // process's start is counted in.
            let continuous = clock(ClockId::Boottime);
            Now {
                clock: continuous / 1_000,
                uptime: clock(ClockId::Monotonic),
                continuous,
                wall: Timestamp::now(),
            }
        }

        fn processes(&self) -> Option<Vec<Listed>> {
            let listed = fs::read_dir("/proc").ok()?.map_while(Result::ok).filter_map(|entry| {
                // One that ends meanwhile isn't there.
                let process = self.read(entry.file_name().to_str()?.parse().ok()?)?;
                Some(Listed { process, usage: None })
            });
            Some(listed.collect::<Vec<_>>()).filter(|listed| !listed.is_empty())
        }

        fn process(&self, pid: u32) -> Option<Process> {
            // A thread's number has a folder too, which the list leaves out.
            self.read(pid).filter(|process| process.pid() == pid)
        }

        fn usage(&self, id: Id, _: Option<&Usage>) -> Option<Usage> {
            let folder = Folder::open(id.pid)?;
            let stat = folder.stat().filter(|stat| stat.id(self.ticks) == id)?;
            let mut usage = self.measure(&folder, &stat)?;
            // Of another user's process nobody else may read it.
            if let Some(disk) = folder.read("io").and_then(|io| text::transfer(&io)) {
                usage.disk_read = Some(disk.into);
                usage.disk_written = Some(disk.out);
            }
            Some(usage)
        }

        fn identity(&self, id: Id) -> Identity {
            let Some(folder) = self.of(id) else { return Identity::default() };
            // The name is cut after fifteen letters, and what the main thread
            // calls itself: Node's is `MainThread`.
            let path = folder.link("exe").and_then(|link| text::path(&link));
            let name = path.is_none().then(|| folder.stat().map(|stat| stat.name)).flatten();
            Identity { name, path, signing: None }
        }

        fn arguments(&self, id: Id, wants: Wants) -> Arguments {
            let Some(folder) = self.of(id) else { return Arguments::default() };
            let command = || {
                let (words, is_cut) = folder.read_secret("cmdline", LONGEST)?;
                let path = folder.link("exe").and_then(|link| text::path(&link));
                let file = path.as_deref().map(crate::text::file_name);
                Some(match text::words(&words, file) {
                    Words::Plain => RawArguments::split(&words, is_cut),
                    Words::Title => RawArguments::split(&words, is_cut).title(true),
                    Words::Joined => {
                        let text = String::from_utf8_lossy(&words);
                        let text = Zeroizing::new(text.trim_end_matches('\0').to_owned());
                        let words = text.split_ascii_whitespace().map(str::to_owned);
                        RawArguments::new(words.collect()).cut(is_cut)
                    }
                })
            };
            let environment = || {
                let (all, is_cut) = folder.read_secret("environ", ENVIRONMENT)?;
                let whole = if is_cut {
                    all.iter().rposition(|byte| *byte == 0).unwrap_or(0)
                } else {
                    all.len()
                };
                Some((all, whole, is_cut))
            };
            let markers = || {
                let (all, whole, _) = environment()?;
                Some(Markers::read(&all[..whole]))
            };
            // Of a part nobody can say that it isn't in the rest.
            let terraform = || {
                let (all, whole, is_cut) = environment()?;
                selects(&all[..whole]).filter(|_| !is_cut)
            };
            Arguments {
                command: wants.command.then(command).flatten(),
                markers: wants.markers.then(markers).flatten(),
                terraform: wants.terraform.then(terraform).flatten(),
            }
        }

        fn folder(&self, id: Id) -> Option<String> {
            text::path(&self.of(id)?.link("cwd")?)
        }

        fn open(&self, id: Id, ends: bool) -> Option<Vec<Open>> {
            let folder = self.of(id)?;
            let all = folder.descriptors()?;
            let tables = if ends { Tables::read() } else { Tables::default() };
            let mut left = crate::open::OpenFiles::MOST;
            let open = |number| {
                // It lists the first thousand. What comes after is counted.
                let link = (left > 0).then(|| folder.descriptor(number)).flatten();
                left = left.saturating_sub(1);
                let holds = match link {
                    None => Holds::Other("unknown".to_owned()),
                    Some(link) if link.starts_with(b"/") => Holds::File,
                    Some(link) => match text::socket_number(&link) {
                        Some(socket) => Holds::Socket(tables.socket(socket, number).map(Box::new)),
                        None => Holds::Other(text::kind(&link)),
                    },
                };
                Open { number, holds }
            };
            Some(all.into_iter().map(open).collect())
        }

        fn open_path(&self, id: Id, number: i32) -> Option<String> {
            text::path(&self.of(id)?.descriptor(number)?)
        }

        fn sockets(&self) -> Box<dyn SocketReader> {
            Box::new(Reader::new(Links(Self { ..*self })))
        }

        fn is_taken(&self, port: u16, protocol: Protocol) -> Option<bool> {
            Tables::of(protocol).map(|tables| tables.has_listener(protocol, port))
        }

        fn counters(&self) -> Option<Counters> {
            let computer = Computer {
                stat: whole("/proc/stat", 4 << 20)?,
                memory: small("/proc/meminfo")?,
                load: small("/proc/loadavg").unwrap_or_default(),
                network: whole("/proc/net/dev", 1 << 20).unwrap_or_default(),
                disks: whole("/proc/diskstats", 1 << 20).unwrap_or_default(),
            };
            // A part of a disk has no folder there.
            let is_disk =
                |name: &str| text::is_disk(name) && Path::new("/sys/block").join(name).exists();
            let up = Some(Duration::from_nanos(clock(ClockId::Boottime)));
            Some(Counters { up, ..computer.counters(is_disk)? })
        }

        fn terminal_name(&self, terminal: u64) -> Option<String> {
            text::terminal_name(terminal)
        }

        fn user_name(&self, user: User) -> Option<String> {
            // Not by the C library, which may ask a server for one it doesn't
            // find: that would hold up every reading.
            text::user_name(&whole("/etc/passwd", 1 << 20)?, user)
        }

        fn constants(&self) -> Constants {
            let ports = small("/proc/sys/net/ipv4/ip_local_port_range");
            let first = ports.and_then(|ports| ports.split_whitespace().next()?.parse().ok());
            let most = rustix::process::getrlimit(rustix::process::Resource::Nproc).current;
            let boot = small("/proc/sys/kernel/random/boot_id");
            let default = Constants::default();
            Constants {
                first_ephemeral_port: first.unwrap_or(default.first_ephemeral_port),
                processes: most.and_then(|most| u32::try_from(most).ok()),
                boot: boot.map(|boot| boot.trim().into()).or(default.boot),
            }
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests;
