use std::io::{self, PipeReader, PipeWriter};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use overterm_platform::process::{
    self, Command, Confined, Environment, Exit, Processes, Signal, Stream,
};

use crate::wire::Damaged;

/// How often a stop is looked for while a file is read.
const LOOK: Duration = Duration::from_millis(20);

/// The clock stands so long for one question at most. A program may ask the app for
/// something again and again, and the app would work for it without an end.
const STANDS: Duration = Duration::from_secs(60);

/// Of memory, beside what the program counts itself: its stacks and what its
/// heap sets aside.
const BESIDE: u64 = 512 << 20;

/// What the program may use for one file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bounds {
    pub memory: u64,
    /// Of the processor's time, at which the system ends it.
    pub processor: Duration,
    /// Of anybody's, at which the app does. While a [`Clock`] stands it isn't
    /// counted.
    pub time: Duration,
}

/// Of one question, for [`Bounds::time`].
#[derive(Debug)]
pub struct Clock(Mutex<Hands>);

#[derive(Debug)]
struct Hands {
    begun: Instant,
    stood: Duration,
    stands_since: Option<Instant>,
}

impl Clock {
    fn begin() -> Self {
        Self(Mutex::new(Hands { begun: Instant::now(), stood: Duration::ZERO, stands_since: None }))
    }

    fn hands(&self) -> MutexGuard<'_, Hands> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Does what the program asked of the app and can't help: a disk that is slow
    /// makes no page one that takes too long. Its time doesn't count, up to a
    /// minute for one question.
    pub fn stands<T>(&self, work: impl FnOnce() -> T) -> T {
        self.hands().stands_since = Some(Instant::now());
        let done = work();
        let mut hands = self.hands();
        if let Some(since) = hands.stands_since.take() {
            hands.stood += since.elapsed();
        }
        done
    }

    /// What counts of the time until `now`.
    fn counted(&self, now: Instant) -> Duration {
        let hands = self.hands();
        let stands = hands.stands_since.map_or(Duration::ZERO, |since| now - since);
        (now - hands.begun).saturating_sub((hands.stood + stands).min(STANDS))
    }
}

/// A person's "stop", or a clock's: given as a file starts being read,
/// pressed from any thread. Clones are the same one.
#[derive(Debug, Clone, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// Why there is no answer, for a sentence of whoever asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ended {
    /// There is no such program beside the app.
    Missing,
    /// It couldn't be started.
    Unstarted,
    /// Nobody waits for it any more.
    Stopped,
    /// [`Bounds::time`] is over.
    Late,
    /// [`Bounds::processor`] is.
    Overworked,
    /// It ended by itself, or said what can't be meant.
    Failed,
}

/// The talk broke off: the program ended before it had said all of it.
#[derive(Debug)]
pub struct Lost;

impl From<io::Error> for Lost {
    fn from(_: io::Error) -> Self {
        Self
    }
}

impl From<Damaged> for Lost {
    fn from(_: Damaged) -> Self {
        Self
    }
}

/// A program whose `main` is [`run`](crate::run), started anew for each file.
#[derive(Debug, Clone)]
pub struct Program {
    processes: Processes,
    path: PathBuf,
}

/// One that runs, and its two pipes.
#[derive(Debug)]
pub struct Started {
    pub child: Child,
    pub input: PipeWriter,
    pub output: PipeReader,
}

/// Ended with the last of its clones, if not before.
#[derive(Debug, Clone)]
pub struct Child(Arc<Owned>);

#[derive(Debug)]
struct Owned(process::Child);

impl Drop for Owned {
    fn drop(&mut self) {
        self.0.close_within(Duration::ZERO);
    }
}

impl Child {
    /// At once. Its pipes end with it, and so does who talks to it.
    pub fn end(&self) {
        let _ = self.0.0.signal(Signal::Kill);
    }

    /// What `talk` heard, unless the program had to be ended first.
    fn watched<T>(
        &self,
        time: Duration,
        cancel: &Cancel,
        talk: impl FnOnce(&Clock) -> Result<T, Lost>,
    ) -> Result<T, Ended> {
        let (done, waits) = channel();
        let clock = &Clock::begin();
        let (answer, ended) = std::thread::scope(|scope| {
            let watch = std::thread::Builder::new()
                .name("overterm-reader".to_owned())
                .spawn_scoped(scope, move || watch(self, clock, time, cancel, &waits));
            let Ok(watch) = watch else { return (Err(Lost), Some(Ended::Unstarted)) };
            let answer = talk(clock);
            drop(done);
            (answer, watch.join().unwrap_or_default())
        });
        match (ended, answer) {
            (Some(why), _) => Err(why),
            (None, Ok(answer)) => Ok(answer),
            (None, Err(Lost)) => {
                // It may have said something that can't be meant, and wait.
                self.end();
                Err(self.why())
            }
        }
    }

    /// Of one that ended without an answer.
    fn why(&self) -> Ended {
        // Its pipe is closed, so it is on its way out.
        match self.0.0.wait_for(Duration::from_secs(2)) {
            Some(OUT_OF_TIME) => Ended::Overworked,
            _ => Ended::Failed,
        }
    }
}

/// How the system ends what has had its processor time: SIGXCPU, the same
/// number on macOS and Linux; on Windows `STATUS_QUOTA_EXCEEDED`, within ten
/// seconds of it, as often as it looks.
const OUT_OF_TIME: Exit =
    if cfg!(windows) { Exit::Code(0xC000_0044_u32.cast_signed()) } else { Exit::Signal(24) };

