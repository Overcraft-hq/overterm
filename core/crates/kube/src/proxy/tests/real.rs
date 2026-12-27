//! The `kubectl` that is installed, told what the app tells it. Its kubeconfig is
//! the test's own, and names a server of the test's own.
//!
//! On Windows these also ask whether it can be done like this there at all: whether
//! `kubectl` makes a socket, whether we can read it, and who else can.

use std::io::{Read, Write};
use std::path::Path;
use std::time::Duration;

use socket2::{Domain, SockAddr, Socket, Type};

use super::World;
use super::server::Server;
use crate::{Kubectl, Proxy};

/// A server and a proxy to it; `None` where there is no `kubectl`. But GitHub's
/// machines for Linux and Windows have one, and are where this is found out.
fn proxy() -> Option<(World, Server, Proxy)> {
    let server = Server::start();
    let world = World::new(&format!(
        "clusters: [{{name: shop, cluster: {{server: 'http://{}'}}}}]\n\
         contexts: [{{name: shop, context: {{cluster: shop, user: nobody}}}}]\n\
         users: [{{name: nobody, user: {{}}}}]\n",
        server.address
    ));
    let Ok(kubectl) = Kubectl::find(&world.platform, &world.environment, None) else {
        let must = std::env::var_os("GITHUB_ACTIONS").is_some() && !cfg!(target_os = "macos");
        assert!(!must, "there is no kubectl on this machine");
        eprintln!("not tried: there is no kubectl");
        return None;
    };
    let proxy = world.open(&kubectl, "shop").expect("kubectl makes a socket");
    Some((world, server, proxy))
}

fn connect(socket: &Path) -> std::io::Result<Socket> {
    let stream = Socket::new(Domain::UNIX, Type::STREAM, None)?;
    stream.connect(&SockAddr::unix(socket)?)?;
    stream.set_read_timeout(Some(Duration::from_secs(20)))?;
    Ok(stream)
}

/// The status it answers with.
fn ask(socket: &Path, method: &str, path: &str, host: &str) -> u16 {
    let mut stream = connect(socket).expect("the socket takes a connection");
    let request = format!(
        "{method} {path} HTTP/1.1\r\nHost: {host}\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
    );
    stream.write_all(request.as_bytes()).unwrap();
    let mut answer = String::new();
    // It may close before it read all that it refuses.
    let _ = stream.read_to_string(&mut answer);
    let status = answer.split(' ').nth(1).and_then(|status| status.parse().ok());
    status.unwrap_or_else(|| panic!("{method} {path}: {answer:?}"))
}

#[test]
fn only_reading_goes_through_and_never_into_what_runs_there() {
    let Some((_world, server, proxy)) = proxy() else { return };
    let socket = proxy.socket().to_owned();
    let pods = "/api/v1/namespaces/shop/pods";
    assert_eq!(ask(&socket, "GET", pods, "localhost"), 200);
    assert_eq!(server.asked(), [format!("GET {pods}")]);

    let writes = [
        "POST", "PUT", "PATCH", "DELETE", "OPTIONS", "HEAD", "post", "Delete", "PROPFIND", "GETS",
        "G", "GE",
    ];
    for method in writes {
        assert_eq!(ask(&socket, method, pods, "localhost"), 403, "{method}");
    }
    for inside in [
        "/api/v1/namespaces/shop/pods/cart/exec?command=sh",
        "/api/v1/namespaces/shop/pods/cart/attach",
        "/api/v1/namespaces/shop/pods/cart/portforward",
        "/api/v1/namespaces/shop/pods/cart:80/proxy/",
        "/api/v1/namespaces/shop/pods/a%2Fb/exec",
        "/api/v1/namespaces/shop/pods/cart/%65xec",
        "/api/v1/namespaces/shop/services/cart:80/proxy/",
        "/api/v1/nodes/one/proxy/stats/summary",
        "/apis/subresources.kubevirt.io/v1/namespaces/shop/virtualmachineinstances/a/console",
    ] {
        assert_eq!(ask(&socket, "GET", inside, "localhost"), 403, "{inside}");
    }
    for around in
        ["//api/v1/namespaces/shop/pods/cart/exec", "/api/v1/namespaces/shop/pods/cart/./exec"]
    {
        assert!(!(200..300).contains(&ask(&socket, "GET", around, "localhost")), "{around}");
    }
    for host in ["shop.example", "127.0.0.1", "localhost.shop.example"] {
        assert_eq!(ask(&socket, "GET", pods, host), 403, "{host}");
    }
    assert_eq!(server.asked().len(), 1, "{:?}", server.asked());

    assert!(proxy.is_running());
    drop(proxy);
    assert!(!socket.exists() && std::fs::symlink_metadata(&socket).is_err(), "it is removed");
    assert!(connect(&socket).is_err());
}

