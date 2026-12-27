use std::cell::RefCell;
use std::fs::File;
use std::io::{self, Read, Write};

use overterm_reader::wire::{In, Out, Unsent, receive};
use overterm_reader::{Cancel, Room, Way, close};

use super::said;
use crate::error::{Error, Kind, Result};
use crate::limits::{Job, Limits};
use crate::siblings::{Refusal, Siblings};
use crate::wire::{self, MAGIC, VERSION};

/// Room for what reads a file nested as deep as it may be: more than a
/// program's first thread has on Windows.
const STACK: usize = 16 << 20;

/// All of the reading program: one file in from standard input, one answer to
/// standard output, and the end. Its `main` does nothing else.
pub fn run() -> ! {
    overterm_reader::run(STACK, serve)
}

fn serve(mut input: File, mut output: File) -> io::Result<()> {
    let Ok(Request { name, limits, room }) = Request::read(&mut input) else {
        return Err(io::ErrorKind::InvalidData.into());
    };
    let too_much = |sentence: &str| {
        let mut said = Vec::new();
        // To memory, which doesn't fail.
        let _ = say(&Error::too_large(sentence), &mut said);
        said
    };
    // Nothing of the file has been read yet.
    if close(room, Way::None, &output, too_much).is_err() {
        let error = Error::new(
            Kind::Reader,
            "The 3D reader couldn't be closed off from the rest of this computer, so nothing was read.",
        );
        return say(&error, &mut output);
    }
    let bytes = match receive(&mut input, limits.file_bytes.max(limits.cad_bytes)) {
        Ok(bytes) => bytes,
        Err(Unsent::TooLong) => {
            return say(&Error::too_large("This file grew while it was read."), &mut output);
        }
        Err(Unsent::Damaged) => return Err(io::ErrorKind::InvalidData.into()),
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
    pub room: Room,
}

impl Request {
    pub fn write(&self, out: &mut dyn Write) -> io::Result<()> {
        let mut out = Out::new(out);
        out.head(MAGIC, VERSION)?;
        out.text(&self.name)?;
        self.room.write(&mut out)?;
        for number in self.limits.numbers() {
            out.long(number)?;
        }
        out.done()
    }

    fn read(input: &mut dyn Read) -> Result<Self> {
        let mut input = In::new(input);
        input.head(MAGIC, VERSION)?;
        let name = input.text()?;
        let room = Room::read(&mut input)?;
        let mut numbers = Limits::default().numbers();
        for number in &mut numbers {
            *number = input.long()?;
        }
        Ok(Self { name, limits: Limits::of_numbers(numbers), room })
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
            0 => receive(input, most).map_err(|_| Refusal::Missing),
            refusal => Err(Refusal::of_number(refusal)),
        }
    }
}
