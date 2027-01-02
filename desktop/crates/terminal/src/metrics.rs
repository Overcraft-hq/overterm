//! A cell's size, in whole pixels of the screen: every column then begins on
//! one, and what we draw ourselves meets the next cell's exactly.

use ghostty_config::Adjustment;

/// What a font says of itself, in the pixels of the window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FontMeasure {
    pub advance: f32,
    pub ascent: f32,
    /// Below the baseline, as a positive number.
    pub descent: f32,
    pub line_gap: f32,
    pub size: f32,
    /// From the baseline down to an underline, where that is known.
    pub underline: Option<f32>,
}

/// All but `scale` in pixels of the screen, from the cell's top left corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metrics {
    pub scale: f32,
    pub width: f32,
    pub height: f32,
    pub baseline: f32,
    /// Of an underline and a box's light line.
    pub line: f32,
    /// Of a cursor that isn't a block.
    pub cursor: f32,
    pub underline: f32,
    pub strikethrough: f32,
}

impl Metrics {
    #[cfg(test)]
    pub fn new(font: FontMeasure, line_height: f32, scale: f32) -> Self {
        Self::adjusted(font, line_height, None, scale)
    }

    /// With the cell's height changed after all else.
    pub fn adjusted(
        font: FontMeasure,
        line_height: f32,
        adjustment: Option<Adjustment>,
        scale: f32,
    ) -> Self {
        let scale = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
        let width = (font.advance * scale).round().max(1.0);
        let natural = font.ascent + font.descent + font.line_gap;
        let height = (natural * line_height * scale).round();
        let height = adjustment.map_or(height, |adjustment| adjustment.apply(height));
        let height = height.clamp(1.0, 4096.0);
        // What the line has over the letters goes half above, half below.
        let over = height - (font.ascent + font.descent) * scale;
        let baseline = (over / 2.0 + font.ascent * scale).round();
        let line = (font.size * scale / 14.0).round().max(1.0);
        let depth = font.underline.map_or(line, |depth| (depth * scale).max(line));
        let underline = (baseline + depth).round().min(height - line).max(0.0);
        let strikethrough = (baseline - font.ascent * scale * 0.3).round().max(0.0);
        Self { scale, width, height, baseline, line, cursor: 1.0, underline, strikethrough }
    }

    /// With a cursor as thick as the person has it.
    pub fn with_cursor(self, thickness: Option<Adjustment>) -> Self {
        let cursor = thickness.map_or(1.0, |adjustment| adjustment.apply(1.0));
        Self { cursor: cursor.round().clamp(1.0, self.width), ..self }
    }

    /// The cells that fit, never none.
    pub fn grid(&self, width: f32, height: f32) -> (u16, u16) {
        let fit = |room: f32, cell: f32| (room * self.scale / cell).floor().clamp(1.0, 4096.0);
        (fit(width, self.width) as u16, fit(height, self.height) as u16)
    }

    /// Where a point of the window lies, from the grid's corner, in cells.
    pub fn cells(&self, x: f32, y: f32) -> (f32, f32) {
        (x * self.scale / self.width, y * self.scale / self.height)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MENLO: FontMeasure = FontMeasure {
        advance: 7.826,
        ascent: 12.066,
        descent: 3.066,
        line_gap: 0.0,
        size: 13.0,
        underline: None,
    };

    #[test]
    fn a_cell_is_whole_pixels_of_the_screen() {
        let one = Metrics::new(MENLO, 1.0, 1.0);
        assert_eq!((one.width, one.height, one.baseline, one.line), (8.0, 15.0, 12.0, 1.0));
        let two = Metrics::new(MENLO, 1.0, 2.0);
        assert_eq!((two.width, two.height, two.baseline, two.line), (16.0, 30.0, 24.0, 2.0));
        let between = Metrics::new(MENLO, 1.2, 1.5);
        assert_eq!((between.width, between.height), (12.0, 27.0));
        assert!(between.underline + between.line <= between.height);
    }

    #[test]
    fn an_underline_is_where_the_font_has_it_and_inside_the_cell() {
        let with = |underline| Metrics::new(FontMeasure { underline, ..MENLO }, 1.0, 2.0);
        assert_eq!(with(None).underline, 26.0);
        assert_eq!(with(Some(2.0)).underline, 28.0);
        assert_eq!(with(Some(0.1)).underline, 26.0);
        assert_eq!(with(Some(9.0)).underline, 28.0);
    }

    #[test]
    fn a_cursor_is_a_pixel_thick_or_what_the_person_says() {
        let of = |thickness| Metrics::new(MENLO, 1.0, 2.0).with_cursor(thickness).cursor;
        assert_eq!(of(None), 1.0);
        assert_eq!(of(Some(Adjustment::Pixels(3))), 4.0);
        assert_eq!(of(Some(Adjustment::Pixels(-3))), 1.0);
        assert_eq!(of(Some(Adjustment::Pixels(500))), 16.0);
    }

    #[test]
    fn a_taller_cell_keeps_its_text_in_the_middle() {
        let plain = Metrics::new(MENLO, 1.0, 2.0);
        let with = |adjustment| Metrics::adjusted(MENLO, 1.0, Some(adjustment), 2.0);
        let taller = with(Adjustment::Pixels(6));
        assert_eq!((taller.height, taller.baseline), (36.0, plain.baseline + 3.0));
        assert_eq!(with(Adjustment::Part(0.1)).height, 33.0);
        assert_eq!(with(Adjustment::Pixels(-500)).height, 1.0);
    }

    #[test]
    fn the_grid_is_what_fits_and_at_least_a_cell() {
        let two = Metrics::new(MENLO, 1.0, 2.0);
        assert_eq!(two.grid(80.0, 30.0), (10, 2));
        assert_eq!(two.grid(79.9, 29.0), (9, 1));
        assert_eq!(two.grid(0.0, -5.0), (1, 1));
        assert_eq!(two.grid(f32::MAX, 10.0).0, 4096);
    }

    #[test]
    fn a_point_is_in_the_cell_drawn_there() {
        let two = Metrics::new(MENLO, 1.0, 2.0);
        assert_eq!(two.cells(8.0, 15.0), (1.0, 1.0));
        assert_eq!(two.cells(-4.0, 7.5), (-0.5, 0.5));
    }
}
