//! What runs now: read once, asked about pure.

#![cfg_attr(target_os = "macos", allow(unsafe_code, reason = "libproc has no safe wrapper"))]

use crate::process::ProcessId;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Entry {
    pub(crate) id: ProcessId,
    pub(crate) parent: u32,
    pub(crate) group: u32,
    /// It has exited, and its parent hasn't collected it.
    pub(crate) zombie: bool,
}

/// Every process this user may ask about, at one moment.
pub(crate) struct Table(Vec<Entry>);

impl Table {
    /// About a millisecond for some hundred processes.
    pub(crate) fn read() -> Self {
        Self(pids().into_iter().filter_map(look).collect())
    }

    /// Everything under `of`, its children and theirs, without zombies. A
    /// process older than its parent isn't its child: the parent's number
    /// belonged to another before.
    pub(crate) fn descendants(&self, of: ProcessId) -> Vec<Entry> {
        let mut found: Vec<Entry> = Vec::new();
        let mut parents = vec![of];
        while let Some(parent) = parents.pop() {
            for entry in &self.0 {
                if entry.parent == parent.pid
                    && entry.id.start >= parent.start
                    && entry.id != of
                    && !found.iter().any(|known| known.id == entry.id)
                {
                    found.push(*entry);
                    parents.push(entry.id);
                }
            }
        }
        found.retain(|entry| !entry.zombie);
        found
    }

    pub(crate) fn group(&self, group: u32) -> impl Iterator<Item = Entry> + '_ {
        self.0.iter().copied().filter(move |entry| entry.group == group)
    }
}

impl ProcessId {
    /// This process.
    pub fn current() -> Self {
        let pid = std::process::id();
        look(pid).map_or(Self { pid, start: 0, boot: 0 }, |entry| entry.id)
    }

    /// The process that has the number `pid` now.
    pub fn of(pid: u32) -> Option<Self> {
        look(pid).map(|entry| entry.id)
    }

    /// Its parent, while that still runs. One whose parent has ended is given to
    /// another by the system.
    pub fn parent(&self) -> Option<Self> {
        let entry = look(self.pid).filter(|entry| entry.id == *self)?;
        look(entry.parent).filter(|parent| !parent.zombie).map(|parent| parent.id)
    }

    /// It still runs: a process with its number, started when it was.
    pub fn is_running(&self) -> bool {
        look(self.pid).is_some_and(|entry| entry.id == *self && !entry.zombie)
    }

    /// The program it runs, by the path the system knows. Of a process that
    /// is the user's own.
    pub fn program(&self) -> Option<std::path::PathBuf> {
        let program = program(self.pid)?;
        // Asked after: the number may have changed hands in between.
        self.is_running().then_some(program)
    }

    /// What still runs of a session started with
    /// [`hold_detached`](super::Processes::hold_detached), this process its
    /// leader, even once the leader itself is gone. Empty when the number is
    /// another's now.
    pub fn session(&self) -> Vec<ProcessId> {
        let table = Table::read();
        let leader = table.0.iter().find(|entry| entry.id.pid == self.pid);
        if leader.is_some_and(|leader| leader.id != *self) {
            return Vec::new();
        }
        table
            .0
            .iter()
            .filter(|entry| {
                !entry.zombie && entry.id.start >= self.start && entry.id.boot == self.boot
            })
            .filter(|entry| session_of(entry.id.pid) == Some(self.pid))
            .map(|entry| entry.id)
            .collect()
    }
}

/// The session that a process is in, by its leader's number. `None` of one that is
/// gone, and of one that is in none: Linux answers 0 for the kernel's own and for one
/// that is just ending, which `rustix` takes for a thing that can't be.
#[allow(unsafe_code, reason = "rustix's own can't say that there is none")]
pub fn session_of(pid: u32) -> Option<u32> {
    let pid = libc::pid_t::try_from(pid).ok().filter(|pid| *pid > 0)?;
    // SAFETY: it takes a number and gives one.
    let session = unsafe { libc::getsid(pid) };
    u32::try_from(session).ok().filter(|session| *session > 0)
}

