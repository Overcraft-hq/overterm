//! Which machine this is, by the name it goes by.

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
    fn this_machine_knows_itself() {
        assert!(is_this_machine(&own_name().unwrap()));
        assert!(is_this_machine("") && is_this_machine("localhost"));
        assert!(!is_this_machine("surely-another-machine"));
    }
}
