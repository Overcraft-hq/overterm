use std::cell::RefCell;
use std::fs::File;
use std::io::{self, Read, Write};

use super::{closed, memory, said};
use crate::error::{Error, Kind, Result};
use crate::limits::{Cancel, Job, Limits};
use crate::siblings::{Refusal, Siblings};
use crate::wire::{self, In, Out};

/// Room for what reads a file nested as deep as it may be: more than a
/// program's first thread has on Windows.
const STACK: usize = 16 << 20;

/// All of the reading program: one file in from standard input, one answer to
/// standard output, and the end. Its `main` does nothing else.
pub fn run() -> ! {
    let mut arguments = std::env::args_os().skip(1);
    if arguments.next().is_some_and(|argument| argument == "--check") {
        super::check::run(arguments.next().unwrap_or_default().as_ref());
    }
    let answer = || {
        // Its own handles of the two, with nothing between them and the pipe.
        let (Ok(input), Ok(output)) = (own(&io::stdin()), own(&io::stdout())) else { return };
        // An app that is gone is no news to anybody.
        let _ = serve(input, output);
    };
    let reading = std::thread::Builder::new().stack_size(STACK).spawn(answer);
    let is_well = reading.is_ok_and(|reading| reading.join().is_ok());
    std::process::exit(i32::from(!is_well))
}

#[cfg(unix)]
fn own(stream: &impl std::os::fd::AsFd) -> io::Result<File> {
    Ok(stream.as_fd().try_clone_to_owned()?.into())
}

#[cfg(windows)]
fn own(stream: &impl std::os::windows::io::AsHandle) -> io::Result<File> {
    Ok(stream.as_handle().try_clone_to_owned()?.into())
}

fn serve(mut input: File, mut output: File) -> io::Result<()> {
    let Ok(Request { name, limits, memory, seconds }) = Request::read(&mut input) else {
        return Err(io::ErrorKind::InvalidData.into());
    };
    memory::limit(memory, output.try_clone()?, |error| {
        let mut said = Vec::new();
        // To memory, which doesn't fail.
        let _ = say(error, &mut said);
        said
    });
    // Nothing of the file has been read yet.
    if closed::close(memory, seconds).is_err() {
        let error = Error::new(
            Kind::Reader,
            "The 3D reader couldn't be closed off from the rest of this computer, so nothing was read.",
        );
        return say(&error, &mut output);
    }
    let bytes = match file(&mut input, limits.file_bytes.max(limits.cad_bytes)) {
        Ok(bytes) => bytes,
        Err(error) => return say(&error, &mut output),
    };
    let app = App(RefCell::new((input, output)));
    let job = Job { limits: &limits, siblings: &app, cancel: &Cancel::new() };
    let model = crate::read(&name, &bytes, &job);
    drop(bytes);
    let (_, mut output) = app.0.into_inner();
    match model {
        Ok(model) => {
            output.write_all(&said::MODEL.to_le_bytes())?;
            wire::encode(&model, &mut output)?;
        }
        Err(error) => say(&error, &mut output)?,
    }
    // The system is faster at giving a model's memory back.
    std::process::exit(0)
}

/// What the app says before the file.
pub(super) struct Request {
    pub name: String,
    pub limits: Limits,
    /// Of the process: bytes, and seconds of the processor's.
    pub memory: u64,
    pub seconds: u64,
}

impl Request {
    pub fn write(&self, out: &mut dyn Write) -> io::Result<()> {
        let mut out = Out::new(out);
        out.head()?;
        out.text(&self.name)?;
        out.long(self.memory)?;
        out.long(self.seconds)?;
        for number in self.limits.numbers() {
            out.long(number)?;
        }
        out.done()
    }

    fn read(input: &mut dyn Read) -> Result<Self> {
        let mut input = In::new(input);
        input.head()?;
        let name = input.text()?;
        let (memory, seconds) = (input.long()?, input.long()?);
        let mut numbers = Limits::default().numbers();
        for number in &mut numbers {
            *number = input.long()?;
        }
        Ok(Self { name, limits: Limits::of_numbers(numbers), memory, seconds })
    }
}

/// A file in pieces, `most` bytes of it and not one more.
fn file(input: &mut dyn Read, most: u64) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    loop {
        let piece = In::new(input).number()? as usize;
        if piece == 0 {
            return Ok(bytes);
        }
        if (bytes.len() + piece) as u64 > most {
            return Err(Error::too_large("This file grew while it was read."));
        }
        let start = bytes.len();
        bytes.resize(start + piece, 0);
        In::new(input).fill(&mut bytes[start..])?;
    }
}

fn say(error: &Error, out: &mut dyn Write) -> io::Result<()> {
    let mut out = Out::new(out);
    out.number(said::ERROR)?;
    out.number(error.kind.number())?;
    out.text(&error.sentence)?;
    out.done()
}

/// The files beside the model, which only the app can open.
struct App(RefCell<(File, File)>);

impl Siblings for App {
    fn read(&self, name: &str, most: u64) -> Result<Vec<u8>, Refusal> {
        let (input, output) = &mut *self.0.borrow_mut();
        let ask = |output: &mut File| {
            let mut out = Out::new(output);
            out.number(said::ASK)?;
            out.text(name)?;
            out.long(most)?;
            out.done()
        };
        // One without an answer is one without a file: the reader goes on,
        // and finds at its own answer that nobody is there.
        ask(output).map_err(|_| Refusal::Missing)?;
        match In::new(input).number().map_err(|_| Refusal::Missing)? {
            0 => file(input, most).map_err(|_| Refusal::Missing),
            refusal => Err(Refusal::of_number(refusal)),
        }
    }
}
