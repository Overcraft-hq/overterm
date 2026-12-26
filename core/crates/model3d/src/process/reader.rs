use std::io::{self, PipeReader, PipeWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use overterm_platform::process::{
    Child, Command, Confined, Environment, Exit, Processes, Signal, Stream,
};

use super::answer::Request;
use super::{PIECE, said};
use crate::error::{Error, Kind, Result};
use crate::format::Format;
use crate::limits::{Cancel, Limits};
use crate::model::Model;
use crate::siblings::{self, Folder, Siblings};
use crate::wire::{self, In, Out};

/// How often a stop is looked for while a file is read.
const LOOK: Duration = Duration::from_millis(20);

/// Of memory, beside what the program counts itself: its stacks and what its
/// heap sets aside.
const BESIDE: u64 = 512 << 20;

/// What the process may use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bounds {
    pub memory: u64,
    /// Of the processor's time, at which the system ends it.
    pub processor: Duration,
    /// Of anybody's, at which the app does.
    pub time: Duration,
}

impl Default for Bounds {
    fn default() -> Self {
        Self {
            memory: 4 << 30,
            processor: Duration::from_secs(300),
            time: Duration::from_secs(180),
        }
    }
}

/// Reads 3D files in processes of their own, one each. Made once, with the
/// app's processes and the place of its `overterm-model`; what it reads takes
/// the calling thread until it is read, so never the interface's.
#[derive(Debug, Clone)]
pub struct Reader {
    processes: Processes,
    program: PathBuf,
    limits: Limits,
    bounds: Bounds,
}

impl Reader {
    /// `program` is one whose `main` is [`super::run`], by its full path.
    pub fn new(processes: Processes, program: impl Into<PathBuf>) -> Self {
        Self {
            processes,
            program: program.into(),
            limits: Limits::default(),
            bounds: Bounds::default(),
        }
    }

    /// Of what is read, in place of the usual ones.
    #[must_use]
    pub fn limits(mut self, limits: Limits) -> Self {
        self.limits = limits;
        self
    }

    /// Of the process, in place of the usual ones.
    #[must_use]
    pub fn bounds(mut self, bounds: Bounds) -> Self {
        self.bounds = bounds;
        self
    }

    /// The model in `path`, or why not as a sentence.
    pub fn file(&self, path: &Path, cancel: &Cancel) -> Result<Model> {
        let unread = || Error::new(Kind::Reader, "The file can't be read.");
        let folder = Folder::of(path).map_err(|_| unread())?;
        let whole = std::fs::canonicalize(path).map_err(|_| unread())?;
        let file = siblings::open(&whole).ok_or_else(unread)?;
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if let Some(format) = Format::of_name(&name) {
            self.limits.check_file(format, file.metadata().map_err(|_| unread())?.len())?;
        }
        self.read(&name, &mut { file }, &folder, cancel)
    }

    /// The model in all that `file` gives; its format is found from `name`
    /// and what is in it.
    pub fn read(
        &self,
        name: &str,
        file: &mut dyn Read,
        siblings: &dyn Siblings,
        cancel: &Cancel,
    ) -> Result<Model> {
        if cancel.is_cancelled() {
            return Err(Error::stopped());
        }
        if !self.program.is_file() {
            return Err(Error::new(Kind::Reader, "This build of Overterm has no 3D reader."));
        }
        let failed = || Error::new(Kind::Reader, "The 3D reader couldn't be started.");
        // Nothing of the person's environment: it needs none.
        let command = Command::new(&self.program, Environment::empty())
            .confined(Confined {
                memory: self.bounds.memory.saturating_add(BESIDE),
                processor: self.bounds.processor.max(Duration::from_secs(1)),
            })
            .stdin(Stream::Piped)
            .stdout(Stream::Piped);
        let mut child = self.processes.spawn(command).map_err(|_| failed())?;
        let pipes = (child.take_stdin(), child.take_stdout());
        let (Some(input), Some(output)) = pipes else { return Err(failed()) };

        let (done, waits) = channel();
        let running = &child;
        let (answer, ended) = std::thread::scope(|scope| {
            let watch = std::thread::Builder::new()
                .name("overterm-model3d".to_owned())
                .spawn_scoped(scope, move || self.watch(running, cancel, &waits));
            let Ok(watch) = watch else { return (Ok(Err(failed())), None) };
            let answer = Talk { input, output, limits: &self.limits }.whole(
                &self.request(name),
                file,
                siblings,
            );
            drop(done);
            (answer, watch.join().unwrap_or_default())
        });
        let result = match (ended, answer) {
            (Some(why), _) => Err(why),
            (None, Ok(answer)) => answer,
            (None, Err(Lost)) => Err(self.obituary(&child, name)),
        };
        child.close_within(Duration::ZERO);
        result
    }

