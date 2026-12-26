use std::path::Path;

use super::closed;

/// Closes this process off as the reader is, tries to get out, and says of
/// each way whether it is `refused` or `open`. `folder` holds a file called
/// `file`.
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
    says("network", std::net::UdpSocket::bind(("127.0.0.1", 0)).is_ok());
    says("programs", std::process::Command::new(program).arg("--check").spawn().is_ok());
    std::process::exit(0)
}
