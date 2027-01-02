//! A remote engine, reached the way the Database client reaches a bastion:
//! the system's ssh, forwarding a socket on this computer to the engine's on
//! the host (`-L local.sock:/var/run/docker.sock`). The transport talks to
//! that socket as it does to a local engine ([`overterm_net::Address::Found`]),
//! and one ssh carries every request and stream.
//!
//! The person's `~/.ssh/config`, keys and agent do for it what they do for
//! `docker -H ssh://`; nothing is asked (`BatchMode`) — a prompt nobody can
//! answer would hang it. Swift's `DockerSSHForward` and `DockerSSHForwards`.
//!
//! The pure parts (the arguments, what is read of ssh's answers) are held to
//! the Swift app's answers; the rest is tested against a stand-in ssh, never
//! the person's.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use overterm_platform::process::{
    Cancel, Command, Environment, Exit, Pool, Pooled, ProcessError, Processes, Ready, Run, Service,
    ServiceError, ServiceStart,
};
use sha2::{Digest, Sha256};

use crate::endpoint::SshTarget;
use crate::engine::DockerError;

/// The system's ssh.
pub const SSH: &str = "/usr/bin/ssh";

/// Where the engine's socket is on a host whose `docker` doesn't say.
pub const DEFAULT_REMOTE_SOCKET: &str = "/var/run/docker.sock";

/// How long the host's `docker` may take to say where its engine is.
const QUERY: Duration = Duration::from_secs(25);
/// How long the forward may take to take connections.
const OPEN: Duration = Duration::from_secs(20);
/// `ssh -G` connects nowhere.
const CONFIG: Duration = Duration::from_secs(5);

/// What every ssh here is told: its own connection (a `ControlMaster` in the
/// person's config would make the forward a passing client), no prompts, a
/// new host remembered as `ssh` asks a person to — a changed key is still
/// refused. `options` are a test's (`-F`, `-i`, `UserKnownHostsFile`), before
/// the destination.
pub fn common(options: &[String]) -> Vec<String> {
    let mut words: Vec<String> = [
        "-o",
        "BatchMode=yes",
        "-o",
        "ConnectTimeout=15",
        "-o",
        "StrictHostKeyChecking=accept-new",
        "-o",
        "ControlMaster=no",
        "-o",
        "ControlPath=none",
    ]
    .map(str::to_owned)
    .into();
    words.extend_from_slice(options);
    words
}

/// The forward's arguments.
pub fn arguments(target: &SshTarget, local: &str, remote: &str, options: &[String]) -> Vec<String> {
    let mut words = vec!["-N".to_owned(), "-T".to_owned()];
    words.extend(common(options));
    words.extend(
        [
            "-o",
            "ExitOnForwardFailure=yes",
            "-o",
            "ServerAliveInterval=30",
            "-o",
            "ServerAliveCountMax=3",
            // A socket left by an ssh that died is replaced, not refused.
            "-o",
            "StreamLocalBindUnlink=yes",
            "-o",
            "StreamLocalBindMask=0177",
            "-L",
        ]
        .map(str::to_owned),
    );
    words.push(format!("{local}:{remote}"));
    words.extend(target.destination());
    words
}

/// What asks the host's `docker` where its engine is — the context
/// `docker system dial-stdio` would use, which is what the CLI runs there.
pub fn socket_query(target: &SshTarget, options: &[String]) -> Vec<String> {
    let mut words = vec!["-T".to_owned()];
    words.extend(common(options));
    words.extend(target.destination());
    words.push("docker context inspect --format '{{.Endpoints.docker.Host}}'".to_owned());
    words
}

