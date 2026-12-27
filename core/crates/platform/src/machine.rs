//! Which machine this is, by the name it goes by, and since when it runs.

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

/// This run of the computer, by a name that is another after each restart. What was kept
/// with the name of an earlier one ended with that. `None` where it can't be told: then
/// nothing follows from it.
pub fn this_boot() -> Option<String> {
    let name = run()?;
    let name = name.trim();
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

/// Not told yet: a computer that is shut down in Windows' fast way goes on with the same
/// system, and what says so has to be tried there.
#[cfg(windows)]
fn run() -> Option<String> {
    None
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

    #[cfg(unix)]
    #[test]
    fn this_boot_has_a_name_that_stays() {
        let name = this_boot().unwrap();
        assert!(name.len() >= 32, "{name}");
        assert_eq!(this_boot().unwrap(), name);
    }

    #[test]
    fn this_machine_knows_itself() {
        assert!(is_this_machine(&own_name().unwrap()));
        assert!(is_this_machine("") && is_this_machine("localhost"));
        assert!(!is_this_machine("surely-another-machine"));
    }
}
