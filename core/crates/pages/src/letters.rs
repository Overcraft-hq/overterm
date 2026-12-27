//! A page's words. A PDF has no text, only letters at places: words and lines
//! are what lies beside and below one another. They come in the order they are
//! drawn, which is the order to read them in for nearly every program that
//! writes PDF.

use std::collections::HashMap;

use hayro::hayro_interpret::font::{Glyph, GlyphRun};
use hayro::hayro_interpret::hayro_cmap::{BfString, WritingMode};
use hayro::hayro_interpret::util::TransformExt as _;
use hayro::hayro_interpret::{
    BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps,
    InterpreterCache, InterpreterSettings, SoftMask, interpret_page,
};
use hayro::hayro_syntax::page::Page;
use hayro::kurbo::{Affine, BezPath, Point, Rect, Vec2};
use unicode_bidi::{BidiClass, BidiInfo, Level, bidi_class};
use unicode_normalization::UnicodeNormalization as _;

/// More letters than this a page has only to fill the memory.
pub(crate) const MOST: usize = 1_000_000;

/// The words of a page, and where each letter of `text` is: left, top, right
/// and bottom, in points from the page's upper left corner. A space or a line's
/// end that isn't in the file has a place too, without width.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Letters {
    pub text: String,
    pub places: Vec<[f32; 4]>,
}

/// In parts of a letter's height. Between the letters of a word there is a
/// tenth at most, however they are spaced; a word space is a fifth or more,
/// even in a line that was squeezed.
const WORD: f64 = 0.16;
/// So far beside the line another one begins: what is raised or lowered in a
/// line is less.
const LINE: f64 = 0.6;
/// So far back it does too: an accent goes half a letter back.
const BACK: f64 = 1.2;
/// Drawn again as near as this a letter is the same one, made bold or given a
/// shadow. The narrowest letters are further from one another.
const AGAIN: f64 = 0.08;

pub(crate) fn letters<'a>(
    page: &'a Page<'a>,
    cache: &InterpreterCache<'a>,
    settings: &InterpreterSettings,
) -> Letters {
    let (width, height) = page.render_dimensions();
    let paper = Rect::new(0.0, 0.0, width.into(), height.into());
    let place = page.initial_transform(true).to_kurbo();
    let mut context = Context::new(place, paper, cache, page.xref(), settings.clone());
    let mut hand =
        Hand { letters: Letters::default(), count: 0, paper, last: None, seen: HashMap::new() };
    interpret_page(page, &mut context, &mut hand);
    as_read(hand.letters)
}

/// Hebrew and Arabic stand in the file as they are seen, from the left to the
/// right, and are read the other way: the lines that have some are turned
/// round, all but the numbers and the Latin words in them.
fn as_read(letters: Letters) -> Letters {
    if !letters.text.chars().any(is_leftward) {
        return letters;
    }
    let mut read = Letters::default();
    let mut first = 0;
    for line in letters.text.split_inclusive('\n') {
        let text = line.trim_end_matches('\n');
        let places = &letters.places[first..first + line.chars().count()];
        let strong = || text.chars().zip(places).filter(|(letter, _)| is_leftward(*letter));
        // Some programs write them as they are read.
        let steps = strong().zip(strong().skip(1)).map(|(one, next)| next.1[0] - one.1[0]);
        let is_seen = steps.fold(0, |sum, step| sum + if step < 0.0 { -1 } else { 1 }) > 0;
        if is_seen {
            let latin = text.chars().filter(|letter| bidi_class(*letter) == BidiClass::L).count();
            let level = if strong().count() >= latin { Level::rtl() } else { Level::ltr() };
            let info = BidiInfo::new(text, Some(level));
            let levels: Vec<Level> = text.char_indices().map(|(at, _)| info.levels[at]).collect();
            let written: Vec<char> = text.chars().collect();
            for at in BidiInfo::reorder_visual(&levels) {
                read.text.push(written[at]);
                read.places.push(places[at]);
            }
        } else {
            read.text.push_str(text);
            read.places.extend_from_slice(&places[..text.chars().count()]);
        }
        if line.len() > text.len() {
            read.text.push('\n');
            read.places.extend(places.last());
        }
        first += places.len();
    }
    read
}

