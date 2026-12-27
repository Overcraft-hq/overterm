//! What reads on for a run that was let go when the app quit: the app's own
//! program again, with an argument of its own. The run's two pipes are its
//! standard input and, in the place of its output, the other. It ends when
//! nobody holds either any more.

use std::io;
use std::os::windows::io::{AsHandle, OwnedHandle};
use std::path::Path;
use std::sync::Arc;

use super::job::Job;
use super::pipes::Reading;
use super::script::system;
use super::spawn::{How, Plan, resume};
use crate::process::{Command, Environment, Stream};
use crate::win32::wait_for;

pub(super) const ARGUMENT: &str = "--overterm-read-on";

pub(super) fn start(app: &Path, [one, other]: &[OwnedHandle; 2]) -> io::Result<()> {
    let root = std::env::var_os("SystemRoot").unwrap_or_default();
    // A folder that somebody is in can't be deleted, and the app's may be to be.
    let command = Command::new(app, Environment::empty().with("SystemRoot", root))
        .arg(ARGUMENT)
        .directory(system())
        .stdin(Stream::File(one.try_clone()?.into()))
        .stdout(Stream::File(other.try_clone()?.into()));
    let job = Job::new()?;
    let (_started, thread) =
        Plan::new(command).map_err(io::Error::other)?.start(How::Held, &job)?;
    job.let_go()?;
    resume(&thread)
}

/// Its whole life.
pub(super) fn read_on() {
    let (one, other) = (io::stdin(), io::stdout());
    // One that can't be read has nothing to read.
    let mut pipes: Vec<Reading> = [one.as_handle(), other.as_handle()]
        .into_iter()
        .filter_map(|pipe| Reading::new(Arc::new(pipe.try_clone_to_owned().ok()?)).ok())
        .collect();
    loop {
        pipes.iter_mut().for_each(Reading::begin);
        pipes.retain(|pipe| !pipe.has_ended());
        if pipes.is_empty() {
            return;
        }
        let events: Vec<_> = pipes.iter().map(Reading::event).collect();
        wait_for(&events, None);
        for pipe in &mut pipes {
            pipe.take();
        }
    }
}
