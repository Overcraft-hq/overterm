//! One run, start to end, on one thread: it polls the program's pipes, its
//! exit, the cancel and the clock together.

use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::{AsFd, OwnedFd};
use std::sync::Arc;
use std::time::{Duration, Instant};

use rustix::event::{PollFd, PollFlags};

use super::leader::{ExitWatch, poll_for};
use super::processes::{Ending, Inner, Member};
use crate::process::cancel::Wake;
use crate::process::insist::Insisted;
use crate::process::run::{Hear, Kept};
use crate::process::{
    Cancel, Exit, Finished, Leftovers, ProcessError, Run, Signal, Stopped, Stream,
};

/// How long the pipes are read after the program has exited: something it
/// left may hold them open long after (ssh under a killed fetch).
const DRAIN: Duration = Duration::from_secs(2);

/// Woken by a byte in a pipe, which a poll can wait for.
struct Bell(File);

impl Wake for Bell {
    fn wake(&self) {
        // Full means it has been rung; closed, that nobody listens any more.
        let _ = (&self.0).write(&[1]);
    }
}

/// A pipe of which this side never blocks.
fn pipe(ours_writes: bool) -> Result<(File, Stream), ProcessError> {
    let (reader, writer) = io::pipe().map_err(ProcessError::io("open a pipe"))?;
    let (reader, writer) = (OwnedFd::from(reader), OwnedFd::from(writer));
    let (ours, theirs) = if ours_writes { (writer, reader) } else { (reader, writer) };
    rustix::io::ioctl_fionbio(&ours, true)
        .map_err(|error| ProcessError::Io { doing: "open a pipe", source: error.into() })?;
    Ok((ours.into(), Stream::File(theirs.into())))
}

/// The child of a run. However the run is left, a caller's panic included,
/// its group is ended and it is collected; unless it was let go.
struct Guarded<'a> {
    inner: &'a Inner,
    member: Arc<Member>,
    leave: bool,
}

impl Drop for Guarded<'_> {
    fn drop(&mut self) {
        let leader = &self.member.leader;
        let is_left = self.leave && leader.exit().is_some();
        if !is_left && !self.member.is_let_go.is_cancelled() {
            let _ = leader.signal(Signal::Kill);
            leader.wait(Some(Duration::from_secs(1)));
        }
        self.inner.forget(&self.member);
    }
}

struct Listener {
    pipe: Option<File>,
    kept: Kept,
    hear: Option<Hear>,
}

impl Listener {
    /// Reads what there is. True once enough was heard.
    fn read(&mut self, buffer: &mut [u8]) -> bool {
        let Some(mut pipe) = self.pipe.as_ref() else { return false };
        match pipe.read(buffer) {
            Ok(0) => self.pipe = None,
            Ok(count) => {
                let enough = self.kept.add(&buffer[..count]);
                if let Some(hear) = &mut self.hear {
                    hear(&buffer[..count]);
                }
                return enough;
            }
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                ) => {}
            Err(_) => self.pipe = None,
        }
        false
    }
}

