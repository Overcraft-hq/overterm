use std::fs::File;
use std::io::{self, Write};
use std::sync::Arc;

use hayro::RenderCache;
use hayro::hayro_interpret::{InterpreterCache, InterpreterSettings};
use hayro::hayro_syntax::page::Page;
use hayro::hayro_syntax::{LoadPdfError, Pdf};
use overterm_reader::wire::{self, In, Out, Unsent, receive, sound};
use overterm_reader::{Room, Way, close, held};
use overterm_typefaces::Asked;

use super::{FILE, MAGIC, PAGES, Password, VERSION, asks, said};
use crate::draw::{Area, draw};
use crate::fonts;
use crate::letters::letters;

/// `hayro` goes fifty forms deep and no deeper, which takes a few MB in a
/// build for debugging. Only set aside.
const STACK: usize = 64 << 20;

/// What letters and colours are kept for the next page may take so much.
const KEPT: usize = 256 << 20;

/// All of the program: one document in from standard input, then an answer to
/// every question until nobody asks any more. Its `main` does nothing else.
pub fn run() -> ! {
    overterm_reader::run(STACK, serve)
}

fn serve(mut input: File, mut output: File) -> io::Result<()> {
    let Ok(Request { room, password }) = Request::read(&mut input) else {
        return Err(io::ErrorKind::InvalidData.into());
    };
    let too_much = |_: &str| said::TOO_MUCH.to_le_bytes().to_vec();
    // Nothing of the file has been read yet.
    if close(room, Way::None, &output, too_much).is_err() {
        let sentence = "The PDF reader couldn't be closed off from the rest of this computer, so nothing was read.";
        return say(sentence, &mut output);
    }
    let bytes = match receive(&mut input, FILE) {
        Ok(bytes) => bytes,
        Err(Unsent::TooLong) => return say("This file grew while it was read.", &mut output),
        Err(Unsent::Damaged) => return Err(io::ErrorKind::InvalidData.into()),
    };
    match Pdf::new_with_password(bytes, password.text()) {
        Ok(pdf) if (1..=PAGES).contains(&pdf.pages().len()) => attend(&pdf, input, output)?,
        // `hayro` doesn't let anybody name the kinds of this one.
        Err(LoadPdfError::Decryption(why)) => match &*format!("{why:?}") {
            "PasswordProtected" => output.write_all(&said::LOCKED.to_le_bytes())?,
            _ => say("This PDF is locked in a way that Overterm can't open.", &mut output)?,
        },
        _ => say(super::document::DAMAGED, &mut output)?,
    }
    // The system is faster at giving the memory back.
    std::process::exit(0)
}

/// As long as there are questions.
fn attend(pdf: &Pdf, input: File, output: File) -> io::Result<()> {
    let (input, output) = (Arc::new(input), Arc::new(output));
    let pages: Vec<&Page> = pdf.pages().iter().collect();
    let mut to = &*output;
    let mut out = Out::new(&mut to);
    out.number(said::OPEN)?;
    out.count(pages.len())?;
    for page in &pages {
        let (width, height) = page.render_dimensions();
        out.list(&[width, height])?;
    }
    out.done()?;
    let asked = Asked::new(Arc::clone(&input), Arc::clone(&output), said::FONT);
    let settings =
        InterpreterSettings { font_resolver: fonts::resolver(asked), ..Default::default() };
    let at_first = held();
    let (mut looks, mut words) = (RenderCache::new(), InterpreterCache::new());
    loop {
        let mut from = &*input;
        // The end, usually: nobody looks at it any more.
        let Ok(question) = Question::read(&mut from) else { return Ok(()) };
        let page = |number: u32| {
            pages.get(number as usize).copied().ok_or(io::Error::from(io::ErrorKind::InvalidData))
        };
        let mut to = &*output;
        match question {
            Question::Draw(area) => {
                let picture = draw(page(area.page)?, &area, &looks, &settings);
                let mut out = Out::new(&mut to);
                out.number(said::PICTURE)?;
                out.bytes(&picture.bgra)?;
                out.done()?;
            }
            Question::Read(number) => {
                let letters = letters(page(number)?, &words, &settings);
                let mut out = Out::new(&mut to);
                out.number(said::LETTERS)?;
                out.count(letters.text.len())?;
                out.bytes(letters.text.as_bytes())?;
                out.count(letters.places.len())?;
                out.list(letters.places.as_flattened())?;
                out.done()?;
            }
        }
        if held() > at_first + KEPT {
            (looks, words) = (RenderCache::new(), InterpreterCache::new());
        }
    }
}

fn say(sentence: &str, out: &mut dyn Write) -> io::Result<()> {
    let mut out = Out::new(out);
    out.number(said::ERROR)?;
    out.text(sentence)?;
    out.done()
}

/// What the app says before the file.
pub(super) struct Request {
    pub room: Room,
    /// Nothing for a file that needs none.
    pub password: Password,
}

impl Request {
    pub fn write(&self, out: &mut dyn Write) -> io::Result<()> {
        let mut out = Out::new(out);
        out.head(MAGIC, VERSION)?;
        self.room.write(&mut out)?;
        out.text(self.password.text())?;
        out.done()
    }

    fn read(input: &mut File) -> wire::Result<Self> {
        let mut input = In::new(input);
        input.head(MAGIC, VERSION)?;
        Ok(Self { room: Room::read(&mut input)?, password: input.text()?.into() })
    }
}

/// What it says then, as often as it wants.
#[derive(Clone, Copy)]
pub(super) enum Question {
    Draw(Area),
    Read(u32),
}

impl Question {
    pub fn write(self, out: &mut dyn Write) -> io::Result<()> {
        let mut out = Out::new(out);
        match self {
            Self::Draw(Area { page, scale, left, top, width, height }) => {
                out.list(&[asks::DRAW, page, scale.to_bits(), left, top, width, height])?;
            }
            Self::Read(page) => out.list(&[asks::READ, page])?,
        }
        out.done()
    }

    fn read(input: &mut dyn io::Read) -> wire::Result<Self> {
        let mut input = In::new(input);
        match input.number()? {
            asks::DRAW => {
                let page = input.number()?;
                let [scale] = input.array()?;
                let [left, top, width, height] =
                    [input.number()?, input.number()?, input.number()?, input.number()?];
                let area = Area { page, scale, left, top, width, height };
                sound(area.is_sound())?;
                Ok(Self::Draw(area))
            }
            asks::READ => Ok(Self::Read(input.number()?)),
            _ => Err(wire::Damaged),
        }
    }
}
