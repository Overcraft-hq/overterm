//! Where a fake listens: the loopback, or a socket of the test's own.

use std::fmt;
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};

use overterm_platform::{Folder, Platform};

/// The longest name a socket may have in the runtime folder: its whole path
/// may be 103 bytes on macOS (docs/rust.md, The system goes through
/// `overterm-platform`).
pub const LONGEST_NAME: usize = 30;

/// Where a fake answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// 127.0.0.1, at a port the system picked.
    Loopback(SocketAddr),
    /// A unix socket in an isolated run's runtime folder.
    Socket(PathBuf),
}

impl Place {
    /// The port, on the loopback.
    pub fn port(&self) -> Option<u16> {
        match self {
            Place::Loopback(address) => Some(address.port()),
            Place::Socket(_) => None,
        }
    }

    /// The socket's path.
    pub fn socket(&self) -> Option<&Path> {
        match self {
            Place::Loopback(_) => None,
            Place::Socket(path) => Some(path),
        }
    }

    /// A connection to it, as a client of the test makes one.
    pub fn connect(&self) -> io::Result<Connection> {
        match self {
            Place::Loopback(address) => TcpStream::connect(address).map(Connection::Tcp),
            #[cfg(unix)]
            Place::Socket(path) => {
                std::os::unix::net::UnixStream::connect(path).map(Connection::Unix)
            }
            #[cfg(not(unix))]
            Place::Socket(_) => Err(unsupported()),
        }
    }
}

impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Place::Loopback(address) => write!(f, "{address}"),
            Place::Socket(path) => write!(f, "unix:{}", path.display()),
        }
    }
}

/// A place bound, not yet served: [`crate::serve::Server::start`] takes it.
pub struct Bound {
    pub(crate) place: Place,
    pub(crate) listener: Listener,
}

impl Bound {
    pub fn place(&self) -> &Place {
        &self.place
    }
}

pub(crate) enum Listener {
    Tcp(TcpListener),
    #[cfg(unix)]
    Unix(std::os::unix::net::UnixListener),
}

impl Listener {
    pub(crate) fn accept(&self) -> io::Result<Connection> {
        match self {
            Listener::Tcp(listener) => listener.accept().map(|(stream, _)| Connection::Tcp(stream)),
            #[cfg(unix)]
            Listener::Unix(listener) => {
                listener.accept().map(|(stream, _)| Connection::Unix(stream))
            }
        }
    }
}

/// On 127.0.0.1 at a port the system picks: never another address, so
/// nothing outside the computer reaches it.
pub fn on_loopback() -> io::Result<Bound> {
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let place = Place::Loopback(listener.local_addr()?);
    Ok(Bound { place, listener: Listener::Tcp(listener) })
}

/// On a unix socket called `name` in `platform`'s runtime folder, which must
/// be an isolated run's: a fake never listens among the person's own sockets.
/// A name of more than [`LONGEST_NAME`] bytes, or with a separator, is refused,
/// as is a socket already there.
#[cfg(unix)]
pub fn on_socket(platform: &Platform, name: &str) -> io::Result<Bound> {
    let path = socket_path(platform, name)?;
    let listener = std::os::unix::net::UnixListener::bind(&path)?;
    Ok(Bound { place: Place::Socket(path), listener: Listener::Unix(listener) })
}

/// Where [`on_socket`] puts `name`, the folder made. Also for a helper program
/// that binds the socket itself ([`crate::swift`]).
pub fn socket_path(platform: &Platform, name: &str) -> io::Result<PathBuf> {
    if !platform.is_isolated() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "a fake listens only in an isolated run's folder",
        ));
    }
    if name.is_empty()
        || name.len() > LONGEST_NAME
        || name.contains(['/', '\\'])
        || name == "."
        || name == ".."
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("a socket's name is one of at most {LONGEST_NAME} bytes: {name:?}"),
        ));
    }
    let folder = platform.folders().make(Folder::Runtime)?;
    Ok(folder.join(name))
}

#[cfg(not(unix))]
fn unsupported() -> io::Error {
    io::Error::new(io::ErrorKind::Unsupported, "this system has no unix sockets for a fake")
}

/// One connection, either way.
pub enum Connection {
    Tcp(TcpStream),
    #[cfg(unix)]
    Unix(std::os::unix::net::UnixStream),
}

impl Connection {
    /// Another handle on the same connection: one to read, one to write.
    pub fn try_clone(&self) -> io::Result<Connection> {
        match self {
            Connection::Tcp(stream) => stream.try_clone().map(Connection::Tcp),
            #[cfg(unix)]
            Connection::Unix(stream) => stream.try_clone().map(Connection::Unix),
        }
    }

    /// How long a read may wait; `None` for ever.
    pub fn set_read_timeout(&self, most: Option<std::time::Duration>) -> io::Result<()> {
        match self {
            Connection::Tcp(stream) => stream.set_read_timeout(most),
            #[cfg(unix)]
            Connection::Unix(stream) => stream.set_read_timeout(most),
        }
    }
}

impl Read for Connection {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        match self {
            Connection::Tcp(stream) => stream.read(buffer),
            #[cfg(unix)]
            Connection::Unix(stream) => stream.read(buffer),
        }
    }
}

impl Write for Connection {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        match self {
            Connection::Tcp(stream) => stream.write(bytes),
            #[cfg(unix)]
            Connection::Unix(stream) => stream.write(bytes),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Connection::Tcp(stream) => stream.flush(),
            #[cfg(unix)]
            Connection::Unix(stream) => stream.flush(),
        }
    }
}
