//! What reads on for a run that was let go when the app quit: the app's own
//! program again, with an argument of its own. The run's two pipes are its
//! standard input and, in the place of its output, the other. It ends when
//! nobody holds either any more.

use std::io;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::path::Path;

use rustix::event::{PollFd, PollFlags};
use rustix::io::Errno;

use super::leader::{Leader, poll_for};
use super::warden::start_apart;
use crate::process::{Command, Environment, Stream};

pub(super) const ARGUMENT: &str = "--overterm-read-on";

pub(super) fn start(app: &Path, [one, other]: &[OwnedFd; 2]) -> io::Result<Leader> {
    // As the warden: no volume is held, and nothing of an environment.
    let command = Command::new(app, Environment::empty())
        .arg(ARGUMENT)
        .directory("/")
        .stdin(Stream::File(one.try_clone()?.into()))
        .stdout(Stream::File(other.try_clone()?.into()));
    start_apart(command)
}

/// Its whole life.
pub(super) fn read_on() {
    let (one, other) = (io::stdin(), io::stdout());
    let mut buffer = vec![0; 64 << 10];
    let mut pipes = vec![one.as_fd(), other.as_fd()];
    while !pipes.is_empty() {
        let mut watched: Vec<_> =
            pipes.iter().map(|pipe| PollFd::from_borrowed_fd(*pipe, PollFlags::IN)).collect();
        poll_for(&mut watched, None);
        let mut ready = watched.iter().map(|watched| !watched.revents().is_empty());
        pipes.retain(|pipe| ready.next() != Some(true) || is_open(*pipe, &mut buffer));
    }
}

/// Reads what there is: whether more may come.
fn is_open(pipe: BorrowedFd<'_>, buffer: &mut [u8]) -> bool {
    match rustix::io::read(pipe, buffer) {
        Ok(count) => count > 0,
        // The app has it open too while it ends, and may have been first.
        Err(error) => matches!(error, Errno::AGAIN | Errno::INTR),
    }
}
