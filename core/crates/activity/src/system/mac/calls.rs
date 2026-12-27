//! macOS' own calls, each with its answer as bytes or a number. Nothing here
//! knows what they mean.

#![allow(unsafe_code, reason = "the system's calls are C's")]

use std::ffi::{CStr, c_char, c_int, c_void};
use std::io;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV6};
use std::ptr;
use std::sync::OnceLock;

/// More than any structure of the kernel's own fits into a `c_int`.
fn length(buffer: &[u8]) -> c_int {
    c_int::try_from(buffer.len()).unwrap_or(c_int::MAX)
}

fn pid(pid: u32) -> Option<c_int> {
    c_int::try_from(pid).ok()
}

/// What the kernel knows under these numbers, and how much of it there is.
/// `None` for no room: only how much there would be.
pub fn sysctl(name: &[c_int], into: Option<&mut [u8]>) -> io::Result<usize> {
    let mut name = name.to_vec();
    let (buffer, mut length) = match into {
        Some(into) => (into.as_mut_ptr().cast(), into.len()),
        None => (ptr::null_mut(), 0),
    };
    // SAFETY: the name and its length are one vector's; the buffer is the
    // caller's with its own length, or null with none, which asks for the
    // length; nothing is set.
    let answer = unsafe {
        libc::sysctl(
            name.as_mut_ptr(),
            name.len() as u32,
            buffer,
            &raw mut length,
            ptr::null_mut(),
            0,
        )
    };
    if answer == 0 { Ok(length) } else { Err(io::Error::last_os_error()) }
}

/// The same by its name, for what has no more than `N` bytes.
pub fn sysctl_named<const N: usize>(name: &CStr) -> Option<[u8; N]> {
    let mut found = [0; N];
    let mut length = N;
    // SAFETY: a C string; the buffer is `N` bytes and says so; nothing is set.
    let answer = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            found.as_mut_ptr().cast(),
            &raw mut length,
            ptr::null_mut(),
            0,
        )
    };
    (answer == 0 && length == N).then_some(found)
}

pub fn number(name: &CStr) -> Option<u32> {
    sysctl_named(name).map(u32::from_ne_bytes)
}

/// `proc_pidinfo`: how many bytes were filled.
pub fn about(of: u32, flavor: c_int, into: &mut [u8]) -> io::Result<usize> {
    let Some(pid) = pid(of) else { return Err(io::ErrorKind::NotFound.into()) };
    // Nothing filled is an error only if it says so.
    // SAFETY: this thread's own number.
    unsafe { *libc::__error() = 0 };
    // SAFETY: the buffer is the caller's, with its own length.
    let filled =
        unsafe { libc::proc_pidinfo(pid, flavor, 0, into.as_mut_ptr().cast(), length(into)) };
    let error = io::Error::last_os_error();
    match usize::try_from(filled) {
        Ok(0) if error.raw_os_error() != Some(0) => Err(error),
        Ok(filled) => Ok(filled),
        Err(_) => Err(error),
    }
}

/// The same of a structure, which is there whole or not at all.
pub fn structure<const N: usize>(of: u32, flavor: c_int) -> Option<[u8; N]> {
    let mut found = [0; N];
    (about(of, flavor, &mut found).ok()? == N).then_some(found)
}

/// Its open descriptors as pairs of their number and what they are: `None`
/// when this user may not know, or it is gone.
pub fn descriptors(of: u32) -> Option<Vec<(i32, u32)>> {
    const ONE: usize = 8;
    let id = pid(of)?;
    // SAFETY: with no buffer the kernel says how much there would be.
    let needed = unsafe { libc::proc_pidinfo(id, libc::PROC_PIDLISTFDS, 0, ptr::null_mut(), 0) };
    if needed <= 0 {
        return None;
    }
    // With room for what is opened meanwhile. A full one may have been cut.
    let mut room = needed as usize / ONE + 32;
    for _ in 0..4 {
        let mut found = vec![0; room * ONE];
        let filled = about(of, libc::PROC_PIDLISTFDS, &mut found).ok()? / ONE;
        if filled < room {
            let pair = |&[a, b, c, d, e, f, g, h]: &[u8; ONE]| {
                (i32::from_ne_bytes([a, b, c, d]), u32::from_ne_bytes([e, f, g, h]))
            };
            return Some(found.as_chunks().0.iter().take(filled).map(pair).collect());
        }
        room *= 2;
    }
    None
}

