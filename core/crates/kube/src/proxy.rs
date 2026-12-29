//! The way to a cluster, to its Prometheus, or for one request: a `kubectl proxy`, which signs in, and
//! which is asked at a socket.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use overterm_kube_rows::problem::{Problem, Why};
use overterm_net::Address;
use overterm_platform::process::{
    Cancel, ProcessError, Processes, Ready, Service, ServiceError, ServiceStart,
};
use overterm_platform::{Folder, Platform, is_ours_alone};

use crate::told::Lets;
use crate::{Context, Kubectl, Way, told};

/// How long `kubectl` may take to listen. It asks the cluster nothing for that.
const START: Duration = Duration::from_secs(20);

/// So many bytes may a socket's path have, without the zero after them. A longer one is no
/// address to the system, and `kubectl` would only say "invalid argument".
const LONGEST_PATH: usize = if cfg!(target_os = "macos") { 103 } else { 107 };

/// One that listens. It ends when this is dropped, and what it started with it: a
/// program that waits for a sign-in in a browser.
#[derive(Debug)]
pub struct Proxy {
    service: Service,
    socket: PathBuf,
}

impl Proxy {
    /// Starts one for `context` that lets that through, unless it is known beforehand that it
    /// can't sign in. Blocks until it listens.
    pub fn open(
        platform: &Platform,
        processes: &Processes,
        kubectl: &Kubectl,
        context: &Context,
        lets: Lets,
        cancel: &Cancel,
    ) -> Result<Self, Problem> {
        let folder = platform.folders();
        let made = folder.make(Folder::Runtime).map_err(|error| match error.kind() {
            ErrorKind::PermissionDenied => open_to_others(folder.path(Folder::Runtime)),
            _ => Problem::NotStarted(Some(Why::NotAllowed)),
        })?;
        Self::open_in(&made, processes, kubectl, context, lets, cancel)
    }

    fn open_in(
        folder: &Path,
        processes: &Processes,
        kubectl: &Kubectl,
        context: &Context,
        lets: Lets,
        cancel: &Cancel,
    ) -> Result<Self, Problem> {
        let socket = socket(folder);
        // On Windows too this is its length in UTF-8, as it is in the address.
        if socket.as_os_str().as_encoded_bytes().len() > LONGEST_PATH {
            let folder = folder.display().to_string();
            return Err(Problem::PathTooLong { folder, most: LONGEST_PATH });
        }
        let start = ServiceStart {
            command: kubectl
                .command(context, told::proxy(&socket, lets))?
                .purpose(format!("the way to the cluster of “{}”", context.name)),
            ready: Ready::line(told::is_ready),
            timeout: START,
            removing: vec![socket.clone()],
        };
        let service = Service::start(processes, start, cancel).map_err(|error| match error {
            ServiceError::Ended { said, .. } => Problem::of_start(&said),
            ServiceError::NotReady { .. } => Problem::NotStarted(Some(Why::TookTooLong)),
            ServiceError::Process(ProcessError::Cancelled) => Problem::Closed,
            ServiceError::Process(_) => Problem::NotStarted(None),
        })?;
        let proxy = Self { service, socket };
        // Whoever may write to the socket's file can connect, and on Windows it has
        // the rights that the folder hands down. Nothing was asked by it yet, and it
        // ends here if it isn't this person's alone.
        match is_ours_alone(&proxy.socket) {
            Ok(true) => Ok(proxy),
            Err(error) if error.kind() == ErrorKind::NotFound => Err(Problem::NotStarted(None)),
            _ => Err(open_to_others(folder)),
        }
    }

    pub fn socket(&self) -> &Path {
        &self.socket
    }
}

impl Way for Proxy {
    fn address(&self) -> Address {
        Address::Unix(self.socket.clone())
    }

    fn is_running(&self) -> bool {
        self.service.is_running()
    }

    fn printed(&self) -> u64 {
        self.service.stderr_length()
    }

    fn printed_since(&self, length: u64) -> String {
        self.service.stderr_since(length)
    }

    fn close(&self) {
        self.service.close();
    }
}

fn open_to_others(folder: &Path) -> Problem {
    Problem::OpenToOthers { folder: folder.display().to_string() }
}

/// Where the next one is to listen in `folder`, which is this person's alone:
/// whoever can open it is them to the cluster.
///
/// No two proxies of a run have the same place, though the first be closed.
/// `kubectl` takes the place of whatever is there when it listens, and one that is
/// closed while it starts still does that. The name is short, for the whole path may
/// have [`LONGEST_PATH`].
fn socket(folder: &Path) -> PathBuf {
    static NUMBERS: AtomicU32 = AtomicU32::new(1);
    let number = NUMBERS.fetch_add(1, Ordering::Relaxed);
    folder.join(format!("k{}-{number}.sock", std::process::id()))
}

#[cfg(test)]
pub(crate) mod tests;
