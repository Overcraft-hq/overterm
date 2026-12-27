#![allow(unsafe_code, reason = "the sandbox and what is held are the system library's calls")]

use std::ffi::{CStr, c_char, c_int, c_void};
use std::time::Duration;

use super::{Open, Way};

// libsystem_sandbox's, whose header calls it deprecated in favour of the App
// Sandbox: an entitlement's, for a whole app, which can't be put on after a
// program has started. Chromium's and Firefox's processes use it.
unsafe extern "C" {
    fn sandbox_init(profile: *const c_char, flags: u64, error: *mut *mut c_char) -> c_int;
    fn proc_pid_rusage(pid: c_int, flavor: c_int, usage: *mut c_void) -> c_int;
    fn getpid() -> c_int;
}

/// No file, no network, no other program, no service: what is open stays open.
const PROFILE: &CStr = c"(version 1)(deny default)";

/// But for one service, by its name: WebKit's and Quick Look's closed
/// processes have it so. And for how many processors there are: pictures with
/// all of their colours (4:4:4) are drawn by as many threads, which are none
/// where that is refused.
const BUT_DECODER: &CStr = c"(version 1)(deny default)\
    (allow mach-lookup (xpc-service-name \"com.apple.coremedia.videodecoder\"))\
    (allow sysctl-read (sysctl-name \"hw.activecpu\" \"hw.logicalcpu\"\
    \"hw.logicalcpu_max\" \"hw.ncpu\" \"hw.physicalcpu\" \"hw.physicalcpu_max\"))";

pub(super) fn close(memory: u64, way: Way) -> Result<(), Open> {
    let profile = match way {
        Way::None => PROFILE,
        Way::VideoDecoder => {
            watch(memory)?;
            BUT_DECODER
        }
    };
    let mut error = std::ptr::null_mut();
    // SAFETY: the profile is a C string that lives for the call, and `error`
    // a place for the pointer it may write. Its text is never read nor freed:
    // the program ends.
    let answer = unsafe { sandbox_init(profile.as_ptr(), 0, &raw mut error) };
    if answer == 0 { Ok(()) } else { Err(Open) }
}

/// What the system's libraries take isn't counted by our allocator, and no
/// limit of macOS' holds for it: so a thread looks at all the program has.
fn watch(memory: u64) -> Result<(), Open> {
    held().ok_or(Open)?;
    let look = move || {
        loop {
            if held().is_none_or(|held| held > memory) {
                crate::memory::over();
            }
            std::thread::sleep(LOOK);
        }
    };
    let started = std::thread::Builder::new().name("memory".to_owned()).spawn(look);
    started.map(|_| ()).map_err(|_| Open)
}

const LOOK: Duration = Duration::from_millis(20);

/// `rusage_info_v0`: a name of sixteen bytes, and numbers.
#[repr(C)]
#[derive(Default)]
struct Usage {
    name: [u64; 2],
    before: [u64; 7],
    footprint: u64,
    after: [u64; 2],
}

/// Of memory, as the system counts it for this program: what `footprint` and
/// Activity Monitor say.
fn held() -> Option<u64> {
    let mut usage = Usage::default();
    // SAFETY: flavour 0 writes one `rusage_info_v0`, which `Usage` is laid
    // out as, and lives for the call.
    let answer = unsafe { proc_pid_rusage(getpid(), 0, (&raw mut usage).cast()) };
    (answer == 0).then_some(usage.footprint)
}
