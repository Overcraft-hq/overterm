//! What only macOS says.

use super::*;

#[test]
fn a_program_says_whether_it_is_apples() {
    let mac = Mac::new();
    let own = mac.process(std::process::id()).unwrap().id;
    assert!(own.start > 1_500_000_000_000_000);
    assert!(!mac.identity(own).signing.unwrap().system);
    // Apple's own, and another user's.
    let first = mac.process(1).unwrap().id;
    let identity = mac.identity(first);
    assert!(identity.path.unwrap().ends_with("launchd") && identity.signing.unwrap().system);
    assert!(mac.usage(first, None).is_none());
}

#[test]
fn what_only_a_mac_has_is_told() {
    let mac = Mac::new();
    assert!(mac.awake().is_some());
    assert_eq!(mac.terminal_name(0x0200_0000).as_deref(), Some("tty"));
    let counters = mac.counters().unwrap();
    assert!(counters.wired.is_some() && counters.pressure.is_some() && counters.thermal.is_some());
}

/// Whatever runs here: a computer that builds may have none with a bundle.
#[test]
fn an_app_that_runs_is_known_by_its_bundle() {
    let apps = running_apps();
    assert!(apps.iter().all(|(pid, bundle)| *pid > 0 && bundle.starts_with('/')), "{apps:?}");
}