/// Whoever may write to a socket's file may connect: that is what Windows is
/// documented to ask, and what a folder of the person's own rests on.
#[cfg(windows)]
#[test]
fn a_socket_is_its_files_to_open_and_the_file_is_the_persons() {
    let Some((_world, _server, proxy)) = proxy() else { return };
    let socket = proxy.socket();
    // `/L`: the file itself, which can't be opened as others can.
    let icacls = |arguments: &[&str]| {
        let mut icacls = std::process::Command::new("icacls");
        let run = icacls.arg(socket).args(arguments).arg("/L").output().unwrap();
        let said = String::from_utf8_lossy(&run.stdout).into_owned();
        assert!(
            run.status.success(),
            "{arguments:?}: {said}{}",
            String::from_utf8_lossy(&run.stderr)
        );
        said
    };
    // By their numbers: the names are in the system's language.
    let list = socket.with_extension("acl");
    icacls(&["/save", list.to_str().unwrap()]);
    let bytes = std::fs::read(&list).unwrap();
    let units = bytes.as_chunks().0.iter().map(|pair| u16::from_le_bytes(*pair));
    let rights: String = char::decode_utf16(units).map(|letter| letter.unwrap_or('?')).collect();
    eprintln!("{}: {rights}", socket.display());
    for everybody in [";WD)", ";BU)", ";AU)", ";IU)", ";BG)", ";AN)", ";AC)"] {
        assert!(!rights.contains(everybody), "{everybody} may open it: {rights}");
    }

    assert_eq!(ask(socket, "GET", "/version", "localhost"), 200);
    icacls(&["/deny", "*S-1-1-0:(WD)"]);
    let refused =
        connect(socket).map(|_| ()).expect_err("whoever may not write connects all the same");
    assert_eq!(refused.kind(), std::io::ErrorKind::PermissionDenied, "{refused}");
    icacls(&["/remove:d", "*S-1-1-0"]);
    assert_eq!(ask(socket, "GET", "/version", "localhost"), 200);
}

/// `overterm-net` has no unix sockets on Windows, because tokio has none. A socket
/// is a socket there, whatever its address: if mio, which tokio waits with, takes
/// this one for TCP's, tokio does.
#[cfg(windows)]
#[test]
fn such_a_socket_can_be_waited_for_as_if_it_were_tcp() {
    use mio::{Events, Interest, Poll, Token};
    use std::io::ErrorKind;
    let Some((_world, _server, proxy)) = proxy() else { return };
    let stream = connect(proxy.socket()).unwrap();
    stream.set_nonblocking(true).unwrap();
    let mut stream = mio::net::TcpStream::from_std(stream.into());
    let mut poll = Poll::new().unwrap();
    poll.registry().register(&mut stream, Token(0), Interest::READABLE).unwrap();
    let request = b"GET /version HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n";
    stream.write_all(request).unwrap();
    let (mut events, mut answer) = (Events::with_capacity(8), Vec::new());
    let is_whole = loop {
        poll.poll(&mut events, Some(Duration::from_secs(20))).unwrap();
        if events.is_empty() {
            break false;
        }
        match stream.read_to_end(&mut answer) {
            Ok(_) => break true,
            Err(error) if error.kind() == ErrorKind::WouldBlock => {}
            Err(error) => panic!("{error}"),
        }
    };
    let answer = String::from_utf8_lossy(&answer);
    assert!(is_whole, "nothing is heard of it in 20 s: {answer:?}");
    assert!(answer.starts_with("HTTP/1.1 200") && answer.ends_with("{}"), "{answer:?}");
}
