use std::fs::File;
use std::io::{self, Write};
use std::sync::Arc;

use overterm_reader::wire::{self, In, Out, Unsent, receive, sound};
use overterm_reader::{Room, Way, close};

use super::{MAGIC, VERSION, said, task};
use crate::bitmap::Bitmap;
use crate::coding::Coding;
use crate::decode::{self, FILE, Picture};
use crate::fonts::Handed;
use crate::{moving, svg};

/// All of the reading program: one file in from standard input, its pixels to
/// standard output, and the end. Its `main` does nothing else.
pub fn run() -> ! {
    overterm_reader::run(svg::STACK, serve)
}

fn serve(mut input: File, mut output: File) -> io::Result<()> {
    let Ok(Request { task, coding, room }) = Request::read(&mut input) else {
        return Err(io::ErrorKind::InvalidData.into());
    };
    let too_much = |sentence: &str| {
        let mut said = Vec::new();
        // To memory, which doesn't fail.
        let _ = say(sentence, &mut said);
        said
    };
    #[cfg(target_os = "macos")]
    if coding == Coding::Heic {
        crate::heic::prepare();
    }
    let way = if coding == Coding::Heic { Way::VideoDecoder } else { Way::None };
    // Nothing of the file has been read yet.
    if close(room, way, &output, too_much).is_err() {
        let sentence = "The picture reader couldn't be closed off from the rest of this computer, so nothing was read.";
        return say(sentence, &mut output);
    }
    let bytes = match receive(&mut input, FILE) {
        Ok(bytes) => bytes,
        Err(Unsent::TooLong) => return say("This file grew while it was read.", &mut output),
        Err(Unsent::Damaged) => return Err(io::ErrorKind::InvalidData.into()),
    };
    if task == task::MOVING {
        play(&bytes, coding, &mut output)?;
    } else {
        let (input, own) = (Arc::new(input), Arc::new(output));
        let read = decode::decode(&bytes, coding, &Handed::new(&input, &own, said::FONT));
        let mut output = &*own;
        match read {
            Ok(picture) => show(&picture, &mut output)?,
            Err(sentence) => say(&sentence, &mut output)?,
        }
    }
    // The system is faster at giving a picture's memory back.
    std::process::exit(0)
}

/// From the first on, as often as the file says. The next is made when the
/// last is on its way: the pipe takes no more until somebody reads.
fn play(bytes: &[u8], coding: Coding, output: &mut File) -> io::Result<()> {
    let mut round = 0;
    while let Some(moments) = moving::moments(bytes, coding) {
        let times = moments.times;
        let mut has_shown = false;
        for moment in moments {
            // Damaged from here on: what came before is shown again.
            let Ok(moment) = moment else { break };
            has_shown = true;
            let mut out = Out::new(output);
            out.number(said::MOMENT)?;
            out.long(moment.lasts.as_millis() as u64)?;
            write_bitmap(&moment.bitmap, &mut out)?;
            out.done()?;
        }
        round += 1;
        if !has_shown || times.is_some_and(|times| round >= times) {
            break;
        }
    }
    output.write_all(&said::END.to_le_bytes())
}

fn show(picture: &Picture, output: &mut dyn Write) -> io::Result<()> {
    let mut out = Out::new(output);
    out.number(said::PICTURE)?;
    out.list(&[picture.size.0, picture.size.1, u32::from(picture.does_move)])?;
    out.text(picture.note.unwrap_or_default())?;
    write_bitmap(&picture.bitmap, &mut out)?;
    out.done()
}

fn write_bitmap(bitmap: &Bitmap, out: &mut Out) -> io::Result<()> {
    out.count(bitmap.width)?;
    out.count(bitmap.height)?;
    out.bytes(bitmap.rgba.as_flattened())
}

fn say(sentence: &str, out: &mut dyn Write) -> io::Result<()> {
    let mut out = Out::new(out);
    out.number(said::ERROR)?;
    out.text(sentence)?;
    out.done()
}

/// What the app says before the file.
pub(super) struct Request {
    pub task: u32,
    pub coding: Coding,
    pub room: Room,
}

impl Request {
    pub fn write(&self, out: &mut dyn Write) -> io::Result<()> {
        let mut out = Out::new(out);
        out.head(MAGIC, VERSION)?;
        out.number(self.task)?;
        out.place(Coding::ALL.iter().position(|coding| *coding == self.coding))?;
        self.room.write(&mut out)?;
        out.done()
    }

    fn read(input: &mut File) -> wire::Result<Self> {
        let mut input = In::new(input);
        input.head(MAGIC, VERSION)?;
        let task = input.number()?;
        sound([task::STILL, task::MOVING].contains(&task))?;
        let coding = *Coding::ALL.get(input.number()? as usize).ok_or(wire::Damaged)?;
        Ok(Self { task, coding, room: Room::read(&mut input)? })
    }
}
