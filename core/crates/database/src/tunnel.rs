//! A database behind a bastion: the system's ssh forwarding a local port to it
//! (`ssh -N -L`), so whatever the person's `~/.ssh/config`, keys and agent
//! already do for that host works here too. The driver connects to the local
//! end; TLS still checks the database's own name. Swift's `SSHTunnel`.
//!
//! A password or a key's passphrase comes from the keychain and reaches ssh
//! through `SSH_ASKPASS` — a script that prints a variable set for that one
//! process; nothing secret is written to disk. Without one, ssh may not ask at
//! all (`BatchMode`): a prompt nobody can answer would hang the connection.
//!
//! The arguments are pure and held to Swift's; the rest is tested against a
//! stand-in ssh, never the person's, their `~/.ssh` or a real host.

use std::collections::BTreeMap;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpListener};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use overterm_platform::process::{
    Cancel, Command, Environment, Processes, Ready, Service, ServiceError, ServiceStart,
};

use crate::connection::Connection;
use crate::result::DatabaseError;

/// The system's ssh.
pub const SSH: &str = "/usr/bin/ssh";

/// How long the local end may take to take connections.
const OPEN: Duration = Duration::from_secs(20);

/// What a test adds to keep its hosts and keys out of `~/.ssh`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TestOptions {
    /// `UserKnownHostsFile`.
    pub known_hosts: Option<PathBuf>,
    /// `-F`, `-i`…, before the destination.
    pub options: Vec<String>,
}

/// The `ControlPath` its ssh is given: `<folder>/ot-run-<pid>-<start36>/db-<id>`,
/// a path nothing creates. With `ControlMaster=no` ssh only tries it as a
/// client of a master, finds none and connects itself — and a ControlMaster in
/// the person's config can't make the tunnel a passing client of another
/// connection. Its argv names the run that started it (`run_folder`, from
/// `overterm_activity::origin::tunnel_folder`): ssh hides its environment.
///
/// ssh doesn't check who made a master's socket, and the path is built from a
/// pid and a start anyone can read: so `folder` is the system's own temporary
/// folder for this user (never `$TMPDIR`, which a shell can point at /tmp), and
/// only while it is a folder of this user's alone — else `none`, as where the
/// path wouldn't fit a unix socket's 104 bytes or holds a character ssh
/// expands.
pub fn control_path(connection: &str, run_folder: &str, folder: Option<&Path>) -> String {
    let Some(folder) = folder.filter(|folder| is_private_folder(folder)) else {
        return "none".into();
    };
    let id: String = connection.to_lowercase().chars().take(8).collect();
    let path = folder.join(run_folder).join(format!("db-{id}"));
    let path = path.to_string_lossy();
    if path.len() >= 104 || !path.starts_with('/') || path.contains('%') || path.contains(' ') {
        return "none".into();
    }
    path.into_owned()
}

/// Whether `path` is a folder — itself, not a link — of this user's that
/// nobody else may use.
fn is_private_folder(path: &Path) -> bool {
    let is_folder = path.symlink_metadata().is_ok_and(|it| it.is_dir());
    is_folder && overterm_platform::is_ours_alone(path).unwrap_or(false)
}

/// `~/…` as the person's home makes it.
fn expanding_tilde(path: &str, home: &Path) -> String {
    if path == "~" {
        return home.to_string_lossy().into_owned();
    }
    match path.strip_prefix("~/") {
        Some(rest) => home.join(rest).to_string_lossy().into_owned(),
        None => path.to_owned(),
    }
}

/// The arguments for a tunnel to `connection` from `local_port` — pure.
pub fn arguments(
    connection: &Connection,
    local_port: u16,
    batch: bool,
    control_path: &str,
    home: &Path,
    test: &TestOptions,
) -> Vec<String> {
    let target = if connection.host.contains(':') {
        format!("[{}]", connection.host)
    } else {
        connection.host.clone()
    };
    let port =
        connection.port.or_else(|| connection.kind.default_port().map(i64::from)).unwrap_or(0);
    let mut words: Vec<String> = [
        "-N",
        "-T",
        "-o",
        "ExitOnForwardFailure=yes",
        "-o",
        "ServerAliveInterval=30",
        "-o",
        "ServerAliveCountMax=3",
        "-o",
        "ConnectTimeout=15",
        // A host seen for the first time is remembered, as `ssh` asks a person
        // to; a changed key is still refused.
        "-o",
        "StrictHostKeyChecking=accept-new",
        "-o",
    ]
    .map(str::to_owned)
    .into();
    words.push(format!("BatchMode={}", if batch { "yes" } else { "no" }));
    // Its own connection, and its run named in its argv (`control_path`).
    words.extend(["-o", "ControlMaster=no", "-o"].map(str::to_owned));
    words.push(format!("ControlPath={control_path}"));
    words.push("-L".into());
    words.push(format!("127.0.0.1:{local_port}:{target}:{port}"));
    if let Some(file) = &test.known_hosts {
        words.push("-o".into());
        words.push(format!("UserKnownHostsFile={}", file.display()));
    }
    if let Some(port) = connection.ssh_port.filter(|port| *port != 22) {
        words.push("-p".into());
        words.push(port.to_string());
    }
    if !connection.ssh_key_file.is_empty() {
        words.push("-i".into());
        words.push(expanding_tilde(&connection.ssh_key_file, home));
    }
    if !connection.ssh_user.is_empty() {
        words.push("-l".into());
        words.push(connection.ssh_user.clone());
    }
    words.extend(test.options.iter().cloned());
    words.push(connection.ssh_host.clone());
    words
}