struct Hand {
    letters: Letters,
    count: usize,
    paper: Rect,
    last: Option<Last>,
    /// Where which letters were drawn, in fifths of their height.
    seen: HashMap<(char, i64, i64), Point>,
}

/// The letter before.
#[derive(Clone, Copy)]
struct Last {
    end: Point,
    along: Vec2,
    height: f64,
}

impl Hand {
    /// `place` takes thousandths of the letter's height to the page.
    fn letter(&mut self, said: &BfString, place: Affine, advance: f64, is_upright: bool) {
        let (from, to) = if is_upright {
            // Written downwards, each around its middle.
            (Point::new(advance / 2.0, 880.0), Point::new(advance / 2.0, -120.0))
        } else {
            (Point::ZERO, Point::new(advance, 0.0))
        };
        let (start, end) = (place * from, place * to);
        let height = (place * Point::new(0.0, 1000.0) - place * Point::ZERO).hypot();
        let is_there = start.is_finite() && end.is_finite() && height > 0.0 && height < 1e6;
        if !is_there || self.count >= MOST {
            return;
        }
        let mut letters: Vec<char> = match said {
            BfString::Char(letter) => written(*letter),
            BfString::String(text) => text.chars().flat_map(written).collect(),
        };
        if letters.len() > 1 && letters.iter().any(|letter| is_leftward(*letter)) {
            // Turned round with the line they are in.
            letters.reverse();
        }
        let Some(first) = letters.first().copied() else { return };
        let area = place.transform_rect_bbox(Rect::new(0.0, -210.0, advance, 790.0));
        if !self.paper.contains(area.center()) || self.is_again(first, start, height) {
            return;
        }
        let along = if (end - start).hypot() > height * 0.01 {
            (end - start).normalize()
        } else {
            self.last.map_or(Vec2::new(1.0, 0.0), |last| last.along)
        };
        self.part(start, along, height, first == ' ');
        let count = letters.len() as f64;
        for (number, letter) in letters.into_iter().enumerate() {
            let part = |number: f64| advance * number / count;
            let (left, right) = (part(number as f64), part(number as f64 + 1.0));
            self.put(letter, place.transform_rect_bbox(Rect::new(left, -210.0, right, 790.0)));
        }
        self.last = Some(Last { end, along, height });
    }

    /// A space or a new line, if there is one between the last letter and here.
    fn part(&mut self, start: Point, along: Vec2, height: f64, is_space: bool) {
        let Some(last) = self.last else { return };
        let gap = start - last.end;
        let height = last.height.max(height);
        let (ahead, beside) = (gap.dot(last.along) / height, gap.cross(last.along) / height);
        let is_another = beside.abs() > LINE || ahead < -BACK || last.along.dot(along) < 0.9;
        let before = self.letters.text.chars().next_back();
        let letter = if is_another {
            '\n'
        } else if ahead > WORD && !is_space && before != Some(' ') {
            ' '
        } else {
            return;
        };
        if let Some(place) = self.letters.places.last() {
            let [_, top, right, bottom] = *place;
            self.letters.text.push(letter);
            self.letters.places.push([right, top, right, bottom]);
        }
    }

    fn put(&mut self, letter: char, area: Rect) {
        self.count += 1;
        self.letters.text.push(letter);
        self.letters.places.push([area.x0, area.y0, area.x1, area.y1].map(|side| side as f32));
    }

    fn is_again(&mut self, letter: char, at: Point, height: f64) -> bool {
        let cell = height / 5.0;
        let [column, row] = [at.x, at.y].map(|side| (side / cell).round() as i64);
        for (x, y) in (-1..=1).flat_map(|x| (-1..=1).map(move |y| (x, y))) {
            let seen = self.seen.get(&(letter, column.saturating_add(x), row.saturating_add(y)));
            if seen.is_some_and(|seen| (at - *seen).hypot() < height * AGAIN) {
                return true;
            }
        }
        self.seen.insert((letter, column, row), at);
        false
    }
}