impl Program {
    /// By its full path.
    pub fn new(processes: Processes, path: impl Into<PathBuf>) -> Self {
        Self { processes, path: path.into() }
    }

    /// Nobody watches it: whoever has it does, or [`ask`](Self::ask) is meant.
    pub fn start(&self, bounds: &Bounds) -> Result<Started, Ended> {
        if !self.path.is_file() {
            return Err(Ended::Missing);
        }
        // Nothing of the person's environment: it needs none.
        let command = Command::new(&self.path, Environment::empty())
            .confined(Confined {
                memory: bounds.memory.saturating_add(BESIDE),
                processor: bounds.processor.max(Duration::from_secs(1)),
            })
            .stdin(Stream::Piped)
            .stdout(Stream::Piped);
        let mut child = self.processes.spawn(command).map_err(|_| Ended::Unstarted)?;
        let (Some(input), Some(output)) = (child.take_stdin(), child.take_stdout()) else {
            return Err(Ended::Unstarted);
        };
        Ok(Started { child: Child(Arc::new(Owned(child))), input, output })
    }

    /// One question and its answer, which `talk` puts and hears. It takes the
    /// calling thread until then, so never the interface's. The program is
    /// ended when it is late or `cancel` was pressed, and in the end anyway.
    pub fn ask<T>(
        &self,
        bounds: &Bounds,
        cancel: &Cancel,
        talk: impl FnOnce(PipeWriter, PipeReader, &Clock) -> Result<T, Lost>,
    ) -> Result<T, Ended> {
        if cancel.is_cancelled() {
            return Err(Ended::Stopped);
        }
        let Started { child, input, output } = self.start(bounds)?;
        child.watched(bounds.time, cancel, move |clock| talk(input, output, clock))
    }
}

impl Started {
    /// A question and its answer, of a program that is asked more than once.
    /// Without an answer the program has ended too, and another one is to be
    /// started. `time` is for this question alone.
    pub fn turn<T>(
        &mut self,
        time: Duration,
        cancel: &Cancel,
        talk: impl FnOnce(&mut PipeWriter, &mut PipeReader, &Clock) -> Result<T, Lost>,
    ) -> Result<T, Ended> {
        let Self { child, input, output } = self;
        child.watched(time, cancel, |clock| talk(input, output, clock))
    }
}

/// Ends the program when it is late or nobody waits for it; why, if so.
fn watch(
    child: &Child,
    clock: &Clock,
    time: Duration,
    cancel: &Cancel,
    done: &Receiver<()>,
) -> Option<Ended> {
    loop {
        let why = if cancel.is_cancelled() {
            Ended::Stopped
        } else if clock.counted(Instant::now()) >= time {
            Ended::Late
        } else {
            match done.recv_timeout(LOOK) {
                Err(RecvTimeoutError::Timeout) => continue,
                _ => return None,
            }
        };
        child.end();
        return Some(why);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clock_stands_for_the_apps_own_work_and_not_for_ever() {
        let clock = Clock::begin();
        let begun = clock.hands().begun;
        let after = |seconds| begun + Duration::from_secs(seconds);
        assert_eq!(clock.counted(after(5)), Duration::from_secs(5));
        // From the fifth second on, and still.
        clock.hands().stands_since = Some(after(5));
        assert_eq!(clock.counted(after(30)), Duration::from_secs(5));
        // Done after twenty, it goes on.
        *clock.hands() = Hands { begun, stood: Duration::from_secs(20), stands_since: None };
        assert_eq!(clock.counted(after(30)), Duration::from_secs(10));
        // Asked for something again and again: a minute of all that is not counted.
        clock.hands().stands_since = Some(after(30));
        assert_eq!(clock.counted(after(70)), Duration::from_secs(10));
        assert_eq!(clock.counted(after(100)), Duration::from_secs(40));
        clock.stands(|| ());
        assert!(clock.hands().stands_since.is_none());
    }

    /// `cat` as the program: it says what it is told.
    #[cfg(unix)]
    #[test]
    fn a_program_is_late_by_its_own_time_only() {
        use std::io::{Read as _, Write as _};
        let processes = Processes::new(process::warden::Guard::Nobody).unwrap();
        let program = Program::new(processes, "/bin/cat");
        let bounds = Bounds {
            memory: 1 << 30,
            processor: Duration::from_secs(10),
            time: Duration::from_millis(300),
        };
        let slow = Duration::from_millis(900);
        let ask = |talk: &dyn Fn(&Clock)| {
            program.ask(&bounds, &Cancel::new(), |mut input, mut output, clock| {
                talk(clock);
                input.write_all(b"a")?;
                let mut said = [0];
                output.read_exact(&mut said)?;
                Ok(said)
            })
        };
        assert_eq!(ask(&|clock| clock.stands(|| std::thread::sleep(slow))), Ok(*b"a"));
        assert_eq!(ask(&|_| std::thread::sleep(slow)), Err(Ended::Late));
        // Nobody waits for it any more: that is heard while the clock stands too.
        let cancel = Cancel::new();
        let stopped = program.ask(&bounds, &cancel, |mut input, mut output, clock| {
            clock.stands(|| {
                cancel.cancel();
                std::thread::sleep(slow);
            });
            input.write_all(b"a")?;
            Ok(output.read_exact(&mut [0])?)
        });
        assert_eq!(stopped, Err(Ended::Stopped));
    }
}
