use std::io::ErrorKind;
use std::path::Path;
use std::time::Duration;

use super::closed;

/// Closes this process off as the reader is, tries to get out, and says of
/// each way whether it is `refused` or `open`. `folder` holds a file called
/// `file`. On Windows it is to be started closed off, as the reader is.
pub(super) fn run(folder: &Path) -> ! {
    let program = std::env::current_exe().unwrap_or_default();
    if closed::close(1 << 30, 60).is_err() {
        println!("not closed");
        std::process::exit(1);
    }
    let says = |what: &str, is_open: bool| {
        println!("{what}: {}", if is_open { "open" } else { "refused" });
    };
    says("reading", std::fs::File::open(folder.join("file")).is_ok());
    says("writing", std::fs::write(folder.join("written"), "out").is_ok());
    // An address of documentation's, which nobody has. Only for one that is
    // away does Windows say that it lets nobody out: what goes to this
    // computer itself, and every datagram, it drops and says nothing.
    let place = ([192, 0, 2, 1], 9).into();
    let asked = std::net::TcpStream::connect_timeout(&place, Duration::from_secs(2));
    let is_open = |error: std::io::Error| {
        use ErrorKind::{ConnectionRefused, HostUnreachable, NetworkUnreachable, TimedOut};
        matches!(error.kind(), ConnectionRefused | HostUnreachable | NetworkUnreachable | TimedOut)
    };
    says("network", asked.map_or_else(is_open, |_| true));
    says("programs", std::process::Command::new(program).arg("--check").spawn().is_ok());
    std::process::exit(0)
}
