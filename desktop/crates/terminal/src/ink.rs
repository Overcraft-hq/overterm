//! Rows made ready to draw, and kept: only a row whose content changed is
//! shaped again.

use crate::icons::{Icon, Icons};
use crate::metrics::{FontMeasure, Metrics};
use crate::runs::{self, Line, Place, Span};
use crate::settings::{TerminalSettings, config_color, rgb};
use crate::sprites::{Shape, sprite};
use ghostty_vt::{CellWidth, Colors, Rgb, RowContent};
use gpui::{
    Font, FontFallbacks, FontFeatures, FontId, FontStyle, FontWeight, GlyphId, Hsla, Pixels,
    TextRun, Window, WindowTextSystem, px,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use unicode_segmentation::UnicodeSegmentation as _;

/// A character of the font's, where it stands on its row. Places are in the
/// pixels of the window, from the row's left end and its baseline.
#[derive(Clone, Copy)]
pub struct Glyph {
    pub x: f32,
    pub y: f32,
    pub font: FontId,
    pub id: GlyphId,
    pub size: Pixels,
    pub color: Hsla,
    pub emoji: bool,
    pub col: u16,
}

/// A row, ready to draw.
#[derive(Default)]
pub struct RowInk {
    pub backgrounds: Vec<(Range<u16>, Hsla)>,
    pub glyphs: Vec<Glyph>,
    /// By column.
    pub icons: Vec<(u16, Rc<Icon>, Hsla)>,
    /// In pixels of the screen, from the row's corner.
    pub shapes: Vec<(Shape, Hsla)>,
    pub lines: Vec<(Range<u16>, Line, Hsla)>,
}

pub fn color(rgb: Rgb) -> Hsla {
    gpui::Rgba {
        r: f32::from(rgb.r) / 255.0,
        g: f32::from(rgb.g) / 255.0,
        b: f32::from(rgb.b) / 255.0,
        a: 1.0,
    }
    .into()
}

/// The font at one size on one screen, and the rows drawn with it.
pub struct Inks {
    pub metrics: Metrics,
    size: Pixels,
    /// By whether it is bold, and italic after that; then for icons, and for
    /// emoji.
    fonts: [Font; 6],
    ids: [FontId; 6],
    /// Whether the last of them finds a font of colours.
    emoji: bool,
    /// The symbols font by itself, where it can't stand in for another.
    symbols: Option<Font>,
    /// The symbols drawn by us, where that font can't be had at all.
    icons: Option<Icons>,
    /// Those asked for an icon before that.
    before_icons: Vec<FontId>,
    /// How wide an ideograph would be in the person's font, had it any.
    ideograph: f32,
    /// How much larger than that font each other one is drawn, by its own.
    larger: RefCell<HashMap<FontId, Option<f32>>>,
    /// From the baseline up to the middle of the text.
    middle: f32,
    rows: HashMap<u64, Rc<RowInk>>,
    colors: Arc<Colors>,
    contrast: f32,
    /// How many rows were shaped since it was made.
    pub shaped: u64,
}

/// The place of the font for icons.
const ICONS: usize = 4;
/// And for emoji.
const EMOJI: usize = 5;

impl Inks {
    /// `size` is the font's, in the pixels of the window.
    pub fn new(
        settings: &TerminalSettings,
        size: f32,
        colors: &Arc<Colors>,
        window: &Window,
    ) -> Self {
        let system = window.text_system();
        let measured = size;
        let size = px(size);
        let features = FontFeatures(Arc::new(settings.font_features.clone()));
        let fallbacks = (!settings.fallbacks.is_empty())
            .then(|| FontFallbacks::from_fonts(settings.fallbacks.clone()));
        let named = |name: &String| Font {
            features: features.clone(),
            fallbacks: fallbacks.clone(),
            ..gpui::font(name.clone())
        };
        let mut asked = settings.fonts.iter().map(named);
        // One that isn't there is answered with another.
        let there = |font: &Font| {
            let id = system.resolve_font(font);
            system
                .get_font_for_id(id)
                .is_some_and(|found| found.family.eq_ignore_ascii_case(&font.family))
        };
        let plain = asked.clone().find(there).or_else(|| asked.next_back()).unwrap_or_default();
        let made = |own: &[String], weight, style| {
            let family = own.iter().map(named).find(there).unwrap_or_else(|| plain.clone());
            Font { weight, style, ..family }
        };
        let TerminalSettings { bold, italic, bold_italic, .. } = settings;
        let mut stand_in = settings.fallbacks.clone();
        stand_in.push(overterm_fonts::SYMBOLS.to_owned());
        // DirectWrite is given only fonts of the system's to stand in.
        let symbols =
            Some(gpui::font(overterm_fonts::SYMBOLS)).filter(|font| cfg!(windows) && there(font));
        // GPUI panics over a font it finds nothing for: only one that is there.
        let known = |font: &Font| system.all_font_names().iter().any(|name| *name == font.family);
        let asks = Some(gpui::font(overterm_fonts::EMOJI))
            .filter(|font| cfg!(target_os = "linux") && known(font));
        let plain_family = plain.family.clone();
        let fonts = [
            plain.clone(),
            made(bold, FontWeight::BOLD, FontStyle::Normal),
            made(italic, FontWeight::NORMAL, FontStyle::Italic),
            made(bold_italic, FontWeight::BOLD, FontStyle::Italic),
            Font { fallbacks: Some(FontFallbacks::from_fonts(stand_in)), ..plain.clone() },
            asks.unwrap_or(plain),
        ];
        let ids = [0, 1, 2, 3, 4, 5].map(|index| system.resolve_font(&fonts[index]));
        let advance = system.advance(ids[0], size, 'M').map_or(size * 0.6, |size| size.width);
        let measure = FontMeasure {
            advance: advance.into(),
            ascent: f32::from(system.ascent(ids[0], size)),
            descent: f32::from(system.descent(ids[0], size)).abs(),
            line_gap: 0.0,
            size: measured,
            // GPUI doesn't say where a font has its underline. This is our
            // own's, clear of the letters that go below the line.
            underline: (plain_family == overterm_fonts::TEXT).then_some(measured * 0.155),
        };
        // Without a font of colours there, emoji are found as they were.
        let emoji = fonts[EMOJI].family == overterm_fonts::EMOJI && {
            let text = "😀";
            let line = system.layout_line(text, size, &[text_run(&fonts[EMOJI], text.len())], None);
            line.runs.iter().any(|run| run.glyphs.iter().any(|glyph| glyph.is_emoji))
        };
        let middle = (measure.ascent - measure.descent) / 2.0;
        let metrics = Metrics::adjusted(
            measure,
            settings.line_height,
            settings.cell_height,
            window.scale_factor(),
        )
        .with_cursor(settings.cursor_thickness);
        // GPUI takes no font without an "m" there.
        let icons =
            if cfg!(target_os = "linux") { Icons::new(measured, middle, &metrics) } else { None };
        let stand_in = settings.fallbacks.iter().map(named).filter(there);
        let before_icons =
            std::iter::once(ids[0]).chain(stand_in.map(|font| system.resolve_font(&font)));
        Self {
            metrics,
            before_icons: before_icons.collect(),
            icons,
            emoji,
            size,
            fonts,
            ids,
            symbols,
            ideograph: ideograph(system, ids[0], size, advance.into()),
            larger: RefCell::default(),
            middle,
            rows: HashMap::new(),
            colors: Arc::clone(colors),
            contrast: settings.minimum_contrast,
            shaped: 0,
        }
    }

    pub fn family(&self) -> &str {
        &self.fonts[0].family
    }

    /// The row's drawing: the one made before, if it is the same row.
    pub fn row(&mut self, row: &RowContent, colors: &Arc<Colors>, window: &Window) -> Rc<RowInk> {
        if !Arc::ptr_eq(colors, &self.colors) {
            self.rows.clear();
            self.colors = Arc::clone(colors);
        }
        if let Some(ink) = self.rows.get(&row.version) {
            return Rc::clone(ink);
        }
        let ink = Rc::new(self.make(row, window));
        self.shaped += 1;
        self.rows.insert(row.version, Rc::clone(&ink));
        ink
    }

    /// Lets go of rows once there are far more than are shown. Some are worth
    /// keeping: scrolling back and forth shows them again.
    pub fn sweep(&mut self, shown: impl Iterator<Item = u64>, count: usize) {
        if self.rows.len() > count * 4 + 64 {
            let mut kept = HashMap::with_capacity(count * 2);
            for version in shown {
                if let Some(ink) = self.rows.remove(&version) {
                    kept.insert(version, ink);
                }
            }
            self.rows = kept;
        }
    }

    fn make(&self, row: &RowContent, window: &Window) -> RowInk {
        let behind = self.colors.background;
        // Lines and blocks a program draws keep the colours it chose for them.
        let drawn = row;
        let legible;
        let row = if self.contrast > 1.0 {
            legible = legible_row(row, behind, self.contrast);
            &legible
        } else {
            row
        };
        let mut ink = RowInk {
            backgrounds: runs::backgrounds(row)
                .into_iter()
                .map(|(cols, rgb)| (cols, color(rgb)))
                .collect(),
            lines: runs::lines(row, behind)
                .into_iter()
                .map(|(cols, line, rgb)| (cols, line, color(rgb)))
                .collect(),
            ..RowInk::default()
        };
        for (col, &cell) in row.cells.iter().enumerate() {
            let style = drawn.style(cell);
            if cell.clustered || cell.char < '\u{2500}' || style.invisible {
                continue;
            }
            let color = color(runs::ink(style, behind));
            let left = col as f32 * self.metrics.width;
            for shape in self.sprite(cell.char) {
                push(&mut ink.shapes, moved(shape, left), color);
            }
        }
        let ours = self.family() == overterm_fonts::TEXT;
        for span in runs::spans(row, ours, |text| self.is_emoji(text, window)) {
            let style = usize::from(span.bold) + 2 * usize::from(span.italic);
            let font = match (span.icons, span.emoji) {
                (true, _) => ICONS,
                (_, true) => EMOJI,
                _ => style,
            };
            let span = if span.icons { self.icons(span, row, &mut ink, window) } else { span };
            let mut glyphs = self.shape(&span.text, font, window, |byte| span.place(byte));
            // A family without a bold face answers with its plain one, and so
            // does one whose weights are all in one file, on Linux.
            if !span.icons && span.bold && self.ids[style] == self.ids[style - 1] {
                glyphs = twice(glyphs, self.metrics.line * 0.6 / self.metrics.scale);
            }
            ink.glyphs.extend(glyphs.into_iter().map(|glyph| {
                let cell = row.cells[usize::from(glyph.col)];
                Glyph { color: color(runs::ink(row.style(cell), behind)), ..glyph }
            }));
        }
        ink
    }

    /// Whether a cell's text is to be looked for in a font of colours. The
    /// person's own font comes before that, unless the text asks for colour.
    fn is_emoji(&self, text: &str, window: &Window) -> bool {
        if !self.emoji || !runs::is_emoji(text) {
            return false;
        }
        let mut chars = text.chars();
        let (first, alone) = (chars.next().unwrap_or(' '), chars.next().is_none());
        let has = || window.text_system().typographic_bounds(self.ids[0], self.size, first).is_ok();
        !alone || self.family() == overterm_fonts::TEXT || !has()
    }

    /// Puts the icons drawn by us in the row, and leaves the others.
    fn icons(&self, span: Span, row: &RowContent, ink: &mut RowInk, window: &Window) -> Span {
        let Some(icons) = &self.icons else { return span };
        let system = window.text_system();
        let mut left = Span { icons: true, ..Span::default() };
        for &(byte, place) in &span.cells {
            let Some(char) = span.text[byte..].chars().next() else { continue };
            let has = |id: &FontId| system.typographic_bounds(*id, self.size, char).is_ok();
            let icon = if char == ' ' || self.before_icons.iter().any(has) {
                None
            } else {
                icons.icon(char, place.room)
            };
            if let Some(icon) = icon {
                let style = row.style(row.cells[usize::from(place.col)]);
                let color = color(runs::ink(style, self.colors.background));
                ink.icons.push((place.col, icon, color));
            } else if char != ' ' {
                left.cells.push((left.text.len(), place));
                left.text.push(char);
            }
        }
        left
    }

    pub fn sprite(&self, char: char) -> Vec<Shape> {
        sprite(char, self.metrics.width, self.metrics.height, self.metrics.line)
    }

    /// Shapes text and puts each part of it in the cell `place` says its bytes
    /// are in, whatever width the font gives it.
    fn shape(
        &self,
        text: &str,
        font: usize,
        window: &Window,
        place: impl Fn(usize) -> Place,
    ) -> Vec<Glyph> {
        let system = window.text_system();
        let lacks = |char| system.typographic_bounds(self.ids[font], self.size, char).is_err();
        let symbols = self.symbols.as_ref().filter(|_| font == ICONS && text.chars().any(lacks));
        // A line can't begin in a font without a space: one goes before it.
        let before = usize::from(symbols.is_some());
        let layout = match symbols {
            Some(symbols) => {
                let runs = [text_run(&self.fonts[font], 1), text_run(symbols, text.len())];
                system.layout_line(format!(" {text}"), self.size, &runs, None)
            }
            None => system.layout_line(
                text,
                self.size,
                &[text_run(&self.fonts[font], text.len())],
                None,
            ),
        };
        // What stands in one cell goes together: a letter and its accents.
        struct Part {
            place: Place,
            left: f32,
            own: bool,
            /// For East Asian text: how much larger its font is drawn.
            larger: Option<f32>,
            from: usize,
        }
        let mut parts: Vec<Part> = Vec::new();
        let mut glyphs: Vec<(FontId, Glyph)> = Vec::new();
        for run in &layout.runs {
            for glyph in run.glyphs.iter() {
                let Some(index) = glyph.index.checked_sub(before) else { continue };
                let place = place(index);
                let left = f32::from(glyph.position.x);
                let own = run.font_id == self.ids[font];
                match parts.last_mut() {
                    Some(part) if part.place.col == place.col => {
                        part.left = part.left.min(left);
                        part.own &= own;
                    }
                    _ => {
                        let char = text[index..].chars().next().unwrap_or(' ');
                        let east = !glyph.is_emoji && (place.width > 1 || is_half_wide(char));
                        let larger =
                            if own || !east { None } else { self.larger(run.font_id, system) };
                        parts.push(Part { place, left, own, larger, from: glyphs.len() });
                    }
                }
                let glyph = Glyph {
                    x: left,
                    y: f32::from(glyph.position.y),
                    font: run.font_id,
                    id: glyph.id,
                    size: self.size,
                    color: Hsla::default(),
                    emoji: glyph.is_emoji,
                    col: place.col,
                };
                glyphs.push((run.font_id, glyph));
            }
        }
        let cell_width = self.metrics.width / self.metrics.scale;
        for (index, part) in parts.iter().enumerate() {
            let next = parts.get(index + 1);
            let end = next.map_or(f32::from(layout.width), |next| next.left);
            let Place { col, width, room } = part.place;
            let advance = end - part.left;
            let (scale, inset) = if part.own {
                (1.0, 0.0)
            } else if let Some(larger) = part.larger {
                // From the left end of its cells, as in Ghostty.
                (larger.min(f32::from(width) * cell_width / advance.max(1.0)), 0.0)
            } else if width > 1 {
                runs::fit(advance, f32::from(width) * cell_width)
            } else {
                runs::fit_narrow(advance, cell_width, room)
            };
            let from = f32::from(col) * cell_width + inset;
            let to = next.map_or(glyphs.len(), |next| next.from);
            for (_, glyph) in &mut glyphs[part.from..to] {
                glyph.x = from + (glyph.x - part.left) * scale;
                glyph.y *= scale;
                if font == ICONS && !part.own {
                    let (ascent, descent) = (
                        system.ascent(glyph.font, self.size),
                        system.descent(glyph.font, self.size),
                    );
                    let middle = (f32::from(ascent) - f32::from(descent).abs()) / 2.0;
                    glyph.y += middle * scale - self.middle;
                }
                glyph.size = self.size * scale;
            }
        }
        glyphs.into_iter().map(|(_, glyph)| glyph).collect()
    }

    /// How much larger another font is drawn for its ideographs to be as wide
    /// as the person's font would have them, as Ghostty does it. None for one
    /// that has no ideographs.
    fn larger(&self, font: FontId, system: &WindowTextSystem) -> Option<f32> {
        *self.larger.borrow_mut().entry(font).or_insert_with(|| {
            let drawn = system.typographic_bounds(font, self.size, '水').ok()?;
            let advance = system.advance(font, self.size, '水').ok()?.width;
            // One that says less than it draws is wrong about it.
            let right = advance > px(0.0) && drawn.size.width <= advance;
            // Korean ones narrower than their size would come out taller than
            // the letters beside them.
            right.then(|| self.ideograph / f32::from(advance.max(self.size)))
        })
    }

    /// Text of an input method's, in the pane's font: its glyphs by the cells
    /// it will take once it is typed, and how many those are.
    pub fn composed(&self, text: &str, color: Hsla, window: &Window) -> (Vec<Glyph>, u16) {
        let mut spans: Vec<Span> = Vec::new();
        let mut col = 0;
        for part in text.graphemes(true) {
            let emoji = self.is_emoji(part, window);
            let span = match spans.last_mut().filter(|span| span.emoji == emoji) {
                Some(span) => span,
                None => {
                    spans.push(Span { emoji, ..Span::default() });
                    spans.last_mut().expect("just pushed")
                }
            };
            // One picture, of however many characters.
            if runs::is_emoji(part) {
                span.cells.push((span.text.len(), Place { col, width: 2, room: 2 }));
                col += 2;
            } else {
                for (byte, char) in part.char_indices() {
                    let width = cells_of(char);
                    if width > 0 || span.cells.is_empty() {
                        let width = width.max(1);
                        span.cells
                            .push((span.text.len() + byte, Place { col, width, room: width }));
                        col += width;
                    }
                }
            }
            span.text.push_str(part);
        }
        let glyphs = spans.iter().flat_map(|span| {
            let font = if span.emoji { EMOJI } else { 0 };
            self.shape(&span.text, font, window, |byte| span.place(byte))
        });
        (glyphs.map(|glyph| Glyph { color, ..glyph }).collect(), col)
    }
}

fn text_run(font: &Font, len: usize) -> TextRun {
    TextRun {
        len,
        font: font.clone(),
        color: Hsla::default(),
        background_color: None,
        underline: None,
        strikethrough: None,
    }
}

/// As wide as the letters are high, all of them together, and no wider than two.
fn ideograph(system: &WindowTextSystem, font: FontId, size: Pixels, advance: f32) -> f32 {
    let bounds = (' '..='~').filter_map(|char| system.typographic_bounds(font, size, char).ok());
    let sides = bounds.filter(|bounds| bounds.size.height > px(0.0)).fold(None, |sides, bounds| {
        let (top, bottom) = (bounds.origin.y, bounds.origin.y + bounds.size.height);
        let (first, last) = sides.unwrap_or((top, bottom));
        Some((first.min(top), last.max(bottom)))
    });
    let two = advance * 2.0;
    sides.map_or(two, |(top, bottom)| f32::from(bottom - top).min(two))
}

/// Katakana and Hangul letters that take one cell.
fn is_half_wide(char: char) -> bool {
    matches!(char, '\u{ff61}'..='\u{ffdc}')
}

/// Letters drawn once more, a little to the right: bold where the font has none.
fn twice(glyphs: Vec<Glyph>, right: f32) -> Vec<Glyph> {
    let again = |glyph: &Glyph| (!glyph.emoji).then_some(Glyph { x: glyph.x + right, ..*glyph });
    glyphs.into_iter().flat_map(|glyph| [Some(glyph), again(&glyph)]).flatten().collect()
}

fn legible_row(row: &RowContent, background: Rgb, least: f32) -> RowContent {
    let mut row = RowContent {
        version: row.version,
        cells: row.cells.clone(),
        styles: row.styles.clone(),
        clusters: row.clusters.clone(),
        wrapped: row.wrapped,
    };
    for style in &mut row.styles {
        let behind = config_color(style.background.unwrap_or(background));
        style.foreground = rgb(config_color(style.foreground).legible_on(behind, least));
    }
    row
}

/// The columns a character takes, near enough for text being composed: what
/// is typed in the end is the terminal's to measure.
pub fn cells_of(char: char) -> u16 {
    match char {
        '\u{300}'..='\u{36f}' | '\u{3099}'..='\u{309a}' | '\u{200b}'..='\u{200f}' => 0,
        '\u{1100}'..='\u{115f}'
        | '\u{2e80}'..='\u{a4cf}'
        | '\u{ac00}'..='\u{d7a3}'
        | '\u{f900}'..='\u{faff}'
        | '\u{fe30}'..='\u{fe6f}'
        | '\u{ff00}'..='\u{ff60}'
        | '\u{ffe0}'..='\u{ffe6}'
        | '\u{1f300}'..='\u{1faff}'
        | '\u{20000}'..='\u{3fffd}' => 2,
        _ => 1,
    }
}

pub fn moved(shape: Shape, left: f32) -> Shape {
    match shape {
        Shape::Rect { x, y, w, h, alpha } => Shape::Rect { x: x + left, y, w, h, alpha },
        Shape::Polygon(points) => {
            Shape::Polygon(points.into_iter().map(|(x, y)| (x + left, y)).collect())
        }
    }
}

/// Adds a shape, as part of the last one where the two are one line: a rule
/// across the screen is then one rectangle.
fn push(shapes: &mut Vec<(Shape, Hsla)>, shape: Shape, color: Hsla) {
    if let Shape::Rect { x, y, w, h, alpha } = shape
        && let Some((Shape::Rect { x: x0, y: y0, w: w0, h: h0, alpha: alpha0 }, color0)) =
            shapes.last_mut()
        && *color0 == color
        && (*y0, *h0, *alpha0) == (y, h, alpha)
        && (*x0..=*x0 + *w0).contains(&x)
        // Where shades overlapped they would be darker.
        && (alpha >= 1.0 || x >= *x0 + *w0)
    {
        *w0 = w0.max(x + w - *x0);
        return;
    }
    shapes.push((shape, color));
}

/// The columns the cell at `col` takes.
pub fn columns(row: &RowContent, col: u16) -> u16 {
    let wide = row.cells.get(usize::from(col)).is_some_and(|cell| cell.width == CellWidth::Two);
    if wide { 2 } else { 1 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::AppContext as _;

    fn rect(x: f32, w: f32) -> Shape {
        Shape::Rect { x, y: 3.0, w, h: 1.0, alpha: 1.0 }
    }

    #[test]
    fn a_line_over_many_cells_is_one_rectangle() {
        let white = gpui::white();
        let mut shapes = Vec::new();
        for col in 0..10 {
            for shape in sprite('─', 8.0, 16.0, 1.0) {
                push(&mut shapes, moved(shape, col as f32 * 8.0), white);
            }
        }
        assert_eq!(shapes.len(), 1);
        push(&mut shapes, rect(100.0, 8.0), white);
        assert_eq!(shapes.len(), 2);
        push(&mut shapes, rect(108.0, 8.0), gpui::black());
        assert_eq!(shapes.len(), 3);
        let shade = Shape::Rect { x: 0.0, y: 0.0, w: 8.0, h: 16.0, alpha: 0.5 };
        let mut shades = Vec::new();
        push(&mut shades, shade.clone(), white);
        push(&mut shades, moved(shade.clone(), 8.0), white);
        push(&mut shades, moved(shade, 12.0), white);
        assert_eq!(shades.len(), 2);
    }

    #[test]
    fn a_font_without_a_bold_face_is_drawn_twice_but_its_emoji_once() {
        let letter = Glyph {
            x: 8.0,
            y: 0.0,
            font: FontId(0),
            id: GlyphId(1),
            size: px(13.0),
            color: gpui::white(),
            emoji: false,
            col: 1,
        };
        let drawn = twice(vec![letter, Glyph { x: 16.0, emoji: true, ..letter }], 0.5);
        assert_eq!(drawn.iter().map(|glyph| glyph.x).collect::<Vec<_>>(), [8.0, 8.5, 16.0]);
        assert!(drawn.iter().take(2).all(|glyph| glyph.col == 1));
    }

    /// The system's own text drawing: the test window's knows no font.
    #[cfg(target_os = "macos")]
    fn text_system() -> Arc<dyn gpui::PlatformTextSystem> {
        Arc::new(gpui_platform_apple::AppleTextSystem::new())
    }

    #[cfg(target_os = "linux")]
    fn text_system() -> Arc<dyn gpui::PlatformTextSystem> {
        Arc::new(gpui_renderer_wgpu::CosmicTextSystem::new_without_system_fonts("none"))
    }

    #[cfg(windows)]
    fn text_system() -> Arc<dyn gpui::PlatformTextSystem> {
        use gpui::Platform as _;
        gpui_platform_windows::WindowsPlatform::new(false).unwrap().text_system()
    }

    /// What is made with a font at one size.
    fn with_inks<T>(
        system: &Arc<dyn gpui::PlatformTextSystem>,
        family: &str,
        make: impl FnOnce(&mut Inks, &Window) -> T,
    ) -> T {
        let mut cx = gpui::HeadlessAppContext::new(Arc::clone(system));
        let settings =
            TerminalSettings { fonts: vec![family.to_owned()], ..TerminalSettings::default() };
        let size = gpui::size(px(400.0), px(100.0));
        let window = cx.open_window(size, |_, cx| cx.new(|_| gpui::Empty)).unwrap();
        cx.update_window(window.into(), |_, window, _| {
            let colors = Arc::new(Colors::default());
            let mut inks = Inks::new(&settings, 16.0, &colors, window);
            assert_eq!(inks.family(), family);
            make(&mut inks, window)
        })
        .unwrap()
    }

    /// A row as it is drawn in a font, and the width of a cell.
    fn row(
        system: &Arc<dyn gpui::PlatformTextSystem>,
        family: &str,
        bytes: &str,
    ) -> (Rc<RowInk>, f32) {
        let frame = runs::tests::frame(20, 1, bytes);
        with_inks(system, family, |inks, window| {
            let (colors, cell) =
                (Arc::clone(&inks.colors), inks.metrics.width / inks.metrics.scale);
            (inks.row(&frame.rows[0].content, &colors, window), cell)
        })
    }

    /// How many characters are drawn.
    fn drawn(system: &Arc<dyn gpui::PlatformTextSystem>, family: &str, bytes: &str) -> usize {
        let (row, _) = row(system, family, bytes);
        row.glyphs.len() + row.icons.len()
    }

    #[test]
    fn the_apps_own_font_is_drawn_once_in_bold_and_so_is_an_icon() {
        let system = text_system();
        overterm_fonts::register(|fonts| system.add_fonts(fonts)).unwrap();
        let own = |bytes| drawn(&system, overterm_fonts::TEXT, bytes);
        assert_eq!(own("bold"), 4);
        assert_eq!(own("\x1b[1mbold"), 4);
        assert_eq!(own("\x1b[1;3mbold"), 4);
        assert_eq!(own("\x1b[1m\u{f015}"), 1);
    }

    /// DirectWrite makes a bold of its own for one that has none.
    #[cfg(not(windows))]
    #[test]
    fn a_family_without_a_bold_face_is_drawn_twice_but_its_icons_once() {
        let system = text_system();
        let family = if cfg!(target_os = "macos") {
            "Monaco"
        } else {
            // As a person's font: every weight in one file.
            let files = [overterm_fonts::TEXT_UPRIGHT, overterm_fonts::SYMBOL];
            system.add_fonts(files.map(Into::into).into()).unwrap();
            overterm_fonts::TEXT
        };
        assert_eq!(drawn(&system, family, "bold"), 4);
        assert_eq!(drawn(&system, family, "\x1b[1mbold"), 8);
        assert_eq!(drawn(&system, family, "\x1b[1m\u{f015}"), 1);
    }

    /// Any other font may have something else at an icon's place there.
    #[cfg(target_os = "linux")]
    #[test]
    fn an_icon_is_drawn_from_our_symbols_unless_the_persons_font_has_it() {
        let system = text_system();
        overterm_fonts::register(|fonts| system.add_fonts(fonts)).unwrap();
        // The second is in JetBrains Mono.
        let (row, _) = row(&system, overterm_fonts::TEXT, "\u{f408} \u{e0a0} \x1b[31m\u{f0a1e}");
        assert_eq!(row.icons.iter().map(|(col, ..)| *col).collect::<Vec<_>>(), [0, 4]);
        assert_ne!(row.icons[0].2, row.icons[1].2);
        assert_eq!(row.glyphs.iter().map(|glyph| glyph.col).collect::<Vec<_>>(), [2]);
    }

    /// There the test has only the app's fonts, without an ideograph.
    #[cfg(not(target_os = "linux"))]
    #[test]
    fn an_ideograph_begins_at_the_left_of_its_cells_and_an_emoji_is_in_their_middle() {
        let system = text_system();
        overterm_fonts::register(|fonts| system.add_fonts(fonts)).unwrap();
        let (row, cell) = row(&system, overterm_fonts::TEXT, "a日「한\u{ff8a}😀");
        let at = |col| row.glyphs.iter().find(|glyph| glyph.col == col).unwrap();
        for col in [1, 3, 5, 7] {
            let glyph = at(col);
            assert_eq!(glyph.x, f32::from(col) * cell, "column {col}");
            // As large as the letters, and inside two cells of theirs.
            let size = f32::from(glyph.size);
            assert!(size >= 16.0 && size <= cell * 2.0 + 0.01, "column {col}: {size}");
        }
        assert!(at(8).emoji && at(8).x >= 8.0 * cell);
        assert!(at(8).size <= px(16.0));
    }

    /// Of different kinds, two cells each: by what they are, by what they ask
    /// for, a key, one with a tone, joined ones and a flag.
    #[cfg(target_os = "linux")]
    const EMOJIS: [&str; 8] = [
        "😀",
        "⌚",
        "❤\u{fe0f}",
        "1\u{fe0f}\u{20e3}",
        "👍\u{1f3fd}",
        "👨\u{200d}👩\u{200d}👧",
        "❤\u{fe0f}\u{200d}🔥",
        "🇹🇷",
    ];

    /// It rests on the order cosmic-text asks the system's fonts in: once this
    /// fails, a new GPUI may have another (docs/rust.md, Emoji on Linux).
    #[cfg(target_os = "linux")]
    #[test]
    fn an_emoji_is_in_colour_where_the_system_has_a_font_of_them() {
        use std::io::Write as _;
        let system: Arc<dyn gpui::PlatformTextSystem> =
            Arc::new(gpui_renderer_wgpu::CosmicTextSystem::new("none"));
        overterm_fonts::register(|fonts| system.add_fonts(fonts)).unwrap();
        // Ours has "Emoji" in its name too.
        let named = |name: &String| name.contains("Emoji") && name != overterm_fonts::EMOJI;
        let font_id = system.font_id(&gpui::font(overterm_fonts::TEXT)).unwrap();
        // One that only a font of colours is likely to have.
        let runs = [gpui::FontRun { len: "🏽".len(), font_id }];
        let line = system.layout_line("🏽", px(16.0), &runs);
        let colored = line.runs.iter().any(|run| run.glyphs.iter().any(|glyph| glyph.is_emoji));
        if !colored || !system.all_font_names().iter().any(named) {
            // Not by `eprintln!`, which is shown only of a test that fails.
            let mut out = std::io::stderr();
            let _ = writeln!(out, "skipped: no colour emoji font is installed here");
            return;
        }
        for emoji in EMOJIS {
            let (row, cell) = row(&system, overterm_fonts::TEXT, &format!("a{emoji}b"));
            let drawn: Vec<_> = row.glyphs.iter().map(|glyph| (glyph.col, glyph.emoji)).collect();
            assert_eq!(drawn, [(0, false), (1, true), (3, false)], "{emoji}");
            let picture = &row.glyphs[1];
            assert!(picture.x >= cell && picture.x < cell * 2.0, "{emoji} {}", picture.x);
            let (glyphs, cells) = with_inks(&system, overterm_fonts::TEXT, |inks, window| {
                inks.composed(&format!("a{emoji}b"), gpui::white(), window)
            });
            let composed: Vec<_> = glyphs.iter().map(|glyph| (glyph.col, glyph.emoji)).collect();
            assert_eq!((composed, cells), (drawn, 4), "{emoji} composed");
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn nothing_changes_where_there_is_no_font_of_colours() {
        let systems = [true, false].map(|asks| {
            let system = text_system();
            overterm_fonts::register(|mut fonts| {
                fonts.retain(|font| asks || **font != *overterm_fonts::EMOJI_ASKS);
                system.add_fonts(fonts)
            })
            .unwrap();
            assert_eq!(system.all_font_names().contains(&overterm_fonts::EMOJI.to_owned()), asks);
            system
        });
        for text in EMOJIS.into_iter().chain(["⚡", "a❤b", "⌚\u{fe0e}", "\x1b[1m😀 bold"]) {
            let [with, without] = systems.each_ref().map(|system| {
                let (row, _) = row(system, overterm_fonts::TEXT, text);
                let of = |glyph: &Glyph| {
                    (glyph.x, glyph.y, glyph.id, glyph.size, glyph.col, glyph.emoji)
                };
                row.glyphs.iter().map(of).collect::<Vec<_>>()
            });
            assert_eq!(with, without, "{text}");
        }
    }

    #[test]
    fn composed_text_takes_the_columns_it_will() {
        let columns = |text: &str| text.chars().map(cells_of).sum::<u16>();
        assert_eq!([columns("nihongo"), columns("にほんご"), columns("漢字")], [7, 8, 4]);
        assert_eq!([columns("e\u{301}"), columns("한"), columns("´")], [1, 2, 1]);
    }
}
