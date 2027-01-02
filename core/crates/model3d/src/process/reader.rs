use std::io::{self, PipeReader, PipeWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use overterm_platform::process::Processes;
use overterm_reader::wire::{In, send, send_bytes};
use overterm_reader::{Bounds, Cancel, Clock, Ended, Lost, Program, Room};

use super::answer::Request;
use super::said;
use crate::error::{Error, Kind, Result};
use crate::format::Format;
use crate::limits::Limits;
use crate::model::Model;
use crate::siblings::{self, Folder, Siblings};
use crate::wire;

/// What the program may use, if nobody says otherwise.
pub const BOUNDS: Bounds =
    Bounds { memory: 4 << 30, processor: Duration::from_secs(300), time: Duration::from_secs(180) };

/// Reads 3D files in processes of their own, one each. Made once, with the
/// app's processes and the place of its `overterm-model`; what it reads takes
/// the calling thread until it is read, so never the interface's.
#[derive(Debug, Clone)]
pub struct Reader {
    program: Program,
    limits: Limits,
    bounds: Bounds,
}

impl Reader {
    /// `program` is one whose `main` is [`super::run`], by its full path.
    pub fn new(processes: Processes, program: impl Into<PathBuf>) -> Self {
        Self {
            program: Program::new(processes, program),
            limits: Limits::default(),
            bounds: BOUNDS,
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
        let request = Request {
            name: name.to_owned(),
            limits: self.limits.clone(),
            room: Room::from(&self.bounds),
        };
        let talk = |input, output, _: &Clock| {
            Talk { input, output, limits: &self.limits }.whole(&request, file, siblings)
        };
        self.program
            .ask(&self.bounds, cancel, talk)
            .unwrap_or_else(|ended| Err(self.obituary(ended, name)))
    }

    fn obituary(&self, ended: Ended, name: &str) -> Error {
        let reader = |sentence: &str| Error::new(Kind::Reader, sentence);
        let stopped = |sentence: &str| Error::new(Kind::Stopped, sentence);
        match ended {
            Ended::Missing => reader("This build of Overterm has no 3D reader."),
            Ended::Unstarted => reader("The 3D reader couldn't be started."),
            Ended::Stopped => Error::stopped(),
            Ended::Late => {
                let seconds = self.bounds.time.as_secs_f64();
                stopped(&format!(
                    "Reading this file took more than {seconds} seconds, so it was stopped."
                ))
            }
            Ended::Overworked => stopped("Reading this file took too long, so it was stopped."),
            Ended::Failed => {
                let kind = Format::of_name(name).map_or("3D", Format::name);
                reader(&format!(
                    "The 3D reader gave up on this {kind} file: it is damaged, or holds something it can't read."
                ))
            }
        }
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
        let sent = request.write(&mut self.input).and_then(|()| send(file, &mut self.input));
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
                            send_bytes(&bytes, &mut self.input)?;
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
}
