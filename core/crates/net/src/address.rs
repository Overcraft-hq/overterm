//! Where a server is.

use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;

/// Says where a socket is, asked at every connection: Docker's context may
/// move it while the app runs, a remote engine's ssh forward may have to be
/// opened again. It may block (on a thread of its own); its error is said as
/// it is, so it says what was tried.
pub type Finder = Arc<dyn Fn() -> std::io::Result<PathBuf> + Send + Sync>;

/// A server's place.
#[derive(Clone)]
pub enum Address {
    /// Plain TCP.
    Tcp { host: String, port: u16 },
    /// TLS over TCP, the system's certificates trusted.
    Tls { host: String, port: u16 },
    /// TLS over TCP, the certificate checked as `config` says and for `name`
    /// (a database's own name, where `host` is a tunnel's local end). ALPN
    /// asks for HTTP/1.1 when `config` asks for nothing.
    TlsWith { host: String, port: u16, name: String, config: Arc<rustls::ClientConfig> },
    /// A unix socket's path.
    Unix(PathBuf),
    /// A unix socket found when connecting.
    Found(Finder),
    /// A Windows named pipe, `\\.\pipe\docker_engine`: Docker's on Windows.
    /// Elsewhere there are none, and connecting says so.
    Pipe(String),
}

impl fmt::Debug for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_string())
    }
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Address::Tcp { host, port } => write!(f, "{host}:{port}"),
            Address::Tls { host, port } | Address::TlsWith { host, port, .. } => {
                write!(f, "https://{host}:{port}")
            }
            Address::Unix(path) => write!(f, "{}", path.display()),
            Address::Found(_) => f.write_str("the socket found when connecting"),
            Address::Pipe(path) => f.write_str(path),
        }
    }
}
