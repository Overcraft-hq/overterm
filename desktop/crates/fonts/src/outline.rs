//! The outlines of the symbols, for where the system's text drawing can't be
//! asked for them (Linux; docs/rust.md, The fonts inside the app).

use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, MetadataProvider};

/// The symbols font, read.
pub struct Symbols {
    font: FontRef<'static>,
}

/// A piece of an outline. Places are in the font's size, 1.0 being the whole
/// of it: from the character's left end and its baseline, down being more.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Piece {
    Move(f32, f32),
    Line(f32, f32),
    /// Where the curve is drawn to, then where it ends.
    Curve(f32, f32, f32, f32),
    Close,
}

/// A character's outline, filled where it winds around.
pub struct Outline {
    pub pieces: Vec<Piece>,
    pub advance: f32,
}

impl Symbols {
    /// None if the file inside the app can't be read, which a test rules out.
    pub fn new() -> Option<Self> {
        FontRef::new(crate::SYMBOL).ok().map(|font| Self { font })
    }

    /// How far the font reaches over its baseline, and below it.
    pub fn height(&self) -> (f32, f32) {
        let metrics = self.font.metrics(units(), LocationRef::default());
        (metrics.ascent / self.size(), metrics.descent.abs() / self.size())
    }

    fn size(&self) -> f32 {
        f32::from(self.font.metrics(units(), LocationRef::default()).units_per_em)
    }

    pub fn outline(&self, char: char) -> Option<Outline> {
        let glyph = self.font.charmap().map(char)?;
        let mut drawn = Drawn { pieces: Vec::new(), size: self.size() };
        let settings = DrawSettings::unhinted(units(), LocationRef::default());
        self.font.outline_glyphs().get(glyph)?.draw(settings, &mut drawn).ok()?;
        let widths = self.font.glyph_metrics(units(), LocationRef::default());
        let advance = widths.advance_width(glyph)? / drawn.size;
        (!drawn.pieces.is_empty()).then_some(Outline { pieces: drawn.pieces, advance })
    }
}

/// Read as the file has them, which loses nothing.
fn units() -> Size {
    Size::unscaled()
}

struct Drawn {
    pieces: Vec<Piece>,
    size: f32,
}

impl OutlinePen for Drawn {
    fn move_to(&mut self, x: f32, y: f32) {
        self.pieces.push(Piece::Move(x / self.size, -y / self.size));
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.pieces.push(Piece::Line(x / self.size, -y / self.size));
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let part = |units: f32| units / self.size;
        self.pieces.push(Piece::Curve(part(x1), -part(y1), part(x), -part(y)));
    }

    /// Only the outlines of the other kind of file have them.
    fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, x: f32, y: f32) {
        self.line_to(x, y);
    }

    fn close(&mut self) {
        self.pieces.push(Piece::Close);
    }
}
