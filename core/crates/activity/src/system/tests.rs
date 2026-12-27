//! Against the computer itself, whichever it is: this process and children of
//! its own.

use std::io::Read;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, TcpListener, TcpStream, UdpSocket};
use std::os::unix::net::UnixListener;
use std::process::Command as Program;

use super::*;
use crate::command::Command;
use crate::made::Bullets;
use crate::sockets::{Families, Kind, Protocol, TcpState};
use crate::system::child::Own;

const EVERY: Wants = Wants { command: true, markers: true, terraform: true };

fn me(system: &dyn System) -> Process {
    system.process(std::process::id()).unwrap()
}

#[test]
fn the_list_has_this_process_as_it_is() {
    let system = here();
    let all = system.processes().unwrap();
    let mine = &all.iter().find(|one| one.process.pid() == std::process::id()).unwrap().process;
    // Whether it runs or waits is its own affair, and changes.
    assert_eq!(*mine, me(&*system));
    assert!(mine.is_wholly_own(system.user()));
    // Its start is on the clock that `now` gives.
    let now = system.now();
    assert!(mine.id.start < now.clock && now.clock - mine.id.start < 3_600_000_000);
    assert_eq!(mine.parent, std::os::unix::process::parent_id());
    let first = all.iter().find(|one| one.process.pid() == 1).unwrap();
    assert_eq!((first.process.users.effective, first.process.parent), (User::ROOT, 0));
    assert!(system.process(99_999_999).is_none());
}

#[test]
fn a_process_says_what_it_uses_and_what_it_is() {
    let system = here();
    let id = me(&*system).id;
    let before = system.usage(id, None).unwrap();
    let mut sum = 0_u64;
    while system.usage(id, None).unwrap().cpu - before.cpu < 20_000_000 {
        sum = (0..100_000).fold(sum, |sum, one| std::hint::black_box(sum ^ one));
    }
    let now = system.usage(id, None).unwrap();
    assert!(now.time > before.time && now.memory > 1 << 20 && now.threads > 0);
    // Whoever has its number later isn't this process.
    let other = Id { start: id.start + 1, ..id };
    assert!(system.usage(other, None).is_none() && system.folder(other).is_none());
    assert_eq!(system.identity(other), Identity::default());
    assert!(system.arguments(other, EVERY).command.is_none());
    assert!(system.sockets().read(other).is_none());

    let identity = system.identity(id);
    let file = std::env::current_exe().unwrap().canonicalize().unwrap();
    assert_eq!(identity.path.as_deref(), file.to_str());
    let folder = std::env::current_dir().unwrap().canonicalize().unwrap();
    assert_eq!(system.folder(id).as_deref(), folder.to_str());
}

#[test]
fn a_childs_words_and_marks_are_read_and_no_other_entry() {
    let system = here();
    let mut child = Own::start(
        // On macOS nobody may read the environment of one of Apple's.
        Program::new(std::env::current_exe().unwrap())
            .args(["--exact", "system::tests::waits_for_its_input", "--ignored"])
            .arg("--nocapture")
            .env("OVERTERM_TAB_ID", "pane-7")
            .env("OVERTERM_MCP_TOKEN", "s3cret")
            .env("TF_TOKEN_acme", "s3cret")
            .env("TF_WORKSPACE", "live"),
    );
    child.says(8);
    let process = child.process(&*system);
    assert_eq!(process.parent, std::process::id());
    let read = system.arguments(process.id, EVERY);
    let command = Command::masked(read.command.unwrap(), None, &Bullets);
    assert!(command.text().ends_with("--ignored --nocapture"), "{}", command.text());
    assert_eq!(read.markers.unwrap().tab.as_deref(), Some("pane-7"));
    assert_eq!(read.terraform.unwrap().workspace.as_deref(), Some("live"));
    child.tell("\n");
    child.0.wait().unwrap();
    assert!(system.arguments(process.id, EVERY).command.is_none());
}

