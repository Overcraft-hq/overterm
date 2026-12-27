//! Whether a port is taken, whoever has it: only by trying to have it can
//! another user's listener be told on macOS without asking `nettop`.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use rustix::io::Errno;
use rustix::net::{AddressFamily, SocketType, bind, socket, sockopt};

use super::calls;
use crate::sockets::Protocol;

/// Each address by itself: a listener on one is met only there. Nothing
/// listens, so no firewall asks the person.
pub fn is_taken(port: u16, protocol: Protocol) -> bool {
    let usual: [IpAddr; 4] = [
        Ipv4Addr::UNSPECIFIED.into(),
        Ipv4Addr::LOCALHOST.into(),
        Ipv6Addr::UNSPECIFIED.into(),
        Ipv6Addr::LOCALHOST.into(),
    ];
    let usual = usual.map(|address| SocketAddr::new(address, 0)).into_iter();
    usual.chain(calls::addresses()).any(|address| is_refused(with_port(address, port), protocol))
}

fn with_port(mut address: SocketAddr, port: u16) -> SocketAddr {
    address.set_port(port);
    address
}

fn is_refused(address: SocketAddr, protocol: Protocol) -> bool {
    let family = if address.is_ipv4() { AddressFamily::INET } else { AddressFamily::INET6 };
    let kind = match protocol {
        Protocol::Tcp => SocketType::STREAM,
        Protocol::Udp => SocketType::DGRAM,
    };
    // A family that this computer doesn't have holds nothing.
    let Ok(socket) = socket(family, kind, None) else { return false };
    // One that was closed a moment ago doesn't count.
    let _ = sockopt::set_socket_reuseaddr(&socket, true);
    if address.is_ipv6() {
        // Else it would stand for IPv4 too, which is tried by itself.
        let _ = sockopt::set_ipv6_v6only(&socket, true);
    }
    bind(&socket, &address) == Err(Errno::ADDRINUSE)
}

#[cfg(test)]
mod tests {
    use std::net::{TcpListener, UdpSocket};

    use super::*;
    use crate::system::child::eventually;

    #[test]
    fn a_port_is_taken_on_whichever_address_it_is() {
        for address in ["127.0.0.1:0", "0.0.0.0:0", "[::1]:0", "[::]:0"] {
            let listener = TcpListener::bind(address).unwrap();
            let port = listener.local_addr().unwrap().port();
            assert!(is_taken(port, Protocol::Tcp), "{address}");
            drop(listener);
            // A program that another test starts just now has it for a moment.
            assert!(eventually(|| !is_taken(port, Protocol::Tcp)), "{address}");
        }
        let udp = UdpSocket::bind("127.0.0.1:0").unwrap();
        assert!(is_taken(udp.local_addr().unwrap().port(), Protocol::Udp));
        // On an interface's address alone.
        for address in calls::addresses() {
            let Ok(listener) = TcpListener::bind(address) else { continue };
            let port = listener.local_addr().unwrap().port();
            assert!(is_taken(port, Protocol::Tcp), "{address}");
        }
    }
}
