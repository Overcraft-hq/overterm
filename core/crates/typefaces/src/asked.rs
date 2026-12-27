use std::collections::HashMap;
use std::fmt;
use std::fs::File;
use std::sync::{Arc, Mutex, PoisonError};

use overterm_reader::wire::{self, Damaged, In, Out, receive};

use crate::{FILE, Face, Wanted, answer};

/// The program's side: every font is asked for once.
#[derive(Debug)]
pub struct Asked {
    input: Arc<File>,
    output: Arc<File>,
    /// Said before every question.
    ask: u32,
    known: Mutex<Known>,
}

#[derive(Debug, Default)]
struct Known {
    answers: HashMap<Wanted, Option<Face>>,
    files: HashMap<u32, Arc<Vec<u8>>>,
}

/// One that the app handed in: the file, and which font in it.
#[derive(Clone)]
pub struct Font {
    pub face: Face,
    pub bytes: Arc<Vec<u8>>,
}

/// Without the bytes.
impl fmt::Debug for Font {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Font({:?}, {} bytes)", self.face, self.bytes.len())
    }
}

impl Asked {
    /// Over the program's two pipes, on which nobody else talks while a font
    /// is asked for.
    pub fn new(input: Arc<File>, output: Arc<File>, ask: u32) -> Self {
        Self { input, output, ask, known: Mutex::default() }
    }

    /// Nobody is left at the other end if there is no answer: then there is no
    /// font, and the end of what is drawn is soon found out.
    pub fn find(&self, wanted: Wanted) -> Option<Font> {
        let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        let face = match known.answers.get(&wanted) {
            Some(face) => *face,
            None => {
                let face = self.ask(&wanted, &mut known.files).ok().flatten();
                known.answers.insert(wanted, face);
                face
            }
        }?;
        Some(Font { face, bytes: Arc::clone(known.files.get(&face.file)?) })
    }

    fn ask(
        &self,
        wanted: &Wanted,
        files: &mut HashMap<u32, Arc<Vec<u8>>>,
    ) -> wire::Result<Option<Face>> {
        let mut output = &*self.output;
        let mut out = Out::new(&mut output);
        let asked = out.number(self.ask).and_then(|()| wanted.write(&mut out));
        asked.and_then(|()| out.done()).map_err(|_| Damaged)?;
        let mut file = &*self.input;
        let mut input = In::new(&mut file);
        let what = input.number()?;
        if what == answer::NONE {
            return Ok(None);
        }
        let face = Face { file: input.number()?, index: input.number()? };
        if what == answer::NEW {
            let bytes = receive(&mut file, FILE).map_err(|_| Damaged)?;
            files.insert(face.file, Arc::new(bytes));
        }
        Ok(Some(face))
    }
}
