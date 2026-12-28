//! The Swift scenarios' Docker engine and Kubernetes API server, run on the Mac
//! as a program of their own (`swift build --product OvertermFakes`), for a
//! Rust test to reach until its area has a fake in Rust.
//!
//! It serves on a socket in an isolated run's runtime folder, says
//! `ready <socket>` (and `tcp <port>` when asked), and stops when its standard
//! input closes: dropping [`SwiftFake`] closes it, then ends the program if it
//! is still there. It starts empty, as the scenarios' fakes do.

use std::io::{self, BufRead, BufReader, PipeWriter, Read};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use overterm_platform::Platform;
use overterm_platform::process::{Child, Command, Processes, Stream};

use crate::place::socket_path;

/// How long it may take to say it is ready: a debug build's first start.
const READY_WITHIN: Duration = Duration::from_secs(30);

/// Which of the two.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Docker's Engine API (`FakeDockerEngine`).
    Docker,
    /// A Kubernetes API server (`FakeKubeAPI`).
    Kube,
}

impl Kind {
    fn word(self) -> &'static str {
        match self {
            Kind::Docker => "docker",
            Kind::Kube => "kube",
        }
    }
}

/// Where `swift build --product OvertermFakes` leaves it in this checkout.
pub fn program() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../.build/debug/OvertermFakes")
}

/// One running.
pub struct SwiftFake {
    child: Child,
    stdin: Option<PipeWriter>,
    socket: PathBuf,
    tcp: Option<u16>,
}

impl SwiftFake {
    /// Starts `program` serving `kind` on a socket in `platform`'s runtime
    /// folder (an isolated run's: refused otherwise), and on a port of the
    /// loopback too when `tcp`. Blocks until it says it is ready.
    pub fn start(
        processes: &Processes,
        platform: &Platform,
        program: &Path,
        kind: Kind,
        tcp: bool,
    ) -> io::Result<SwiftFake> {
        let socket = socket_path(platform, &format!("{}.sock", kind.word()))?;
        let mut command = Command::new(program, platform.environment())
            .arg(kind.word())
            .arg("--socket")
            .arg(&socket)
            .stdin(Stream::Piped)
            .stdout(Stream::Piped)
            .stderr(Stream::Piped);
        if tcp {
            command = command.arg("--tcp");
        }
        let mut child = processes.spawn(command).map_err(io::Error::other)?;
        let stdin = child.take_stdin();
        let said = Arc::new(Mutex::new(String::new()));
        if let Some(mut stderr) = child.take_stderr() {
            let said = said.clone();
            thread::spawn(move || {
                let mut text = String::new();
                let _ = stderr.read_to_string(&mut text);
                said.lock().unwrap_or_else(PoisonError::into_inner).push_str(&text);
            });
        }
        let stdout = child.take_stdout().ok_or_else(|| io::Error::other("no stdout"))?;
        let (lines, heard) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if lines.send(line).is_err() {
                    break;
                }
            }
        });
        let mut fake = SwiftFake { child, stdin, socket, tcp: None };
        let mut ready = false;
        while !ready || (tcp && fake.tcp.is_none()) {
            let Ok(line) = heard.recv_timeout(READY_WITHIN) else {
                // Dropped here, it is ended.
                let said = said.lock().unwrap_or_else(PoisonError::into_inner).clone();
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    format!("OvertermFakes said nothing of being ready: {}", said.trim()),
                ));
            };
            if line.strip_prefix("ready ").is_some() {
                ready = true;
            } else if let Some(port) = line.strip_prefix("tcp ") {
                fake.tcp = port.trim().parse().ok();
            }
        }
        Ok(fake)
    }

    /// The socket it serves on.
    pub fn socket(&self) -> &Path {
        &self.socket
    }

    /// Its port on the loopback, when it was asked for one.
    pub fn tcp_port(&self) -> Option<u16> {
        self.tcp
    }
}

impl Drop for SwiftFake {
    fn drop(&mut self) {
        // Its standard input closed, it stops by itself.
        drop(self.stdin.take());
        if self.child.wait_for(Duration::from_secs(2)).is_none() {
            self.child.close();
        }
        let _ = std::fs::remove_file(&self.socket);
    }
}
