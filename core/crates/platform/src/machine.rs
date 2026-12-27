//! Which machine this is, by the name it goes by, and since when it runs.

#[cfg(any(windows, test))]
mod start;

use std::sync::OnceLock;

/// Whether a host's name, as a program reported it, is this machine's: a
/// folder it names is one here, and over ssh it is not.
pub fn is_this_machine(host: &str) -> bool {
    let own = own_name().unwrap_or_default();
    host.is_empty() || host.eq_ignore_ascii_case("localhost") || is_same(host, &own)
}

/// With its domain or without: a Mac is `name.local` to some and `name` to
/// others.
fn is_same(one: &str, other: &str) -> bool {
    let first = |name: &str| name.split('.').next().unwrap_or_default().to_ascii_lowercase();
    !first(one).is_empty() && first(one) == first(other)
}

/// A computer, for what is kept in a home that two of them may share: a process's
/// number means nothing on another one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Machine {
    /// What the system calls it for itself, the same for good.
    pub id: String,
    /// What people call it. It may change.
    pub name: String,
}

/// This one. `None` where the system doesn't say.
pub fn this_machine() -> Option<Machine> {
    static ID: OnceLock<Option<String>> = OnceLock::new();
    let id = ID.get_or_init(id).as_deref()?.trim();
    let name = own_name().unwrap_or_default();
    (!id.is_empty()).then(|| Machine { id: id.to_owned(), name })
}

#[cfg(target_os = "linux")]
fn id() -> Option<String> {
    std::fs::read_to_string("/etc/machine-id").ok()
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code, reason = "gethostuuid")]
fn id() -> Option<String> {
    unsafe extern "C" {
        /// Of `<unistd.h>`.
        fn gethostuuid(id: *mut u8, wait: *const libc::timespec) -> libc::c_int;
    }
    let mut id = [0_u8; 16];
    let wait = libc::timespec { tv_sec: 1, tv_nsec: 0 };
    // SAFETY: it writes 16 bytes, and reads the time that it may take.
    let failed = unsafe { gethostuuid(id.as_mut_ptr(), &raw const wait) };
    (failed == 0).then(|| id.iter().map(|byte| format!("{byte:02x}")).collect())
}

#[cfg(windows)]
#[allow(unsafe_code, reason = "the registry has no safe wrapper")]
fn id() -> Option<String> {
    use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
    use windows::core::w;
    let mut text = [0_u16; 64];
    let mut size = size_of_val(&text) as u32;
    // SAFETY: both names are ended by a zero, and the buffer is as large as is said.
    let asked = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!(r"SOFTWARE\Microsoft\Cryptography"),
            w!("MachineGuid"),
            RRF_RT_REG_SZ,
            None,
            Some(text.as_mut_ptr().cast()),
            Some(&raw mut size),
        )
    };
    asked.ok().ok()?;
    let units = text.split(|unit| *unit == 0).next()?;
    Some(String::from_utf16_lossy(units))
}

/// This run of the computer, by a name that is another after each restart. What was kept
/// with the name of an earlier one ended with that. `None` where it can't be told: then
/// nothing follows from it.
pub fn this_boot() -> Option<String> {
    // It stays for as long as this process does.
    static NAME: OnceLock<Option<String>> = OnceLock::new();
    let name = NAME.get_or_init(run).as_deref()?.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

#[cfg(target_os = "linux")]
fn run() -> Option<String> {
    std::fs::read_to_string("/proc/sys/kernel/random/boot_id").ok()
}

/// The time of the start would be another whenever the clock is set.
#[cfg(target_os = "macos")]
#[allow(unsafe_code, reason = "sysctl")]
fn run() -> Option<String> {
    let mut name = [0_u8; 64];
    let mut length = name.len();
    // SAFETY: the name is a C string, and as many bytes are written as `length` says
    // there are.
    let failed = unsafe {
        libc::sysctlbyname(
            c"kern.bootsessionuuid".as_ptr(),
            name.as_mut_ptr().cast(),
            &raw mut length,
            std::ptr::null_mut(),
            0,
        )
    };
    let name = name.get(..length).filter(|_| failed == 0)?;
    let end = name.iter().position(|byte| *byte == 0).unwrap_or(name.len());
    Some(String::from_utf8_lossy(&name[..end]).into_owned())
}

#[cfg(windows)]
fn run() -> Option<String> {
    start::start()
}

#[cfg(unix)]
fn own_name() -> Option<String> {
    Some(rustix::system::uname().nodename().to_string_lossy().into_owned())
}

#[cfg(windows)]
fn own_name() -> Option<String> {
    std::env::var("COMPUTERNAME").ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_the_same_with_its_domain() {
        assert!(is_same("Desk.local", "desk"));
        assert!(is_same("desk", "desk.example.org"));
        assert!(!is_same("desk2", "desk"));
        assert!(!is_same("", ""));
    }

    #[test]
    fn this_machine_has_a_name_of_its_own() {
        let one = this_machine().unwrap();
        assert!(one.id.len() >= 32 && one.id.contains(|letter| letter != '0'), "{one:?}");
        assert!(is_this_machine(&one.name));
        assert_eq!(this_machine().unwrap(), one);
        assert_eq!(id().unwrap().trim(), one.id);
    }

    #[test]
    fn this_boot_has_a_name_that_stays() {
        let Some(name) = this_boot() else { panic!("{}", events()) };
        assert!(name.len() >= 24, "{name}");
        assert_eq!(run().unwrap().trim(), name);
    }

    #[cfg(unix)]
    fn events() -> String {
        String::new()
    }

    /// What the system's own program finds, to learn from where ours finds nothing.
    #[cfg(windows)]
    fn events() -> String {
        let query = "/q:*[System[Provider[@Name='Microsoft-Windows-Kernel-Boot']]]";
        let said = std::process::Command::new("wevtutil")
            .args(["qe", "System", "/c:20", "/rd:true", "/f:xml", query])
            .output()
            .unwrap();
        String::from_utf8_lossy(&said.stdout).into_owned() + &String::from_utf8_lossy(&said.stderr)
    }

    #[test]
    fn this_machine_knows_itself() {
        assert!(is_this_machine(&own_name().unwrap()));
        assert!(is_this_machine("") && is_this_machine("localhost"));
        assert!(!is_this_machine("surely-another-machine"));
    }
}