/// `proc_pidfdinfo` of one descriptor.
pub fn descriptor<const N: usize>(of: u32, number: i32, flavor: c_int) -> Option<[u8; N]> {
    let mut found = [0; N];
    // SAFETY: the buffer is `N` bytes and says so.
    let filled = unsafe {
        libc::proc_pidfdinfo(pid(of)?, number, flavor, found.as_mut_ptr().cast(), length(&found))
    };
    (filled as usize == N).then_some(found)
}

/// `proc_pid_rusage`. An older version of it fills only the beginning.
pub fn resources<const N: usize>(of: u32, version: c_int) -> io::Result<[u8; N]> {
    let Some(pid) = pid(of) else { return Err(io::ErrorKind::NotFound.into()) };
    let mut found = [0_u64; 64];
    // SAFETY: the call takes a pointer to the structure itself, whatever its
    // type says; the longest there is has 464 bytes, and these are 512 aligned
    // as it is.
    let answer = unsafe { libc::proc_pid_rusage(pid, version, found.as_mut_ptr().cast()) };
    if answer != 0 {
        return Err(io::Error::last_os_error());
    }
    let mut bytes = [0; N];
    for (into, from) in bytes.iter_mut().zip(found.iter().flat_map(|word| word.to_ne_bytes())) {
        *into = from;
    }
    Ok(bytes)
}

fn text(filled: c_int, buffer: &[u8]) -> Option<String> {
    let bytes = usize::try_from(filled).ok().filter(|length| *length > 0)?;
    Some(String::from_utf8_lossy(buffer.get(..bytes)?).into_owned())
}

/// The name it runs as, whosever it is.
pub fn name(of: u32) -> Option<String> {
    let mut buffer = [0_u8; 33];
    // SAFETY: the buffer is 33 bytes and says so.
    let filled = unsafe { libc::proc_name(pid(of)?, buffer.as_mut_ptr().cast(), 33) };
    text(filled, &buffer)
}

/// The file it runs, whosever it is.
pub fn path(of: u32) -> Option<String> {
    const ROOM: usize = libc::PROC_PIDPATHINFO_MAXSIZE as usize;
    let mut buffer = [0_u8; ROOM];
    // SAFETY: the buffer is `ROOM` bytes and says so.
    let filled = unsafe { libc::proc_pidpath(pid(of)?, buffer.as_mut_ptr().cast(), ROOM as u32) };
    text(filled, &buffer)
}

/// A function that is in the system but in no header of it, looked up once.
fn hidden(name: &CStr) -> Option<*mut c_void> {
    // SAFETY: a C string, looked for in what is loaded already.
    let found = unsafe { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()) };
    (!found.is_null()).then_some(found)
}

/// The flags of its signature. `None` where macOS doesn't say.
pub fn signature(of: u32) -> Option<u32> {
    type Csops = unsafe extern "C" fn(c_int, u32, *mut c_void, usize) -> c_int;
    static CSOPS: OnceLock<Option<Csops>> = OnceLock::new();
    let csops = (*CSOPS.get_or_init(|| {
        // SAFETY: `csops(pid_t, unsigned int, void *, size_t)`, as XNU has it
        // in `bsd/sys/codesign.h`.
        hidden(c"csops").map(|found| unsafe { std::mem::transmute::<*mut c_void, Csops>(found) })
    }))?;
    const STATUS: u32 = 0;
    let mut flags = 0_u32;
    // SAFETY: it fills the four bytes it is told of.
    let answer = unsafe { csops(pid(of)?, STATUS, (&raw mut flags).cast(), 4) };
    (answer == 0).then_some(flags)
}