pub(super) fn run(inner: &Arc<Inner>, run: Run, cancel: &Cancel) -> Result<Finished, ProcessError> {
    let Run {
        mut command,
        input,
        timeout,
        stop,
        grace,
        cancellable,
        insisted,
        let_go,
        leftovers,
        keep_stdout,
        keep_stderr,
        hear_stdout,
        hear_stderr,
    } = run;
    let mut insisted = Insisted::new(insisted);
    if cancel.is_cancelled() || insisted.is_new() {
        return Err(ProcessError::Cancelled);
    }
    let (stdout, theirs) = pipe(false)?;
    command.stdout = theirs;
    let (stderr, theirs) = pipe(false)?;
    command.stderr = theirs;
    let mut feed = None;
    command.stdin = Stream::Null;
    if let Some(input) = input {
        let (stdin, theirs) = pipe(true)?;
        command.stdin = theirs;
        feed = Some((stdin, input, 0));
    }
    let (mut heard, ring) = {
        let (reader, writer) = io::pipe().map_err(ProcessError::io("open a pipe"))?;
        let writer = File::from(OwnedFd::from(writer));
        rustix::io::ioctl_fionbio(&writer, true)
            .map_err(|error| ProcessError::Io { doing: "open a pipe", source: error.into() })?;
        (reader, Arc::new(Bell(writer)))
    };

    let copies = || Ok([stdout.try_clone()?.into(), stderr.try_clone()?.into()]);
    let let_go = let_go.then(copies).transpose().map_err(ProcessError::io("open a pipe"))?;
    let member = inner.start(command, None, Ending { stop, patient: !cancellable, let_go })?;
    let mut child = Guarded { inner, member, leave: false };
    let leader = &child.member.leader;
    let ring: Arc<dyn Wake> = ring;
    if cancellable {
        cancel.tell(&ring);
    }
    child.member.is_let_go.tell(&ring);
    insisted.started(&ring, &child.member.is_let_go);
    let exit_watch = ExitWatch::new(leader);
    let mut out = Listener { pipe: Some(stdout), kept: Kept::new(keep_stdout), hear: hear_stdout };
    let mut err = Listener { pipe: Some(stderr), kept: Kept::new(keep_stderr), hear: hear_stderr };
    let mut buffer = vec![0; 64 << 10];
    let mut stopped = None;
    let mut deadline = timeout.map(|timeout| Instant::now() + timeout);
    let mut killed = false;

    let exit = loop {
        if let Some(exit) = leader.exit() {
            break exit;
        }
        let is_let_go = child.member.is_let_go.is_cancelled();
        // Before whoever insists: that is to ask once more.
        if stopped.is_none() && cancellable && cancel.is_cancelled() && !is_let_go {
            stopped = Some(Stopped::Cancelled);
            let _ = leader.ask(stop);
            deadline = Some(Instant::now() + grace);
        }
        let mut due = insisted.due(leader.asked());
        // Who insisted before it was let go was told that it was heard.
        if due.is_some_and(|due| due.is_zero() || is_let_go) {
            due = None;
            let until = Instant::now() + insisted.tell();
            let _ = leader.insist(stop);
            // No later than it would have been killed anyway.
            let sooner = deadline.filter(|deadline| stopped.is_some() && *deadline < until);
            deadline = sooner.or(Some(until));
            stopped.get_or_insert(Stopped::Cancelled);
        }
        if is_let_go {
            return Ok(Finished::new(Exit::Unknown, Some(Stopped::LetGo), out.kept, err.kept));
        }
        let left = deadline.map(|deadline| deadline.saturating_duration_since(Instant::now()));
        if left.is_some_and(|left| left.is_zero()) {
            if stopped.is_none() {
                stopped = Some(Stopped::TimedOut);
                let _ = leader.ask(stop);
                deadline = Some(Instant::now() + grace);
            } else {
                let _ = leader.signal(Signal::Kill);
                killed = true;
                deadline = None;
            }
            continue;
        }

        let (mut out_ready, mut err_ready, mut feed_ready, mut rung) = (false, false, false, false);
        {
            let mut watched = Vec::with_capacity(5);
            let mut places: Vec<&mut bool> = Vec::with_capacity(5);
            let mut watch = |fd, flags, ready| {
                watched.push(PollFd::from_borrowed_fd(fd, flags));
                places.push(ready);
            };
            if let Some(pipe) = &out.pipe {
                watch(pipe.as_fd(), PollFlags::IN, &mut out_ready);
            }
            if let Some(pipe) = &err.pipe {
                watch(pipe.as_fd(), PollFlags::IN, &mut err_ready);
            }
            if let Some((pipe, _, _)) = &feed {
                watch(pipe.as_fd(), PollFlags::OUT, &mut feed_ready);
            }
            watch(heard.as_fd(), PollFlags::IN, &mut rung);
            let mut exited = false;
            if let Some(exit) = exit_watch.descriptor() {
                watch(exit, PollFlags::IN, &mut exited);
            }
            let most = [left, due].into_iter().flatten().min();
            poll_for(&mut watched, exit_watch.at_most(most));
            for (watched, ready) in watched.iter().zip(places) {
                *ready = !watched.revents().is_empty();
            }
        }
        if rung {
            let _ = heard.read(&mut buffer[..64]);
        }
        if out_ready && out.read(&mut buffer) && stopped.is_none() {
            stopped = Some(Stopped::HadEnough);
            let _ = leader.ask(stop);
            deadline = Some(Instant::now() + grace);
        }
        if err_ready && err.read(&mut buffer) && stopped.is_none() {
            stopped = Some(Stopped::HadEnough);
            let _ = leader.ask(stop);
            deadline = Some(Instant::now() + grace);
        }
        if feed_ready && let Some((pipe, input, sent)) = &mut feed {
            match pipe.write(&input[*sent..]) {
                Ok(count) => *sent += count,
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                    ) => {}
                // It closed its stdin: the rest isn't wanted.
                Err(_) => *sent = input.len(),
            }
            if *sent == input.len() {
                feed = None;
            }
        }
    };
    insisted.over();
    drop(feed);

    // The leader is a zombie and holds the group's number.
    child.leave = leftovers == Leftovers::Leave && stopped.is_none() && !killed;
    if !child.leave {
        let _ = leader.signal(Signal::Kill);
    }
    // What the program itself wrote is in the pipes already. A killed group's
    // are closed; what left the group may hold them.
    let until = Instant::now() + DRAIN;
    while out.pipe.is_some() || err.pipe.is_some() {
        let left = until.saturating_duration_since(Instant::now());
        let (mut out_ready, mut err_ready) = (false, false);
        {
            let mut watched = Vec::with_capacity(2);
            let mut places: Vec<&mut bool> = Vec::with_capacity(2);
            for (listener, ready) in [(&out, &mut out_ready), (&err, &mut err_ready)] {
                if let Some(pipe) = &listener.pipe {
                    watched.push(PollFd::from_borrowed_fd(pipe.as_fd(), PollFlags::IN));
                    places.push(ready);
                }
            }
            if !poll_for(&mut watched, Some(left)) && left.is_zero() {
                break;
            }
            for (watched, ready) in watched.iter().zip(places) {
                *ready = !watched.revents().is_empty();
            }
        }
        if out_ready {
            out.read(&mut buffer);
        }
        if err_ready {
            err.read(&mut buffer);
        }
        if left.is_zero() {
            break;
        }
    }

    if stopped.is_none() && leader.told_to_quit() {
        stopped = Some(Stopped::Quit);
    }
    Ok(Finished::new(exit, stopped, out.kept, err.kept))
}