/// The child above.
#[test]
#[ignore = "waits for its input"]
fn waits_for_its_input() {
    let _ = std::io::stdin().read(&mut [0]);
}

#[test]
fn its_sockets_and_files_are_told() {
    let system = here();
    let id = me(&*system).id;
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().canonicalize().unwrap().join("s");
    let v4 = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let v6 = TcpListener::bind((Ipv6Addr::UNSPECIFIED, 0)).unwrap();
    let udp = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let _unix = UnixListener::bind(&path).unwrap();
    let port = |listener: &TcpListener| listener.local_addr().unwrap().port();
    // By IPv4 to one that serves both.
    let near = TcpStream::connect((Ipv4Addr::LOCALHOST, port(&v6))).unwrap();
    let (_far, _) = v6.accept().unwrap();

    let mut reader = system.sockets();
    reader.begin(&[id].into());
    let sockets = reader.read(id).unwrap();
    let on = |port| sockets.all.iter().filter(move |socket| socket.local_port == port);
    let one = on(port(&v4)).next().unwrap();
    assert!(one.is_listening() && one.families == Families::V4 && one.handle != 0);
    assert_eq!(one.local, Some(IpAddr::V4(Ipv4Addr::LOCALHOST)));
    assert!(one.room != Some(0) && one.waiting == Some(0));
    let both = on(port(&v6)).find(|socket| socket.is_listening()).unwrap();
    assert_eq!(both.families, Families::BOTH);
    let far = on(port(&v6)).find(|socket| !socket.is_listening()).unwrap();
    assert_eq!(far.state, Some(TcpState::Established));
    assert_eq!(far.remote_port, near.local_addr().unwrap().port());
    assert_eq!(far.remote, Some(IpAddr::V4(Ipv4Addr::LOCALHOST)));
    let datagrams = on(udp.local_addr().unwrap().port()).next().unwrap();
    assert!(datagrams.is_bound_udp() && datagrams.kind == Kind::Ip(Protocol::Udp));
    let paths: Vec<_> = sockets.all.iter().filter_map(|socket| socket.path.as_deref()).collect();
    assert!(paths.contains(&path.to_str().unwrap()), "{paths:?}");

    let file = std::fs::File::create(folder.path().join("open")).unwrap();
    let number = std::os::fd::AsRawFd::as_raw_fd(&file);
    let open = system.open(id, true).unwrap();
    assert!(open.iter().any(|open| open.number == number && open.holds == Holds::File));
    assert!(open.iter().any(|open| matches!(&open.holds, Holds::Socket(Some(socket))
        if socket.local_port == port(&v4))));
    let named = system.open_path(id, number).unwrap();
    assert_eq!(named, path.with_file_name("open").to_str().unwrap());
}

#[test]
fn the_computer_says_how_it_is() {
    let system = here();
    let counters = system.counters().unwrap();
    assert_eq!(counters.cores.len(), std::thread::available_parallelism().unwrap().get());
    assert!(counters.memory > 1 << 30 && counters.app > 0 && counters.app < counters.memory);
    assert!(counters.up.unwrap().as_secs() > 0 && counters.load.is_some());
    assert!(counters.network.is_some() && counters.swap.is_some());
    let constants = system.constants();
    assert!(constants.processes.unwrap() > 100 && constants.first_ephemeral_port > 1_024);
    assert_eq!(system.user_name(User::ROOT).as_deref(), Some("root"));
}

/// The app names its own by the platform's ids, and readings by theirs.
#[test]
fn one_of_ours_is_known_by_both_names() {
    use overterm_platform::process::ProcessId;
    let own = ProcessId::current();
    assert_eq!(super::id_of(own), Some(me(&*here()).id));
    // Its number with another start is another.
    let text = own.to_string();
    let mut parts: Vec<String> = text.split('.').map(ToOwned::to_owned).collect();
    parts[1] = "5".into();
    assert_eq!(super::id_of(parts.join(".").parse().unwrap()), None);
}