#[cfg(target_os = "linux")]
fn pids() -> Vec<u32> {
    let Ok(folder) = std::fs::read_dir("/proc") else { return Vec::new() };
    folder.flatten().filter_map(|entry| entry.file_name().to_str()?.parse().ok()).collect()
}

/// The entry for `pid`, a zombie's too.
#[cfg(target_os = "linux")]
pub(crate) fn look(pid: u32) -> Option<Entry> {
    parse(pid, &std::fs::read(format!("/proc/{pid}/stat")).ok()?)
}

#[cfg(target_os = "linux")]
fn parse(pid: u32, stat: &[u8]) -> Option<Entry> {
    // The name is in brackets and may hold brackets and spaces of its own.
    let after = stat.iter().rposition(|byte| *byte == b')')? + 1;
    let text = std::str::from_utf8(&stat[after..]).ok()?;
    let fields: Vec<&str> = text.split_ascii_whitespace().collect();
    Some(Entry {
        id: ProcessId { pid, start: fields.get(19)?.parse().ok()?, boot: boot() },
        parent: fields.get(1)?.parse().ok()?,
        group: fields.get(2)?.parse().ok()?,
        zombie: matches!(*fields.first()?, "Z" | "X"),
    })
}

/// This run of the system: a start is counted from it.
#[cfg(target_os = "linux")]
fn boot() -> u64 {
    static BOOT: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    *BOOT.get_or_init(|| {
        let id = std::fs::read_to_string("/proc/sys/kernel/random/boot_id").unwrap_or_default();
        let digits: String = id.chars().filter(char::is_ascii_hexdigit).take(16).collect();
        u64::from_str_radix(&digits, 16).unwrap_or(0)
    })
}

#[cfg(target_os = "linux")]
fn program(pid: u32) -> Option<std::path::PathBuf> {
    std::fs::read_link(format!("/proc/{pid}/exe")).ok()
}

#[cfg(target_os = "macos")]
fn pids() -> Vec<u32> {
    // Room for those that start between the two calls.
    // SAFETY: a null buffer of no size asks how many bytes there would be.
    let bytes = unsafe { libc::proc_listpids(ALL_PIDS, 0, std::ptr::null_mut(), 0) };
    let mut pids = vec![0_i32; usize::try_from(bytes).unwrap_or(0) / size_of::<i32>() + 64];
    let room = i32::try_from(pids.len() * size_of::<i32>()).unwrap_or(0);
    // SAFETY: the buffer is `room` bytes, and libproc writes no more.
    let bytes = unsafe { libc::proc_listpids(ALL_PIDS, 0, pids.as_mut_ptr().cast(), room) };
    pids.truncate(usize::try_from(bytes).unwrap_or(0) / size_of::<i32>());
    pids.into_iter().filter(|pid| *pid > 0).map(i32::cast_unsigned).collect()
}

/// `PROC_ALL_PIDS` of `sys/proc_info.h`.
#[cfg(target_os = "macos")]
const ALL_PIDS: u32 = 1;

/// The entry for `pid`, a zombie's too; none for another user's.
#[cfg(target_os = "macos")]
pub(crate) fn look(pid: u32) -> Option<Entry> {
    // A state in `sys/proc.h`.
    const SZOMB: u32 = 5;
    let mut info = std::mem::MaybeUninit::<libc::proc_bsdinfo>::zeroed();
    let size = i32::try_from(size_of::<libc::proc_bsdinfo>()).ok()?;
    // SAFETY: the buffer is one `proc_bsdinfo`, its size said. 1: zombies too.
    let read = unsafe {
        libc::proc_pidinfo(
            i32::try_from(pid).ok()?,
            libc::PROC_PIDTBSDINFO,
            1,
            info.as_mut_ptr().cast(),
            size,
        )
    };
    if read != size {
        return None;
    }
    // SAFETY: the call wrote all of it, and it is numbers alone.
    let info = unsafe { info.assume_init() };
    Some(Entry {
        id: ProcessId {
            pid,
            start: info.pbi_start_tvsec * 1_000_000 + info.pbi_start_tvusec,
            boot: 0,
        },
        parent: info.pbi_ppid,
        group: info.pbi_pgid,
        zombie: info.pbi_status == SZOMB,
    })
}