/// Swift's `.newlines`, which `\r\n` is one of: ssh ends its lines so.
fn is_newline(it: char) -> bool {
    matches!(it, '\n' | '\r' | '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// Why ssh failed, as it said it last, its notices left out.
pub fn failure(stderr: &str, fallback: &str) -> String {
    let line = stderr
        .split(is_newline)
        .map(|line| line.trim_matches(|it: char| it.is_whitespace() && !is_newline(it)))
        .rfind(|line| !line.is_empty() && !line.starts_with("Warning: Permanently added"));
    format!("SSH: {}", line.unwrap_or(fallback))
}

/// The askpass script: it prints the variable, and holds no secret itself.
pub const ASKPASS: &str = "#!/bin/sh\nprintf '%s\\n' \"$OVERTERM_SSH_SECRET\"\n";

/// How the system's ssh is started here.
#[derive(Clone, Debug)]
pub struct Ssh {
    program: PathBuf,
    environment: Environment,
    home: PathBuf,
    scripts: PathBuf,
    control_folder: Option<PathBuf>,
    run_folder: String,
    test: TestOptions,
}

impl Ssh {
    /// The system's ssh with `environment` (the app's, marked as this run's),
    /// started in `home`. `scripts` is a folder of this user's alone, for the
    /// askpass script; `control_folder` and `run_folder` make its
    /// [`control_path`].
    pub fn new(
        environment: Environment,
        home: impl Into<PathBuf>,
        scripts: impl Into<PathBuf>,
        control_folder: Option<PathBuf>,
        run_folder: impl Into<String>,
    ) -> Ssh {
        Ssh {
            program: PathBuf::from(SSH),
            environment,
            home: home.into(),
            scripts: scripts.into(),
            control_folder,
            run_folder: run_folder.into(),
            test: TestOptions::default(),
        }
    }

    /// Another program in ssh's place: a test's stand-in.
    #[must_use]
    pub fn program(mut self, program: impl Into<PathBuf>) -> Ssh {
        self.program = program.into();
        self
    }

    /// A test's options, which keep its hosts and keys out of `~/.ssh`.
    #[must_use]
    pub fn test_options(mut self, test: TestOptions) -> Ssh {
        self.test = test;
        self
    }

    /// The arguments it would start ssh with.
    pub fn arguments(&self, connection: &Connection, local_port: u16, batch: bool) -> Vec<String> {
        let control =
            control_path(&connection.id, &self.run_folder, self.control_folder.as_deref());
        arguments(connection, local_port, batch, &control, &self.home, &self.test)
    }

    /// Opens it, and returns once the local end takes connections — or what
    /// ssh said. Blocks.
    pub fn open(
        &self,
        processes: &Processes,
        connection: &Connection,
        secret: Option<&str>,
        cancel: &Cancel,
    ) -> Result<Tunnel, DatabaseError> {
        let port = free_port()?;
        let mut environment = self.environment.clone();
        if let Some(secret) = secret {
            let script = self.askpass()?;
            environment.set("SSH_ASKPASS", script);
            environment.set("SSH_ASKPASS_REQUIRE", "force");
            if environment.get("DISPLAY").is_none() {
                environment.set("DISPLAY", ":0");
            }
            environment.set("OVERTERM_SSH_SECRET", secret);
        }
        let command = Command::new(&self.program, environment)
            .args(self.arguments(connection, port, secret.is_none()))
            .directory(&self.home);
        let start = ServiceStart {
            command,
            ready: Ready::Tcp(SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port))),
            timeout: OPEN,
            removing: Vec::new(),
        };
        let service = Service::start(processes, start, cancel).map_err(|error| match error {
            ServiceError::Process(error) => {
                DatabaseError::failed(format!("ssh couldn't start: {error}"))
            }
            ServiceError::Ended { exit, said } => {
                DatabaseError::failed(failure(&said, &format!("ssh exited ({exit}).")))
            }
            ServiceError::NotReady { .. } => DatabaseError::failed(format!(
                "SSH: {} didn't open the tunnel in 20 seconds.",
                connection.ssh_host
            )),
        })?;
        Ok(Tunnel {
            local_port: port,
            name: connection.name.clone(),
            connection: connection.id.clone(),
            service,
        })
    }

    /// The askpass script, written again whenever it has been cleared away.
    fn askpass(&self) -> Result<PathBuf, DatabaseError> {
        let path = self.scripts.join("ssh-askpass.sh");
        write_script(&path).map_err(|error| {
            DatabaseError::failed(format!("ssh's password couldn't be handed over: {error}"))
        })?;
        Ok(path)
    }
}