/// Swift's `.newlines`, which `\r\n` is one of.
fn is_newline(it: char) -> bool {
    matches!(it, '\n' | '\r' | '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// Swift's `.whitespaces`: a line's own spaces, not its end.
fn trim_spaces(text: &str) -> &str {
    text.trim_matches(|it: char| it.is_whitespace() && !is_newline(it))
}

/// The engine's socket from the socket query's answer; None for anything
/// not a unix socket.
pub fn remote_socket_from_output(output: &str) -> Option<String> {
    let line = output.split(is_newline).rfind(|it| !it.is_empty()).map(trim_spaces).unwrap_or("");
    let path = line.strip_prefix("unix://")?;
    (!path.is_empty()).then(|| path.to_owned())
}

/// The host's real name from `ssh -G`'s answer: where its published ports are.
pub fn host_name_from_config(output: &str) -> Option<String> {
    let line = output.split(is_newline).find(|it| it.starts_with("hostname "))?;
    let name = trim_spaces(&line["hostname ".len()..]);
    (!name.is_empty()).then(|| name.to_owned())
}

/// ssh's last word, its notices left out. ssh ends its lines with `\r\n`.
pub fn said(text: &str, fallback: &str) -> String {
    text.split(is_newline)
        .map(trim_spaces)
        .rfind(|it| !it.is_empty() && !it.starts_with("Warning: Permanently added"))
        .unwrap_or(fallback)
        .to_owned()
}

/// A short key for a host, for the local end's name: a unix socket's path is
/// 104 bytes at most.
pub fn key(target: &SshTarget) -> String {
    let digest = Sha256::digest(target.url().as_bytes());
    digest[..4].iter().map(|it| format!("{it:02x}")).collect()
}

type Name = Arc<dyn Fn(&str) -> String + Send + Sync>;

/// How the system's ssh is started here.
#[derive(Clone)]
pub struct Ssh {
    program: PathBuf,
    environment: Environment,
    options: Vec<String>,
    home: PathBuf,
    folder: PathBuf,
    name: Name,
}

impl Ssh {
    /// The system's ssh, with `environment`, started in `home`, its local ends
    /// in `folder` (this person's alone: the engine is root on the host).
    /// `name` names a local end from a host's [`key`]: the app's says the run
    /// (`overterm_activity::origin::docker_socket`), since ssh hides its
    /// environment and this is how a forward a crashed run left is known.
    pub fn new(
        environment: Environment,
        home: impl Into<PathBuf>,
        folder: impl Into<PathBuf>,
        name: impl Fn(&str) -> String + Send + Sync + 'static,
    ) -> Ssh {
        Ssh {
            program: PathBuf::from(SSH),
            environment,
            options: Vec::new(),
            home: home.into(),
            folder: folder.into(),
            name: Arc::new(name),
        }
    }

    /// Another program in ssh's place: a test's stand-in.
    pub fn program(mut self, program: impl Into<PathBuf>) -> Ssh {
        self.program = program.into();
        self
    }

    /// A test's options, which keep its hosts and keys out of `~/.ssh`.
    pub fn options(mut self, options: Vec<String>) -> Ssh {
        self.options = options;
        self
    }

    /// The local end for `target`.
    pub fn local_socket(&self, target: &SshTarget) -> PathBuf {
        self.folder.join((self.name)(&key(target)))
    }

    fn command(&self, arguments: Vec<String>) -> Command {
        Command::new(&self.program, self.environment.clone()).args(arguments).directory(&self.home)
    }

    fn run(
        &self,
        processes: &Processes,
        arguments: Vec<String>,
        timeout: Duration,
        cancel: &Cancel,
    ) -> Result<(Exit, String, String), ProcessError> {
        let run = Run::new(self.command(arguments)).timeout(Some(timeout));
        let finished = processes.run(run, cancel)?;
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
        Ok((finished.exit, text(&finished.stdout), text(&finished.stderr)))
    }

    /// Where the engine's socket is on the host: the target's own path, else
    /// what its `docker` says, else the usual place. ssh's own failure (it
    /// exits 255: no route, a refused key) is the answer — the forward would
    /// fail the same way, after another wait.
    pub fn remote_socket(
        &self,
        processes: &Processes,
        target: &SshTarget,
        cancel: &Cancel,
    ) -> Result<String, DockerError> {
        if let Some(socket) = &target.socket {
            return Ok(socket.clone());
        }
        let arguments = socket_query(target, &self.options);
        match self.run(processes, arguments, QUERY, cancel) {
            Ok((Exit::Code(0), output, _)) => {
                Ok(remote_socket_from_output(&output)
                    .unwrap_or_else(|| DEFAULT_REMOTE_SOCKET.into()))
            }
            Ok((Exit::Code(255), _, stderr)) => Err(unreachable(&said(
                &stderr,
                &format!("{} didn't let Overterm in.", target.host),
            ))),
            Ok(_) => Ok(DEFAULT_REMOTE_SOCKET.to_owned()),
            Err(error) => Err(DockerError::new(0, format!("ssh couldn't start: {error}"))),
        }
    }

    /// The host's real name, as `~/.ssh/config` makes it (`ssh -G`, which
    /// connects nowhere): where its published ports are. None when ssh can't
    /// say.
    pub fn host_name(&self, processes: &Processes, target: &SshTarget) -> Option<String> {
        let mut arguments = vec!["-G".to_owned()];
        arguments.extend(self.options.iter().cloned());
        arguments.extend(target.destination());
        match self.run(processes, arguments, CONFIG, &Cancel::new()) {
            Ok((Exit::Code(0), output, _)) => host_name_from_config(&output),
            _ => None,
        }
    }

    /// Opens the forward to `target`, and returns once its local end takes
    /// connections — or what ssh said.
    pub fn open(
        &self,
        processes: &Processes,
        target: &SshTarget,
        cancel: &Cancel,
    ) -> Result<Forward, DockerError> {
        let remote = self.remote_socket(processes, target, cancel)?;
        let local = self.local_socket(target);
        let start = ServiceStart {
            command: self
                .command(arguments(target, &local.to_string_lossy(), &remote, &self.options))
                .purpose("the way to a remote Docker engine"),
            ready: Ready::Socket(local.clone()),
            timeout: OPEN,
            removing: vec![local.clone()],
        };
        let service = Service::start(processes, start, cancel).map_err(|error| match error {
            ServiceError::Process(error) => {
                DockerError::new(0, format!("ssh couldn't start: {error}"))
            }
            ServiceError::Ended { exit, said: stderr } => {
                unreachable(&said(&stderr, &format!("ssh exited ({exit}).")))
            }
            ServiceError::NotReady { .. } => DockerError::new(
                0,
                format!("SSH: {} didn't open the forward in 20 seconds.", target.host),
            ),
        })?;
        Ok(Forward { target: target.clone(), socket: local, service })
    }
}

fn unreachable(said: &str) -> DockerError {
    DockerError::new(0, format!("SSH: {said}"))
}

/// One forward: its ssh, which removes the local end when it is closed.
#[derive(Debug)]
pub struct Forward {
    target: SshTarget,
    socket: PathBuf,
    service: Service,
}

impl Forward {
    pub fn target(&self) -> &SshTarget {
        &self.target
    }

    /// The local end.
    pub fn socket(&self) -> &Path {
        &self.socket
    }

    pub fn is_open(&self) -> bool {
        self.service.is_running()
    }

    /// Why the host's end refused the last request, as ssh said it
    /// (`connect failed: Permission denied` — the person isn't in the docker
    /// group there): the local end takes the connection either way.
    pub fn refusal(&self) -> Option<String> {
        SshTarget::refusal(&self.service.stderr())
    }

    /// The ssh's pid, for the tests that see it ended.
    pub fn service(&self) -> &Service {
        &self.service
    }
}

impl Pooled for Forward {
    fn is_open(&self) -> bool {
        Forward::is_open(self)
    }

    fn close(&self) {
        self.service.close();
    }
}

/// One forward a host, opened by the first request and again when its ssh has
/// gone (the network changed, the computer slept); requests that come while
/// it opens wait for that one. Everything here blocks: a transport asks it on
/// a thread that may.
pub struct Forwards {
    processes: Processes,
    ssh: Ssh,
    pool: Pool<SshTarget, Forward>,
}

impl Forwards {
    pub fn new(processes: Processes, ssh: Ssh) -> Forwards {
        Forwards { processes, ssh, pool: Pool::new() }
    }

    pub fn ssh(&self) -> &Ssh {
        &self.ssh
    }

    /// The forward to `target`, opened if it isn't.
    pub fn forward(&self, target: &SshTarget) -> Result<Arc<Forward>, DockerError> {
        self.pool.get(target.clone(), || self.ssh.open(&self.processes, target, &Cancel::new()))
    }

    /// The local end of the forward to `target`.
    pub fn socket(&self, target: &SshTarget) -> Result<PathBuf, DockerError> {
        Ok(self.forward(target)?.socket.clone())
    }

    /// Why the host refused the last request, if a forward is open.
    pub fn refusal(&self, target: &SshTarget) -> Option<String> {
        self.pool.existing(target)?.refusal()
    }

    /// The host's real name ([`Ssh::host_name`]).
    pub fn host_name(&self, target: &SshTarget) -> Option<String> {
        self.ssh.host_name(&self.processes, target)
    }

    /// Closes the forward to `target`, when it is no longer the engine.
    pub fn close(&self, target: &SshTarget) {
        self.pool.close(target);
    }

    /// Every forward, when the app quits — or each ssh would outlive it.
    pub fn close_all(&self) {
        self.pool.close_all();
    }
}

impl std::fmt::Debug for Forwards {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Forwards").field("pool", &self.pool).finish_non_exhaustive()
    }
}