#[cfg(target_os = "macos")]
fn program(pid: u32) -> Option<std::path::PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let mut path = vec![0_u8; libc::PROC_PIDPATHINFO_MAXSIZE.cast_unsigned() as usize];
    let room = u32::try_from(path.len()).ok()?;
    // SAFETY: the buffer is `room` bytes.
    let length =
        unsafe { libc::proc_pidpath(i32::try_from(pid).ok()?, path.as_mut_ptr().cast(), room) };
    let length = usize::try_from(length).ok().filter(|length| *length > 0)?;
    path.truncate(length);
    Some(std::ffi::OsString::from_vec(path).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(pid: u32, parent: u32, start: u64, zombie: bool) -> Entry {
        Entry { id: ProcessId { pid, start, boot: 0 }, parent, group: 500, zombie }
    }

    #[test]
    fn a_family_is_its_children_and_theirs() {
        let table = Table(vec![
            entry(1, 0, 1, false),
            entry(500, 1, 500, false),
            entry(501, 500, 501, false),
            entry(502, 500, 502, true),
            entry(503, 501, 503, false),
            // Older than its "parent": that number was another's then.
            entry(504, 500, 1, false),
            entry(600, 1, 600, false),
        ]);
        let mut family: Vec<u32> = table
            .descendants(ProcessId { pid: 500, start: 500, boot: 0 })
            .iter()
            .map(|entry| entry.id.pid)
            .collect();
        family.sort_unstable();
        assert_eq!(family, [501, 503]);
        assert!(table.descendants(ProcessId { pid: 999, start: 1, boot: 0 }).is_empty());
    }

    /// The Swift app's walk up a path never ended at `/`, and took the
    /// machine down: a walk ends whatever it is given.
    #[test]
    fn parents_in_a_circle_end_the_walk() {
        let table = Table(vec![entry(10, 11, 5, false), entry(11, 10, 5, false)]);
        assert_eq!(table.descendants(ProcessId { pid: 10, start: 5, boot: 0 }).len(), 1);
    }

    #[test]
    fn this_process_is_in_the_table_with_its_start() {
        let me = ProcessId::current();
        assert!(me.start > 0);
        assert!(me.is_running());
        assert!(!ProcessId { start: me.start + 1, ..me }.is_running(), "its number, another start");
        assert!(Table::read().0.iter().any(|entry| entry.id == me));
        assert_eq!(
            me.program(),
            std::env::current_exe().ok().and_then(|path| path.canonicalize().ok())
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_name_with_brackets_and_spaces_is_read() {
        let stat = b"77 (a) S 1 (b) R 5 6 7 0 -1 0 0 0 0 0 0 0 0 0 0 0 1 0 987 0 0";
        let entry = parse(77, stat).unwrap();
        assert_eq!((entry.parent, entry.group, entry.id.start, entry.zombie), (5, 6, 987, false));
    }

    /// The kernel's own are in none, and a child that ends is asked about all the while.
    #[test]
    fn what_is_in_no_session_says_so() {
        assert_eq!(session_of(0), None);
        for _ in 0..40 {
            let mut child = std::process::Command::new("true").spawn().unwrap();
            let pid = child.id();
            let asks = std::thread::spawn(move || {
                let mut last = session_of(pid);
                for _ in 0..2_000 {
                    last = session_of(pid);
                    assert_ne!(last, Some(0));
                }
                last
            });
            child.wait().unwrap();
            asks.join().unwrap();
        }
        #[cfg(target_os = "linux")]
        if std::fs::read_to_string("/proc/2/comm").is_ok_and(|name| name.trim() == "kthreadd") {
            assert_eq!(session_of(2), None);
        }
    }
}
