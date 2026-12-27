//! One run, start to end, on one thread: it waits for the program's pipes, its
//! exit, the cancel and the clock together.

use std::os::windows::io::OwnedHandle;
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::pipes::{Came, Ours, Reading, Writing, pipe};
use super::processes::{Ending, Inner, Member};
use crate::process::cancel::Wake;
use crate::process::insist::Insisted;
use crate::process::run::{Hear, Kept};
use crate::process::{Cancel, Exit, Finished, Leftovers, ProcessError, Run, Stopped, Stream};
use crate::win32::{Event, wait_for};

/// How long the pipes are read after the program has exited: something it
/// left may hold them open long after (ssh under a killed fetch).
const DRAIN: Duration = Duration::from_secs(2);

/// What a pipe holds before the program waits: as on the other systems.
const ROOM: usize = 64 << 10;

impl Wake for Event {
    fn wake(&self) {
        self.ring();
    }
}

/// The child of a run. However the run is left, a caller's panic included,
/// its job is ended and it is forgotten; unless it was let go.
struct Guarded<'a> {
    inner: &'a Inner,
    member: Arc<Member>,
    leave: bool,
}

impl Drop for Guarded<'_> {
    fn drop(&mut self) {
        if self.member.is_let_go.is_cancelled() {
            return;
        }
        let leader = &self.member.leader;
        // Whatever can't be let go is ended as its job closes.
        if !self.leave || leader.exit().is_none() || leader.job.let_go().is_err() {
            let _ = leader.kill();
            leader.wait(Some(Duration::from_secs(1)));
        }
        self.inner.forget(&self.member);
    }
}

struct Listener {
    reading: Reading,
    kept: Kept,
    hear: Option<Hear>,
}

impl Listener {
    fn new(ours: OwnedHandle, kept: Kept, hear: Option<Hear>) -> std::io::Result<Self> {
        Ok(Self { reading: Reading::new(Arc::new(ours))?, kept, hear })
    }

    /// Takes what a read brought and begins the next. True once enough was
    /// heard.
    fn read(&mut self) -> bool {
        let mut enough = false;
        if let Came::Bytes(bytes) = self.reading.take() {
            enough = self.kept.add(bytes);
            if let Some(hear) = &mut self.hear {
                hear(bytes);
            }
        }
        self.reading.begin();
        enough
    }
}

/// What is written to its stdin.
struct Feed {
    writing: Writing,
    input: Vec<u8>,
    sent: usize,
}

impl Feed {
    /// Writes the next of it. False when there is no more to write, or nobody
    /// who reads it.
    fn write(&mut self) -> bool {
        if self.writing.is_under_way() {
            match self.writing.take() {
                None => return true,
                Some(Ok(count)) => self.sent += count,
                Some(Err(_)) => return false,
            }
        }
        self.sent < self.input.len() && self.writing.begin(&self.input[self.sent..]).is_ok()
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
    let failed = || ProcessError::io("open a pipe");
    let (stdout, theirs) = pipe(Ours::Reads, ROOM).map_err(failed())?;
    command.stdout = Stream::File(theirs);
    let (stderr, theirs) = pipe(Ours::Reads, ROOM).map_err(failed())?;
    command.stderr = Stream::File(theirs);
    let copies = || Ok([stdout.try_clone()?, stderr.try_clone()?]);
    let let_go = let_go.then(copies).transpose().map_err(failed())?;
    let mut out = Listener::new(stdout, Kept::new(keep_stdout), hear_stdout).map_err(failed())?;
    let mut err = Listener::new(stderr, Kept::new(keep_stderr), hear_stderr).map_err(failed())?;
    let mut feed = None;
    command.stdin = Stream::Null;
    if let Some(input) = input {
        let (stdin, theirs) = pipe(Ours::Writes, ROOM).map_err(failed())?;
        command.stdin = Stream::File(theirs);
        let writing = Writing::new(Arc::new(stdin)).map_err(failed())?;
        feed = Some(Feed { writing, input, sent: 0 });
    }
    let bell = Arc::new(Event::new().map_err(ProcessError::io("wait for a program"))?);

    let member = inner.start(command, None, Ending { stop, patient: !cancellable, let_go })?;
    let mut child = Guarded { inner, member, leave: false };
    let member = &child.member;
    let leader = &member.leader;
    let ring: Arc<dyn Wake> = bell.clone();
    if cancellable {
        cancel.tell(&ring);
    }
    member.is_let_go.tell(&ring);
    insisted.started(&ring, &member.is_let_go);
    let mut stopped = None;
    let mut deadline = timeout.map(|timeout| Instant::now() + timeout);
    let mut killed = false;
    // Asked to stop, and the time it then has; killed at once if it can't be.
    let ask = || {
        let asked = !leader.is_to_be_asked() || inner.signal(member, stop).is_ok();
        Some(if asked { Instant::now() + grace } else { Instant::now() })
    };
    out.reading.begin();
    err.reading.begin();

    let exit = loop {
        if let Some(exit) = leader.exit() {
            break exit;
        }
        bell.reset();
        let is_let_go = member.is_let_go.is_cancelled();
        // Before whoever insists: that is to ask once more.
        if stopped.is_none() && cancellable && cancel.is_cancelled() && !is_let_go {
            stopped = Some(Stopped::Cancelled);
            deadline = ask();
        }
        let mut due = insisted.due(leader.asked());
        // Who insisted before it was let go was told that it was heard.
        if due.is_some_and(|due| due.is_zero() || is_let_go) {
            due = None;
            // Nobody else asks after that.
            leader.is_to_be_asked();
            let grace = insisted.tell();
            // Who can't be asked needs no time to answer.
            let heard = inner.signal(member, stop).is_ok();
            let until = Instant::now() + if heard { grace } else { Duration::ZERO };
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
                deadline = ask();
            } else {
                let _ = leader.kill();
                killed = true;
                deadline = None;
            }
            continue;
        }
        if feed.as_mut().is_some_and(|feed| !feed.write()) {
            // Written, or it closed its stdin and the rest isn't wanted.
            feed = None;
        }
        let mut watched = vec![leader.raw(), bell.raw()];
        watched.extend(
            [&out, &err]
                .iter()
                .filter(|one| !one.reading.has_ended())
                .map(|one| one.reading.event()),
        );
        watched.extend(feed.as_ref().map(|feed| feed.writing.event()));
        wait_for(&watched, [left, due].into_iter().flatten().min());
        // Both, whichever it was: one that never pauses must not keep the
        // other waiting.
        let enough = out.read() | err.read();
        if enough && stopped.is_none() {
            stopped = Some(Stopped::HadEnough);
            deadline = ask();
        }
    };
    insisted.over();
    drop(feed);

    let leave = leftovers == Leftovers::Leave && stopped.is_none() && !killed;
    if !leave {
        let _ = leader.kill();
    }
    // What the program itself wrote is in the pipes already. A killed job's
    // are closed; what left it may hold them.
    let until = Instant::now() + DRAIN;
    loop {
        let open: Vec<_> = [&out, &err]
            .iter()
            .filter(|one| !one.reading.has_ended())
            .map(|one| one.reading.event())
            .collect();
        let left = until.saturating_duration_since(Instant::now());
        if open.is_empty() || (wait_for(&open, Some(left)).is_none() && left.is_zero()) {
            break;
        }
        out.read();
        err.read();
        if left.is_zero() {
            break;
        }
    }

    if stopped.is_none() && leader.told_to_quit() {
        stopped = Some(Stopped::Quit);
    }
    child.leave = leave;
    drop(child);
    Ok(Finished::new(exit, stopped, out.kept, err.kept))
}