/// A letter as somebody would type it: two that are drawn as one are two, a
/// form that only stands at a word's end is the letter, and what only tells a
/// program something is nothing.
fn written(letter: char) -> Vec<char> {
    match letter {
        '\t' | '\u{A0}' => vec![' '],
        // Latin ligatures, the forms of Hebrew and Arabic letters, and signs
        // that are drawn as a Chinese letter is.
        '\u{FB00}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFC}' | '\u{2E80}'..='\u{2FD5}' => {
            let letters: Vec<char> = std::iter::once(letter).nfkc().collect();
            // A mark that has no letter under it is given a space.
            if letters.contains(&' ') { vec![letter] } else { letters }
        }
        // Controls, and what turns the text around it the other way.
        '\u{200B}'..='\u{200F}'
        | '\u{202A}'..='\u{202E}'
        | '\u{2060}'..='\u{2069}'
        | '\u{FEFF}'
        | '\u{FFFD}'
        | '\u{FFFE}'
        | '\u{FFFF}' => Vec::new(),
        letter if letter.is_control() => Vec::new(),
        _ => vec![letter],
    }
}

/// Hebrew, Arabic and what else is written from the right.
fn is_leftward(letter: char) -> bool {
    matches!(bidi_class(letter), BidiClass::R | BidiClass::AL)
}

impl<'a> Device<'a> for Hand {
    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, _: &DrawMode) {
        let is_upright = run.writing_mode() == WritingMode::Vertical;
        for glyph in run.glyphs() {
            let Some(said) = glyph.as_unicode() else { continue };
            let advance = match &**glyph {
                Glyph::Outline(glyph) => glyph.advance_width(),
                Glyph::Type3(glyph) => glyph.advance_width(),
            };
            let advance = f64::from(advance.unwrap_or(500.0)).clamp(0.0, 10_000.0);
            self.letter(&said, props.transform * glyph.transform(), advance, is_upright);
        }
    }

    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'a>, _: &DrawMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(
        &mut self,
        _: f32,
        _: Option<SoftMask<'a>>,
        _: BlendMode,
        _: bool,
        _: bool,
    ) {
    }
    fn draw_image(&mut self, _: Image<'a, '_>, _: ImageDrawProps<'a>) {}
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As it is seen, a letter beside the other, however the lines are read.
    fn seen(text: &str, step: f32) -> Letters {
        let places = text.chars().scan(0.0, |left, letter| {
            let place = [*left, 0.0, *left + step.abs(), 10.0];
            *left = if letter == '\n' { 0.0 } else { *left + step };
            Some(place)
        });
        Letters { text: text.to_owned(), places: places.collect() }
    }

    #[test]
    fn hebrew_and_arabic_are_read_from_the_right() {
        // Written here as the letters stand on the paper, from the left.
        let shown = "one 1\n\u{5DD}\u{5D5}\u{5DC}\u{5E9} 12 abc\nabc def \u{5D1}\u{5D0}";
        let read = as_read(seen(shown, 5.0));
        // The word at the right is the first one of a Hebrew line; a line that
        // is mostly Latin begins on the left.
        let expected = "one 1\nabc 12 \u{5E9}\u{5DC}\u{5D5}\u{5DD}\nabc def \u{5D0}\u{5D1}";
        assert_eq!(read.text, expected);
        assert_eq!(read.places.len(), read.text.chars().count());
        // Each letter kept its place.
        let at = |text: &str, letter: char| text.chars().position(|one| one == letter).unwrap();
        let before = seen(shown, 5.0);
        for letter in ['\u{5E9}', '\u{5DD}', '2', 'n'] {
            let (old, new) = (at(shown, letter), at(expected, letter));
            assert_eq!(before.places[old], read.places[new], "{letter}");
        }
        // Drawn in the order it is read in, it stays.
        let logical = seen("\u{5E9}\u{5DC}\u{5D5}\u{5DD}", -5.0);
        assert_eq!(as_read(logical.clone()), logical);
    }

    #[test]
    fn what_is_drawn_as_one_is_the_letters_somebody_types() {
        for (drawn, typed) in [
            ('\u{FB03}', "ffi"),
            ('\u{A0}', " "),
            ('\u{2F64}', "\u{7528}"),
            ('\u{FEFB}', "\u{644}\u{627}"),
            ('\u{FE8D}', "\u{627}"),
            ('\u{200F}', ""),
            ('\u{7}', ""),
            ('\u{FFFD}', ""),
            ('é', "é"),
            ('½', "½"),
        ] {
            assert_eq!(written(drawn).into_iter().collect::<String>(), typed, "{drawn:?}");
        }
    }
}