#[cfg(unix)]
fn write_script(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    if std::fs::read_to_string(path).ok().as_deref() != Some(ASKPASS) {
        std::fs::write(path, ASKPASS)?;
    }
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))
}

#[cfg(not(unix))]
fn write_script(_: &Path) -> std::io::Result<()> {
    Err(std::io::Error::new(std::io::ErrorKind::Unsupported, "not on this system yet"))
}

/// A port nobody is listening on, from the system.
fn free_port() -> Result<u16, DatabaseError> {
    let refused = |_| DatabaseError::failed("No local port for the tunnel.");
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(refused)?;
    Ok(listener.local_addr().map_err(refused)?.port())
}

/// One tunnel: its ssh, ended when it is closed or dropped.
#[derive(Debug)]
pub struct Tunnel {
    local_port: u16,
    name: String,
    connection: String,
    service: Service,
}

impl Tunnel {
    /// Where the driver connects: 127.0.0.1 at this port.
    pub fn local_port(&self) -> u16 {
        self.local_port
    }

    /// The connection's name: what Activity's Listening calls its port.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The connection's id: what Activity's Disconnect closes.
    pub fn connection(&self) -> &str {
        &self.connection
    }

    pub fn is_open(&self) -> bool {
        self.service.is_running()
    }

    pub fn pid(&self) -> u32 {
        self.service.child().id().pid()
    }

    pub fn close(&self) {
        self.service.close();
    }
}

/// A tunnel open now, as Activity's Listening names its port's owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub pid: u32,
    pub port: u16,
    pub name: String,
    pub connection: String,
}

/// Every tunnel the app has open: listed for Activity, and closed when the app
/// quits — or each ssh would outlive it.
#[derive(Clone, Debug, Default)]
pub struct Tunnels(Arc<Mutex<BTreeMap<u64, Arc<Tunnel>>>>);

/// One tunnel kept in [`Tunnels`]; closes it when dropped.
#[derive(Debug)]
pub struct Kept {
    key: u64,
    tunnel: Arc<Tunnel>,
    tunnels: Tunnels,
}

impl Kept {
    pub fn tunnel(&self) -> &Tunnel {
        &self.tunnel
    }
}

impl Drop for Kept {
    fn drop(&mut self) {
        self.tunnels.lock().remove(&self.key);
        self.tunnel.close();
    }
}

impl Tunnels {
    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeMap<u64, Arc<Tunnel>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Keeps `tunnel` until what is returned is dropped.
    pub fn keep(&self, tunnel: Tunnel) -> Kept {
        let tunnel = Arc::new(tunnel);
        let mut open = self.lock();
        let key = open.last_key_value().map_or(0, |(key, _)| key + 1);
        open.insert(key, tunnel.clone());
        Kept { key, tunnel, tunnels: self.clone() }
    }

    /// The tunnels whose ssh still runs.
    pub fn listed(&self) -> Vec<Listed> {
        self.lock()
            .values()
            .filter(|tunnel| tunnel.is_open())
            .map(|tunnel| Listed {
                pid: tunnel.pid(),
                port: tunnel.local_port,
                name: tunnel.name.clone(),
                connection: tunnel.connection.clone(),
            })
            .collect()
    }

    /// Closes every one, when the app quits.
    pub fn close_all(&self) {
        let open: Vec<Arc<Tunnel>> = self.lock().values().cloned().collect();
        for tunnel in open {
            tunnel.close();
        }
    }
}

/// `connection` as its driver opens it through a tunnel at `local_port`: the
/// tunnel's local end, and the name TLS checks still the database's own.
/// Returns that name.
pub fn through(connection: &Connection, local_port: u16) -> (Connection, String) {
    let mut local = connection.clone();
    local.host = "127.0.0.1".into();
    local.port = Some(i64::from(local_port));
    (local, connection.host.clone())
}
