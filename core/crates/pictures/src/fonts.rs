//! A drawing's fonts, as `usvg` asks for them: each from the app, and kept for
//! the drawing.

use std::collections::HashMap;
use std::fs::File;
use std::sync::{Arc, Mutex, PoisonError};

use overterm_typefaces::{Asked, Face, Family, Font, Generic, Style, Wanted};
use resvg::usvg::fontdb::{Database, ID, Source};
use resvg::usvg::{self, FontResolver, FontStretch, FontStyle};
use svgtypes::FontFamily;

/// Where a drawing's fonts come from.
pub(crate) trait Fonts: Send + Sync {
    fn resolver(&self) -> FontResolver<'_>;
}

/// For what has no words.
#[cfg(test)]
pub(crate) struct NoFonts;

#[cfg(test)]
impl Fonts for NoFonts {
    fn resolver(&self) -> FontResolver<'_> {
        FontResolver::default()
    }
}

/// Those of the app.
pub(crate) struct Handed {
    asked: Asked,
    faces: Mutex<HashMap<Face, ID>>,
}

impl Handed {
    /// `ask` is said before every question.
    pub fn new(input: &Arc<File>, output: &Arc<File>, ask: u32) -> Self {
        let asked = Asked::new(Arc::clone(input), Arc::clone(output), ask);
        Self { asked, faces: Mutex::default() }
    }

    fn find(&self, wanted: Wanted, fonts: &mut Arc<Database>) -> Option<ID> {
        let Font { face, bytes } = self.asked.find(wanted)?;
        let mut faces = self.faces.lock().unwrap_or_else(PoisonError::into_inner);
        if !faces.keys().any(|known| known.file == face.file) {
            let fonts = Arc::make_mut(fonts);
            for id in fonts.load_font_source(Source::Binary(bytes)) {
                if let Some(index) = fonts.face(id).map(|info| info.index) {
                    faces.insert(Face { index, ..face }, id);
                }
            }
        }
        faces.get(&face).copied()
    }

    fn face(&self, id: ID) -> Option<Face> {
        let faces = self.faces.lock().unwrap_or_else(PoisonError::into_inner);
        faces.iter().find(|(_, known)| **known == id).map(|(face, _)| *face)
    }
}

impl Fonts for Handed {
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

fn named(font: &usvg::Font) -> Wanted {
    let family = |family: &FontFamily| match family {
        FontFamily::Serif => Family::Generic(Generic::Serif),
        FontFamily::SansSerif => Family::Generic(Generic::Sans),
        FontFamily::Cursive => Family::Generic(Generic::Cursive),
        FontFamily::Fantasy => Family::Generic(Generic::Fantasy),
        FontFamily::Monospace => Family::Generic(Generic::Monospace),
        FontFamily::Named(name) => Family::Name(name.clone()),
    };
    Wanted::Named {
        families: font.families().iter().map(family).collect(),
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
            FontStyle::Normal => Style::Upright,
            FontStyle::Italic => Style::Italic,
            FontStyle::Oblique => Style::Oblique,
        },
    }
}
