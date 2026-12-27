//! Against the computer itself: this process and children of its own.

use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, TcpListener, TcpStream, UdpSocket};
use std::os::unix::net::UnixListener;
use std::process::{Child, Command as Program, Stdio};

use super::*;
use crate::command::Command;
use crate::made::Bullets;
use crate::sockets::{Families, Kind, Protocol, TcpState};

fn me(mac: &Mac) -> Process {
    mac.process(std::process::id()).unwrap()
}

/// A child of the test's own, ended with it.
struct Own(Child);

impl Drop for Own {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn start(program: &mut Program) -> Own {
    Own(program.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap())
}

#[test]
fn the_list_has_this_process_as_it_is() {
    let mac = Mac::new();
    let all = mac.processes().unwrap();
    let mine = &all.iter().find(|one| one.process.pid() == std::process::id()).unwrap().process;
    assert_eq!(*mine, me(&mac));
    assert!(mine.is_wholly_own(mac.user()) && mine.id.start > 1_500_000_000_000_000);
    assert_eq!(mine.parent, std::os::unix::process::parent_id());
    let first = all.iter().find(|one| one.process.pid() == 1).unwrap();
    assert_eq!((first.process.users.effective, first.process.parent), (User::ROOT, 0));
    assert!(mac.process(99_999_999).is_none());
}

#[test]
fn a_process_says_what_it_uses_and_what_it_is() {
    let mac = Mac::new();
    let id = me(&mac).id;
    let before = mac.usage(id, None).unwrap();
    let mut sum = 0_u64;
    while mac.usage(id, None).unwrap().cpu - before.cpu < 20_000_000 {
        sum = (0..100_000).fold(sum, |sum, one| std::hint::black_box(sum ^ one));
    }
    let now = mac.usage(id, None).unwrap();
    assert!(now.time > before.time && now.memory > 1 << 20 && now.threads > 0);
    // Whoever has its number later isn't this process.
    let other = Id { start: id.start + 1, ..id };
    assert!(mac.usage(other, None).is_none() && mac.folder(other).is_none());
    assert_eq!(mac.identity(other), Identity::default());
    assert!(mac.arguments(other, Wants { command: true, markers: true }).command.is_none());
    assert!(mac.sockets().read(other).is_none());

    let identity = mac.identity(id);
    let file = std::env::current_exe().unwrap().canonicalize().unwrap();
    assert_eq!(identity.path.as_deref(), file.to_str());
    assert!(!identity.signing.unwrap().system);
    let folder = std::env::current_dir().unwrap().canonicalize().unwrap();
    assert_eq!(mac.folder(id).as_deref(), folder.to_str());
    // Apple's own, and another user's.
    let first = mac.identity(mac.process(1).unwrap().id);
    assert!(first.path.unwrap().ends_with("launchd") && first.signing.unwrap().system);
    assert!(mac.usage(mac.process(1).unwrap().id, None).is_none());
}

#[test]
fn a_childs_words_and_marks_are_read_and_no_other_entry() {
    let mac = Mac::new();
    let mut child = start(
        // Not one of Apple's: of those nobody may read the environment.
        Program::new(std::env::current_exe().unwrap())
            .args(["--exact", "system::mac::tests::waits_for_its_input", "--ignored"])
            .arg("--nocapture")
            .env("OVERTERM_TAB_ID", "pane-7")
            .env("OVERTERM_MCP_TOKEN", "s3cret"),
    );
    let mut said = [0; 8];
    child.0.stdout.as_mut().unwrap().read_exact(&mut said).unwrap();
    let process = mac.process(child.0.id()).unwrap();
    assert_eq!(process.parent, std::process::id());
    let read = mac.arguments(process.id, Wants { command: true, markers: true });
    let command = Command::masked(read.command.unwrap(), None, &Bullets);
    assert!(command.text().ends_with("--ignored --nocapture"), "{}", command.text());
    assert_eq!(read.markers.unwrap().tab.as_deref(), Some("pane-7"));
    child.0.stdin.take().unwrap().write_all(b"\n").unwrap();
    child.0.wait().unwrap();
    assert!(mac.arguments(process.id, Wants { command: true, markers: true }).command.is_none());
}

/// The child above.
#[test]
#[ignore = "waits for its input"]
fn waits_for_its_input() {
    let _ = std::io::stdin().read(&mut [0]);
}

#[test]
fn its_sockets_and_files_are_told() {
    let mac = Mac::new();
    let id = me(&mac).id;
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

    let sockets = mac.sockets().read(id).unwrap();
    let on = |port| sockets.all.iter().filter(move |socket| socket.local_port == port);
    let one = on(port(&v4)).next().unwrap();
    assert!(one.is_listening() && one.families == Families::V4 && one.handle != 0);
    assert_eq!(one.local, Some(IpAddr::V4(Ipv4Addr::LOCALHOST)));
    assert!(one.room.unwrap() > 0 && one.waiting == Some(0));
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
    let open = mac.open(id, true).unwrap();
    assert!(open.iter().any(|open| open.number == number && open.holds == Holds::File));
    assert!(open.iter().any(|open| matches!(&open.holds, Holds::Socket(Some(socket))
        if socket.local_port == port(&v4))));
    let named = mac.open_path(id, number).unwrap();
    assert_eq!(named, path.with_file_name("open").to_str().unwrap());
}

#[test]
fn the_computer_says_how_it_is() {
    let mac = Mac::new();
    let counters = mac.counters().unwrap();
    assert_eq!(counters.cores.len(), std::thread::available_parallelism().unwrap().get());
    assert!(counters.memory > 1 << 30 && counters.app > 0 && counters.app < counters.memory);
    assert!(counters.up.unwrap().as_secs() > 0 && counters.load.is_some());
    assert!(counters.network.is_some() && counters.swap.is_some());
    let constants = mac.constants();
    assert!(constants.processes.unwrap() > 100 && constants.first_ephemeral_port > 1_024);
    assert_eq!(mac.user_name(User::ROOT).as_deref(), Some("root"));
    assert!(mac.awake().is_some());
    assert_eq!(mac.terminal_name(0x0200_0000).as_deref(), Some("tty"));
}
