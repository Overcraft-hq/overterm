//! The way to a cluster: a `kubectl proxy`, which signs in, and which is asked at a
//! socket.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use overterm_kube_rows::problem::{Problem, Why};
use overterm_net::Address;
use overterm_platform::process::{
    Cancel, ProcessError, Processes, Ready, Service, ServiceError, ServiceStart,
};
use overterm_platform::{Folder, Platform};

use crate::{Context, Kubectl, Way, told};

/// How long `kubectl` may take to listen. It asks the cluster nothing for that.
const START: Duration = Duration::from_secs(20);

/// One that listens. It ends when this is dropped, and what it started with it: a
/// program that waits for a sign-in in a browser.
#[derive(Debug)]
pub struct Proxy {
    service: Service,
    socket: PathBuf,
}

impl Proxy {
    /// Starts one for `context`, unless it is known beforehand that it can't sign
    /// in. Blocks until it listens.
    pub fn open(
        platform: &Platform,
        processes: &Processes,
        kubectl: &Kubectl,
        context: &Context,
        cancel: &Cancel,
    ) -> Result<Self, Problem> {
        // Not there yet. Whoever may write to the socket's file is this person to
        // the cluster (`tests/rights.rs`), so that is to be looked at before the
        // first request, and `overterm-platform` can't say it of a file yet. Nor
        // can `overterm-net` connect to one there.
        if cfg!(all(windows, not(test))) {
            return Err(Problem::NotStarted(Some(Why::NotAllowed)));
        }
        let socket = socket(platform)?;
        let start = ServiceStart {
            command: kubectl.command(context, told::proxy(&socket))?,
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
        Ok(Self { service, socket })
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

    fn printed(&self) -> String {
        self.service.stderr()
    }

    fn close(&self) {
        self.service.close();
    }
}

/// Where the next one is to listen: in a folder that is this person's alone, for
/// whoever can open it is them to the cluster.
///
/// No two proxies of a run have the same place, though the first be closed.
/// `kubectl` takes the place of whatever is there when it listens, and one that is
/// closed while it starts still does that. The name is short, for a socket's path
/// may be 103 bytes.
fn socket(platform: &Platform) -> Result<PathBuf, Problem> {
    static NUMBERS: AtomicU32 = AtomicU32::new(1);
    let folder = platform.folders().make(Folder::Runtime);
    let folder = folder.map_err(|_| Problem::NotStarted(Some(Why::NotAllowed)))?;
    let number = NUMBERS.fetch_add(1, Ordering::Relaxed);
    Ok(folder.join(format!("k{}-{number}.sock", std::process::id())))
}

#[cfg(test)]
pub(crate) mod tests;