/// The process that macOS holds responsible for another: `None` where there is
/// no answer.
pub fn responsible(of: u32) -> Option<u32> {
    type Responsible = unsafe extern "C" fn(c_int) -> c_int;
    static CALL: OnceLock<Option<Responsible>> = OnceLock::new();
    let call = (*CALL.get_or_init(|| {
        let found = hidden(c"responsibility_get_pid_responsible_for_pid")?;
        // SAFETY: a pid for a pid, as Apple's own tools call it.
        let call = unsafe { std::mem::transmute::<*mut c_void, Responsible>(found) };
        // SAFETY: as above. This process is always its own: if not even that
        // is answered, the call means something else by now.
        (unsafe { call(libc::getpid()) } > 0).then_some(call)
    }))?;
    // SAFETY: as above.
    let answer = unsafe { call(pid(of)?) };
    u32::try_from(answer).ok().filter(|answer| *answer > 0)
}

/// An audit token's eight words. It names one program that one process runs:
/// its number and that number's version, which `exec` moves on too.
pub type Token = [u32; 8];

/// Of a process that is this user's: `None` for any other, and for one that
/// has ended.
pub fn token(of: u32) -> Option<Token> {
    const AUDIT_TOKEN: u32 = 15;
    let mut name = 0;
    // SAFETY: it fills in a name for the task, which is given back below.
    if unsafe { task_name_for_pid(this_task(), pid(of)?, &raw mut name) } != 0 {
        return None;
    }
    let mut token = Token::default();
    let mut length = token.len() as u32;
    // SAFETY: the eight numbers, and that there are eight.
    let answer =
        unsafe { task_info(name, AUDIT_TOKEN, token.as_mut_ptr().cast(), &raw mut length) };
    // SAFETY: the name from above, not used again.
    unsafe { mach_port_deallocate(this_task(), name) };
    (answer == 0 && length == 8).then_some(token)
}

/// The file of the program that the token names, while it runs.
pub fn token_path(token: Token) -> Option<String> {
    const ROOM: usize = libc::PROC_PIDPATHINFO_MAXSIZE as usize;
    let mut token = token;
    let mut buffer = [0_u8; ROOM];
    // SAFETY: the token's 32 bytes, and a buffer that says how long it is.
    let filled = unsafe {
        proc_pidpath_audittoken(token.as_mut_ptr(), buffer.as_mut_ptr().cast(), ROOM as u32)
    };
    text(filled, &buffer)
}

type SendByToken = unsafe extern "C" fn(*mut u32, c_int) -> c_int;

/// Not in every macOS, so it is looked for.
fn send_by_token() -> Option<SendByToken> {
    static CALL: OnceLock<Option<SendByToken>> = OnceLock::new();
    *CALL.get_or_init(|| {
        // SAFETY: `proc_signal_with_audittoken(audit_token_t *, int)`, as
        // `libproc.h` has it.
        hidden(c"proc_signal_with_audittoken")
            .map(|found| unsafe { std::mem::transmute::<*mut c_void, SendByToken>(found) })
    })
}

pub fn sends_by_token() -> bool {
    send_by_token().is_some()
}

/// Reaches the program that the token names, or nothing.
pub fn signal_token(token: Token, signal: c_int) -> io::Result<()> {
    let call = send_by_token().ok_or(io::ErrorKind::Unsupported)?;
    let mut token = token;
    // SAFETY: the token's 32 bytes.
    match unsafe { call(token.as_mut_ptr(), signal) } {
        0 => Ok(()),
        // Unlike other calls it answers with the error itself.
        error => Err(io::Error::from_raw_os_error(error)),
    }
}

/// Whether it runs after everybody else.
pub fn set_background(of: u32, is_background: bool) -> io::Result<()> {
    let priority = if is_background { libc::PRIO_DARWIN_BG } else { 0 };
    // SAFETY: numbers only.
    let answer = unsafe { libc::setpriority(libc::PRIO_DARWIN_PROCESS, of, priority) };
    if answer == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}