    fn request(&self, name: &str) -> Request {
        Request {
            name: name.to_owned(),
            limits: self.limits.clone(),
            memory: self.bounds.memory,
            seconds: self.bounds.processor.as_secs().max(1),
        }
    }

    /// Ends the process when it is late or nobody waits for it; why, if so.
    /// Its pipes end with it, and so does the talk.
    fn watch(&self, child: &Child, cancel: &Cancel, done: &Receiver<()>) -> Option<Error> {
        let deadline = Instant::now() + self.bounds.time;
        loop {
            let why = if cancel.is_cancelled() {
                Error::stopped()
            } else if Instant::now() >= deadline {
                let seconds = self.bounds.time.as_secs_f64();
                Error::new(
                    Kind::Stopped,
                    format!(
                        "Reading this file took more than {seconds} seconds, so it was stopped."
                    ),
                )
            } else {
                match done.recv_timeout(LOOK) {
                    Err(RecvTimeoutError::Timeout) => continue,
                    _ => return None,
                }
            };
            let _ = child.signal(Signal::Kill);
            return Some(why);
        }
    }

    /// For a process that ended without an answer.
    fn obituary(&self, child: &Child, name: &str) -> Error {
        // Its pipe is closed, so it is on its way out.
        let exit = child.wait_for(Duration::from_secs(2));
        if exit == Some(OUT_OF_TIME) {
            return Error::new(
                Kind::Stopped,
                "Reading this file took too long, so it was stopped.",
            );
        }
        let kind = Format::of_name(name).map_or("3D", Format::name);
        Error::new(
            Kind::Reader,
            format!(
                "The 3D reader gave up on this {kind} file: it is damaged, or holds something it can't read."
            ),
        )
    }
}

/// How the system ends what has had its processor time: SIGXCPU, the same
/// number on macOS and Linux; on Windows `STATUS_QUOTA_EXCEEDED`, within ten
/// seconds of it, as often as it looks.
const OUT_OF_TIME: Exit =
    if cfg!(windows) { Exit::Code(0xC000_0044_u32.cast_signed()) } else { Exit::Signal(24) };

/// It ended before it had said all of it.
struct Lost;

impl From<io::Error> for Lost {
    fn from(_: io::Error) -> Self {
        Self
    }
}

impl From<Error> for Lost {
    fn from(_: Error) -> Self {
        Self
    }
}

struct Talk<'a> {
    input: PipeWriter,
    output: PipeReader,
    limits: &'a Limits,
}

impl Talk<'_> {
    /// The file there, and the answer back. An error inside `Ok` is the
    /// process's own answer.
    fn whole(
        mut self,
        request: &Request,
        file: &mut dyn Read,
        siblings: &dyn Siblings,
    ) -> Result<Result<Model>, Lost> {
        // One that has had enough of a file stops listening to it: what it
        // says then is heard all the same.
        let sent = request.write(&mut self.input).and_then(|()| self.send(file));
        if let Err(error) = sent
            && error.kind() != io::ErrorKind::BrokenPipe
        {
            return Ok(Err(Error::new(Kind::Reader, "The file can't be read.")));
        }
        loop {
            let mut output = In::new(&mut self.output);
            match output.number()? {
                said::ASK => {
                    let name = output.text()?;
                    let most = output.long()?.min(self.limits.sibling_bytes);
                    match siblings.read(&name, most) {
                        Ok(bytes) => {
                            self.input.write_all(&0u32.to_le_bytes())?;
                            self.send(&mut &*bytes)?;
                        }
                        Err(refusal) => {
                            self.input.write_all(&refusal.number().to_le_bytes())?;
                        }
                    }
                }
                said::MODEL => return Ok(wire::decode(&mut self.output, self.limits)),
                said::ERROR => {
                    let kind = Kind::of_number(output.number()?);
                    return Ok(Err(Error::new(kind, output.text()?)));
                }
                _ => return Err(Lost),
            }
        }
    }

    fn send(&mut self, file: &mut dyn Read) -> io::Result<()> {
        let mut piece = vec![0; PIECE];
        loop {
            let count = match file.read(&mut piece) {
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                // Of the file, whatever it calls itself: not of the pipe.
                Err(error) => return Err(io::Error::other(error)),
                Ok(count) => count,
            };
            let mut out = Out::new(&mut self.input);
            out.count(count)?;
            out.bytes(&piece[..count])?;
            out.done()?;
            if count == 0 {
                return Ok(());
            }
        }
    }
}
