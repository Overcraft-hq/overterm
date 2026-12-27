//! The process's side: every font is asked for once.

use std::collections::HashMap;
use std::fs::File;
use std::sync::{Arc, Mutex, PoisonError};

use overterm_reader::wire::{self, Damaged, In, Out, receive};
use resvg::usvg::fontdb::{Database, ID, Source};
use resvg::usvg::{Font, FontResolver, FontStretch, FontStyle};

use super::{FILE, Face, Family, Fonts, Wanted, answer};

pub(crate) struct Asked<'a>(Mutex<Talk<'a>>);

struct Talk<'a> {
    input: &'a File,
    output: &'a File,
    /// Said before every question.
    ask: u32,
    answers: HashMap<Wanted, Option<ID>>,
    faces: HashMap<Face, ID>,
}

impl<'a> Asked<'a> {
    pub fn new(input: &'a File, output: &'a File, ask: u32) -> Self {
        let (answers, faces) = Default::default();
        Self(Mutex::new(Talk { input, output, ask, answers, faces }))
    }

    /// Nobody is left at the other end if there is no answer: then there is no
    /// font, and the drawing's end is soon found out.
    fn find(&self, wanted: Wanted, fonts: &mut Arc<Database>) -> Option<ID> {
        let mut talk = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(known) = talk.answers.get(&wanted) {
            return *known;
        }
        let id = talk.ask(&wanted, fonts).ok().flatten();
        talk.answers.insert(wanted, id);
        id
    }

    fn face(&self, id: ID) -> Option<Face> {
        let talk = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        talk.faces.iter().find(|(_, known)| **known == id).map(|(face, _)| *face)
    }
}

impl Talk<'_> {
    fn ask(&mut self, wanted: &Wanted, fonts: &mut Arc<Database>) -> wire::Result<Option<ID>> {
        let mut out = Out::new(&mut self.output);
        let asked = out.number(self.ask).and_then(|()| wanted.write(&mut out));
        asked.and_then(|()| out.done()).map_err(|_| Damaged)?;
        let mut input = In::new(&mut self.input);
        let what = input.number()?;
        if what == answer::NONE {
            return Ok(None);
        }
        let face = Face { file: input.number()?, index: input.number()? };
        if what == answer::NEW {
            let bytes = receive(&mut self.input, FILE).map_err(|_| Damaged)?;
            let fonts = Arc::make_mut(fonts);
            for id in fonts.load_font_source(Source::Binary(Arc::new(bytes))) {
                if let Some(index) = fonts.face(id).map(|info| info.index) {
                    self.faces.insert(Face { index, ..face }, id);
                }
            }
        }
        Ok(self.faces.get(&face).copied())
    }
}

impl Fonts for Asked<'_> {
    fn resolver(&self) -> FontResolver<'_> {
        FontResolver {
            select_font: Box::new(|font, fonts| self.find(named(font), fonts)),
            select_fallback: Box::new(|letter, but, fonts| {
                let but = but.iter().filter_map(|id| self.face(*id)).collect();
                self.find(Wanted::With { letter, but }, fonts)
            }),
        }
    }
}

fn named(font: &Font) -> Wanted {
    Wanted::Named {
        families: font.families().iter().map(Family::of).collect(),
        weight: font.weight().into(),
        stretch: match font.stretch() {
            FontStretch::UltraCondensed => 1,
            FontStretch::ExtraCondensed => 2,
            FontStretch::Condensed => 3,
            FontStretch::SemiCondensed => 4,
            FontStretch::Normal => 5,
            FontStretch::SemiExpanded => 6,
            FontStretch::Expanded => 7,
            FontStretch::ExtraExpanded => 8,
            FontStretch::UltraExpanded => 9,
        },
        style: match font.style() {
            FontStyle::Normal => 0,
            FontStyle::Italic => 1,
            FontStyle::Oblique => 2,
        },
    }
}