pub fn user() -> u32 {
    // SAFETY: always answers.
    unsafe { libc::getuid() }
}

/// Nanoseconds of one of the system's clocks.
pub fn clock(which: libc::clockid_t) -> u64 {
    // SAFETY: a clock of the system's; it answers 0 for one it doesn't have.
    unsafe { clock_gettime_nsec_np(which) }
}

/// The processor's ticks as nanoseconds: 125/3 on Apple silicon, 1 on Intel.
pub fn nanoseconds(ticks: u64) -> u64 {
    static BASE: OnceLock<(u64, u64)> = OnceLock::new();
    let (up, down) = *BASE.get_or_init(|| {
        let mut base = [0_u32; 2];
        // SAFETY: it fills the structure's two numbers.
        unsafe { mach_timebase_info(&raw mut base) };
        (u64::from(base[0]).max(1), u64::from(base[1]).max(1))
    });
    u64::try_from(u128::from(ticks) * u128::from(up) / u128::from(down)).unwrap_or(u64::MAX)
}

/// The addresses of this computer's interfaces, an IPv6 one with its scope.
pub fn addresses() -> Vec<SocketAddr> {
    let mut first = ptr::null_mut();
    // SAFETY: it fills the pointer with a list that is given back below.
    if unsafe { libc::getifaddrs(&raw mut first) } != 0 {
        return Vec::new();
    }
    let mut found = Vec::new();
    let mut next = first;
    while !next.is_null() {
        // SAFETY: one of the list, which is there until it is given back.
        let one = unsafe { &*next };
        next = one.ifa_next;
        if one.ifa_addr.is_null() {
            continue;
        }
        // SAFETY: every address begins with its length and its family.
        let family = c_int::from(unsafe { (*one.ifa_addr).sa_family });
        if family == libc::AF_INET {
            // SAFETY: of this family it is this structure, wherever it lies.
            let v4 = unsafe { ptr::read_unaligned(one.ifa_addr.cast::<libc::sockaddr_in>()) };
            let address = Ipv4Addr::from(u32::from_be(v4.sin_addr.s_addr));
            found.push(SocketAddr::new(address.into(), 0));
        } else if family == libc::AF_INET6 {
            // SAFETY: as above.
            let v6 = unsafe { ptr::read_unaligned(one.ifa_addr.cast::<libc::sockaddr_in6>()) };
            let mut octets = v6.sin6_addr.s6_addr;
            let mut scope = v6.sin6_scope_id;
            if octets[0] == 0xfe && octets[1] & 0xc0 == 0x80 {
                // The kernel keeps the interface's number within the address.
                let inside = u32::from(u16::from_be_bytes([octets[2], octets[3]]));
                scope = if scope == 0 { inside } else { scope };
                [octets[2], octets[3]] = [0, 0];
            }
            found.push(SocketAddrV6::new(octets.into(), 0, 0, scope).into());
        }
    }
    // SAFETY: the list from above, not looked at again.
    unsafe { libc::freeifaddrs(first) };
    found
}

pub fn device_name(device: i32) -> Option<String> {
    let mut name = [0_u8; 64];
    // SAFETY: the buffer is 64 bytes and says so; a character device.
    let found =
        unsafe { devname_r(device, libc::S_IFCHR, name.as_mut_ptr().cast(), length(&name)) };
    if found.is_null() {
        return None;
    }
    let name = CStr::from_bytes_until_nul(&name).ok()?.to_str().ok()?;
    (!name.is_empty() && name != "??").then(|| name.to_owned())
}

pub fn user_name(user: u32) -> Option<String> {
    let mut buffer = [0 as c_char; 4_096];
    // SAFETY: a structure of numbers and pointers, for which all zeros is
    // none of either.
    let mut entry: libc::passwd = unsafe { std::mem::zeroed() };
    let mut found = ptr::null_mut();
    // SAFETY: the buffer and its length, and two places to be filled.
    let answer = unsafe {
        libc::getpwuid_r(user, &raw mut entry, buffer.as_mut_ptr(), buffer.len(), &raw mut found)
    };
    if answer != 0 || found.is_null() || entry.pw_name.is_null() {
        return None;
    }
    // SAFETY: a C string in the buffer above, which is still there.
    let name = unsafe { CStr::from_ptr(entry.pw_name) };
    Some(name.to_string_lossy().into_owned())
}

/// Each core's ticks since the computer started: the program's, the system's,
/// idle, and the program's at a raised nice.
pub fn cores() -> Option<Vec<[u32; 4]>> {
    let (mut count, mut length) = (0, 0);
    let mut found: *mut c_int = ptr::null_mut();
    // SAFETY: it fills the three, the last with memory that is ours to give
    // back.
    let answer = unsafe {
        libc::host_processor_info(
            host(),
            libc::PROCESSOR_CPU_LOAD_INFO,
            &raw mut count,
            &raw mut found,
            &raw mut length,
        )
    };
    if answer != 0 || found.is_null() {
        return None;
    }
    // SAFETY: that many numbers, until they are given back below.
    let numbers = unsafe { std::slice::from_raw_parts(found, length as usize) };
    let core = |core: &[c_int; 4]| core.map(c_int::cast_unsigned);
    let cores = numbers.as_chunks().0.iter().take(count as usize).map(core).collect();
    // SAFETY: what the call gave, whole, and not looked at again.
    unsafe {
        libc::vm_deallocate(this_task(), found as usize, length as usize * size_of::<c_int>())
    };
    Some(cores)
}

/// Of the pages of memory, and how long one is.
pub fn memory() -> Option<(libc::vm_statistics64, u64)> {
    // SAFETY: a structure of numbers only.
    let mut found: libc::vm_statistics64 = unsafe { std::mem::zeroed() };
    let mut length = libc::HOST_VM_INFO64_COUNT;
    // SAFETY: the structure, and its length in numbers of four bytes.
    let answer = unsafe {
        libc::host_statistics64(
            host(),
            libc::HOST_VM_INFO64,
            (&raw mut found).cast(),
            &raw mut length,
        )
    };
    // SAFETY: a number that the system sets before any program begins.
    let page = unsafe { libc::vm_page_size };
    (answer == 0).then_some((found, page as u64))
}

pub fn load() -> Option<[f64; 3]> {
    let mut load = [0.0; 3];
    // SAFETY: room for the three it is asked for.
    (unsafe { libc::getloadavg(load.as_mut_ptr(), 3) } == 3).then_some(load)
}

fn host() -> libc::mach_port_t {
    // SAFETY: always answers.
    unsafe { mach_host_self() }
}

pub fn this_task() -> libc::mach_port_t {
    // SAFETY: set before any program begins.
    unsafe { mach_task_self_ }
}

unsafe extern "C" {
    fn clock_gettime_nsec_np(clock: libc::clockid_t) -> u64;
    fn devname_r(device: i32, kind: libc::mode_t, into: *mut c_char, length: c_int) -> *mut c_char;
    // libc's are deprecated for the `mach2` crate's, which isn't here, or
    // not there.
    fn mach_port_deallocate(task: libc::mach_port_t, name: libc::mach_port_t) -> c_int;
    fn proc_pidpath_audittoken(token: *mut u32, into: *mut c_void, length: u32) -> c_int;
    fn task_info(name: libc::mach_port_t, what: u32, into: *mut c_int, length: *mut u32) -> c_int;
    fn task_name_for_pid(
        task: libc::mach_port_t,
        pid: c_int,
        name: *mut libc::mach_port_t,
    ) -> c_int;
    fn mach_host_self() -> libc::mach_port_t;
    fn mach_timebase_info(into: *mut [u32; 2]) -> c_int;
    static mach_task_self_: libc::mach_port_t;
}
