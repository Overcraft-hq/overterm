//! The pane drawn, and its mouse.

use crate::accessible;
use crate::behind;
use crate::icons::Icon;
use crate::ink::{Glyph, Inks, RowInk, color, columns};
use crate::input::PaneInput;
use crate::metrics::Metrics;
use crate::pane::TerminalPane;
use crate::pictures::Picture;
use crate::runs::Line;
use crate::settings::Padding;
use crate::sprites::Shape;
use ghostty_config::PictureFit;
use ghostty_vt::{CursorShape, Frame, Layer, Rgb, Underline};
use gpui::{
    A11ySubtreeBuilder, App, BorderStyle, Bounds, ContentMask, Corners, CursorStyle, DispatchPhase,
    Element, ElementId, Entity, FocusHandle, GlobalElementId, Hitbox, HitboxBehavior, Hsla,
    InspectorElementId, LayoutId, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PathBuilder,
    Pixels, Point, RenderImage, ScrollEvent, Size, Style, TransformationMatrix, Window, accesskit,
    fill, outline, point, px, relative, size,
};
use std::ops::Range;
use std::panic::Location;
use std::rc::Rc;
use std::sync::Arc;

pub struct TerminalElement {
    pub pane: Entity<TerminalPane>,
    pub focus: FocusHandle,
}

/// Everything a frame draws, gathered from the pane at once.
pub struct Drawing {
    pub frame: Arc<Frame>,
    pub metrics: Metrics,
    /// Each row, and how far down it stands, in pixels of the screen.
    pub rows: Vec<(f32, Rc<RowInk>, Option<Range<u16>>)>,
    /// How far down the first row of the frame stands: the pixels a trackpad
    /// scrolled past a line.
    pub shift: f32,
    /// None while it is out of view, or between two blinks.
    pub cursor: Option<CursorShape>,
    pub composed: Option<Composed>,
    /// The columns of the link under the pointer, by the frame's rows.
    pub link: Vec<(u16, Range<u16>)>,
    /// What a search found, the chosen one last.
    pub marks: Vec<Mark>,
    /// Copy mode's cursor, which is instead of the program's.
    pub reading: Option<Reading>,
    pub pictures: Vec<Picture>,
    /// The person's, under all of it.
    pub behind: Option<(Arc<RenderImage>, PictureFit)>,
    /// Behind what is selected, and of the text in it.
    pub selection: (Rgb, Rgb),
    /// The cursor's, and that of the character under a block.
    pub cursor_colors: (Rgb, Rgb),
    pub padding: Padding,
    pub pointer: CursorStyle,
}

/// Cells of a match, on one of the frame's rows: -1 is the one above them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    pub row: i32,
    pub cols: Range<u16>,
    /// Behind them, and of the text in them.
    pub colors: (Rgb, Rgb),
}

/// Copy mode's cursor, on one of the frame's rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reading {
    pub row: u16,
    pub cols: Range<u16>,
    /// What is selected ends farther down than it.
    pub is_first: bool,
}

/// Text an input method is still making.
pub struct Composed {
    pub glyphs: Vec<Glyph>,
    pub cols: u16,
}

pub struct Prepared {
    drawing: Drawing,
    hitbox: Hitbox,
}

impl Element for TerminalElement {
    type RequestLayoutState = ();
    type PrepaintState = Prepared;

    fn id(&self) -> Option<ElementId> {
        Some("terminal".into())
    }

    fn source_location(&self) -> Option<&'static Location<'static>> {
        None
    }

    fn a11y_role(&self) -> Option<accesskit::Role> {
        Some(accesskit::Role::Terminal)
    }

    fn write_a11y_info(&self, node: &mut accesskit::Node) {
        node.set_label("Terminal");
        node.set_read_only();
    }

    fn a11y_synthetic_children(
        &mut self,
        prepared: &mut Prepared,
        builder: &mut A11ySubtreeBuilder,
    ) {
        let drawing = &prepared.drawing;
        let origin = corner(prepared.hitbox.bounds, drawing);
        let reading = drawing.reading.as_ref();
        accessible::describe(&drawing.frame, reading, &drawing.metrics, origin, builder);
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let size = Size { width: relative(1.0).into(), height: relative(1.0).into() };
        (window.request_layout(Style { size, ..Style::default() }, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Prepared {
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        let drawing = self.pane.update(cx, |pane, cx| pane.draw(bounds, window, cx));
        Prepared { drawing, hitbox }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        prepared: &mut Prepared,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Prepared { drawing, hitbox } = prepared;
        window.set_cursor_style(drawing.pointer, hitbox);
        window.handle_input(&self.focus, PaneInput::new(&self.pane), cx);
        ground(bounds, drawing, 1.0, window);
        let mask = ContentMask { bounds: self.grid(bounds, drawing) };
        window.with_content_mask(Some(mask), |window| {
            Painter { origin: corner(bounds, drawing), drawing, part: 1.0 }.paint(window, cx);
        });
        self.listen(hitbox, window);
    }
}

/// Where the grid begins, on a pixel of the screen.
fn corner(bounds: Bounds<Pixels>, drawing: &Drawing) -> Point<Pixels> {
    let scale = drawing.metrics.scale;
    drawing.padding.corner(bounds.origin, scale)
}

impl TerminalElement {
    /// The part of the pane that is cells: with a line half scrolled in, the
    /// rest of it stays under the edge.
    fn grid(&self, bounds: Bounds<Pixels>, drawing: &Drawing) -> Bounds<Pixels> {
        let metrics = &drawing.metrics;
        let rows = drawing.frame.rows.len() as f32;
        let wide = f32::from(drawing.frame.cols) * metrics.width / metrics.scale;
        let high = rows * metrics.height / metrics.scale;
        Bounds { origin: corner(bounds, drawing), size: size(px(wide), px(high)) }
    }

    fn listen(&self, hitbox: &Hitbox, window: &mut Window) {
        let (pane, over) = (self.pane.clone(), hitbox.clone());
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble && over.is_hovered(window) {
                pane.update(cx, |pane, cx| pane.mouse_down(event, window, cx));
                cx.stop_propagation();
            }
        });
        let pane = self.pane.clone();
        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble {
                pane.update(cx, |pane, cx| pane.mouse_up(event, window, cx));
            }
        });
        let (pane, over) = (self.pane.clone(), hitbox.clone());
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble {
                let inside = over.is_hovered(window);
                pane.update(cx, |pane, cx| pane.mouse_moved(event, inside, window, cx));
            }
        });
        let (pane, over) = (self.pane.clone(), hitbox.clone());
        window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble && over.should_handle_scroll(window) {
                pane.update(cx, |pane, cx| pane.wheel(event, cx));
                cx.stop_propagation();
            }
        });
    }
}

/// A pane's screen as it is now, `part` of its size: to look at, not to work in.
/// It takes no press and no key, and the program hears nothing of it. The rows
/// are those that the pane has shaped for itself.
pub struct TerminalSketch {
    pub pane: Entity<TerminalPane>,
    pub part: f32,
}

impl Element for TerminalSketch {
    type RequestLayoutState = ();
    type PrepaintState = Option<Drawing>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let size = Size { width: relative(1.0).into(), height: relative(1.0).into() };
        (window.request_layout(Style { size, ..Style::default() }, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Drawing> {
        self.pane.update(cx, |pane, cx| pane.sketch(window, cx))
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        drawing: &mut Option<Drawing>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(drawing) = drawing else { return };
        ground(bounds, drawing, self.part, window);
        let Padding { left, top, .. } = drawing.padding;
        let origin = bounds.origin + point(px(left * self.part), px(top * self.part));
        // The pane may have been larger when it was last seen.
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            Painter { origin, drawing, part: self.part }.paint(window, cx);
        });
    }
}

/// The pane's ground, and the person's picture on it. `part` is of a pane's own size.
fn ground(bounds: Bounds<Pixels>, drawing: &Drawing, part: f32, window: &mut Window) {
    window.paint_quad(fill(bounds, color(drawing.frame.colors.background)));
    if let Some((image, fit)) = &drawing.behind {
        let size = image.size(0).map(|it| it.0 as f32);
        let at =
            behind::place(*fit, bounds, [size.width, size.height], part / drawing.metrics.scale);
        let _ = window.paint_image(bounds, at, Corners::default(), image.clone(), 0, false);
    }
}

struct Painter<'a> {
    origin: Point<Pixels>,
    drawing: &'a Drawing,
    /// Of the size that everything in the drawing has.
    part: f32,
}

impl Painter<'_> {
    /// A place of the grid's, given in pixels of the screen.
    fn at(&self, x: f32, y: f32) -> Point<Pixels> {
        let part = self.part / self.drawing.metrics.scale;
        self.origin + point(px(x * part), px(y * part))
    }

    fn rect(&self, x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
        Bounds::from_corners(self.at(x, y), self.at(x + w, y + h))
    }

    /// Cells of one row, `y` pixels of the screen down.
    fn cells(&self, cols: &Range<u16>, y: f32) -> Bounds<Pixels> {
        let Metrics { width, height, .. } = self.drawing.metrics;
        let count = f32::from(cols.end.saturating_sub(cols.start));
        self.rect(f32::from(cols.start) * width, y, count * width, height)
    }

    fn paint(&self, window: &mut Window, cx: &App) {
        let drawing = self.drawing;
        let metrics = &drawing.metrics;
        self.pictures(Layer::BelowBackgrounds, window);
        // Outside a layer GPUI looks for what lies under every single thing, to
        // put it over that: with a screenful of letters, most of a frame's time.
        // In one, lines and shapes lie under letters, which is all that matters.
        window.paint_layer(|window| {
            for (y, ink, _) in &drawing.rows {
                for (cols, color) in &ink.backgrounds {
                    window.paint_quad(fill(self.cells(cols, *y), *color));
                }
            }
        });
        self.pictures(Layer::BelowText, window);
        window.paint_layer(|window| {
            for (y, ink, _) in &drawing.rows {
                self.ink(*y, ink, window, cx);
            }
        });
        for mark in &drawing.marks {
            let y = mark.row as f32 * metrics.height + drawing.shift;
            let (behind, text) = mark.colors;
            window.paint_quad(fill(self.cells(&mark.cols, y), color(behind)));
            self.again(&mark.cols, y, color(text), window, cx);
        }
        self.selected_text(drawing.selection, window, cx);
        for (row, cols) in &drawing.link {
            let y = f32::from(*row) * metrics.height + drawing.shift;
            let text = color(drawing.frame.colors.foreground);
            self.line(cols, Line::Under(Underline::Single), text, y, window);
        }
        self.cursor(window, cx);
        self.reading(window);
        self.pictures(Layer::AboveText, window);
    }

    fn ink(&self, y: f32, ink: &RowInk, window: &mut Window, cx: &App) {
        for (cols, line, color) in &ink.lines {
            self.line(cols, *line, *color, y, window);
        }
        for (shape, color) in &ink.shapes {
            self.shape(shape, y, *color, window);
        }
        for glyph in &ink.glyphs {
            self.glyph(glyph, 0.0, y, glyph.color, window);
        }
        for (col, icon, color) in &ink.icons {
            self.icon(*col, icon, y, *color, window, cx);
        }
    }

    /// What is selected drawn over again, in a colour of its own.
    fn selected_text(&self, (behind, text): (Rgb, Rgb), window: &mut Window, cx: &App) {
        let (behind, text) = (color(behind), color(text));
        for (y, ink, selected) in &self.drawing.rows {
            let Some(cols) = selected else { continue };
            let bounds = self.cells(cols, *y);
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                window.paint_quad(fill(bounds, behind));
                for (along, line, _) in &ink.lines {
                    self.line(along, *line, text, *y, window);
                }
                for (shape, _) in &ink.shapes {
                    self.shape(shape, *y, text, window);
                }
                for glyph in ink.glyphs.iter().filter(|glyph| cols.contains(&glyph.col)) {
                    self.glyph(glyph, 0.0, *y, text, window);
                }
                for (col, icon, _) in ink.icons.iter().filter(|(col, ..)| cols.contains(col)) {
                    self.icon(*col, icon, *y, text, window, cx);
                }
            });
        }
    }

    fn glyph(&self, glyph: &Glyph, left: f32, y: f32, color: Hsla, window: &mut Window) {
        let place = self.at(left, y + self.drawing.metrics.baseline)
            + point(px(glyph.x * self.part), px(glyph.y * self.part));
        let size = glyph.size * self.part;
        // A glyph that can't be drawn leaves its cell empty.
        let _ = if glyph.emoji {
            window.paint_emoji(place, glyph.font, glyph.id, size)
        } else {
            window.paint_glyph(place, glyph.font, glyph.id, size, color)
        };
    }

    fn icon(&self, col: u16, icon: &Icon, y: f32, color: Hsla, window: &mut Window, cx: &App) {
        let left = f32::from(col) * self.drawing.metrics.width;
        let bounds = self.rect(left + icon.x, y + icon.y, icon.w, icon.h);
        let (name, unit) = (icon.name.clone(), TransformationMatrix::unit());
        // One that can't be drawn leaves its cell empty, as a glyph.
        let _ = window.paint_svg(bounds, name, Some(&icon.svg), unit, color, cx);
    }

    fn shape(&self, shape: &Shape, y: f32, color: Hsla, window: &mut Window) {
        match shape {
            Shape::Rect { x, y: top, w, h, alpha } => {
                window.paint_quad(fill(self.rect(*x, y + top, *w, *h), color.opacity(*alpha)));
            }
            Shape::Polygon(points) => {
                let points: Vec<_> = points.iter().map(|(x, top)| self.at(*x, y + top)).collect();
                let mut path = PathBuilder::fill();
                path.add_polygon(&points, true);
                if let Ok(path) = path.build() {
                    window.paint_path(path, color);
                }
            }
        }
    }

    fn line(&self, cols: &Range<u16>, line: Line, color: Hsla, y: f32, window: &mut Window) {
        let Metrics { width, height, line: thick, underline, strikethrough, scale, .. } =
            self.drawing.metrics;
        let (from, to) = (f32::from(cols.start) * width, f32::from(cols.end) * width);
        let mut bar = |x: f32, top: f32, w: f32| {
            window.paint_quad(fill(self.rect(x, y + top, w, thick), color));
        };
        match line {
            Line::Through => bar(from, strikethrough, to - from),
            Line::Over => bar(from, 0.0, to - from),
            Line::Under(Underline::None) => {}
            Line::Under(Underline::Single) => bar(from, underline, to - from),
            Line::Under(Underline::Double) => {
                let lower = (underline + thick).min(height - thick);
                bar(from, lower - thick * 2.0, to - from);
                bar(from, lower, to - from);
            }
            Line::Under(Underline::Dotted) => {
                // Round, and of more ink than a line's worth of squares: as
                // Ghostty has them, some in every cell.
                let across = thick * std::f32::consts::SQRT_2;
                let count = (width / (across * 2.0)).ceil().min((width / (across * 1.5)).floor());
                let step = width / count.max(1.0);
                let top = (underline + (thick - across) / 2.0).min(height - across);
                let mut x = from + (step - across) / 2.0;
                while x < to {
                    let dot = fill(self.rect(x, y + top, across, across), color);
                    window.paint_quad(dot.corner_radii(px(across / 2.0 / scale * self.part)));
                    x += step;
                }
            }
            Line::Under(Underline::Dashed) => {
                // From the end of one cell into the next: one a cell, even over
                // any number of them.
                let dash = (width / 3.0).floor() + 1.0;
                let mut x = from;
                while x < to {
                    bar(x, underline, dash);
                    bar(x + dash * 2.0, underline, width - dash * 2.0);
                    x += width;
                }
            }
            Line::Under(Underline::Curly) => {
                // A wave a cell, highest in its middle. It may reach into the
                // row below, by no more than a quarter of it.
                let deep = width / std::f32::consts::PI;
                let top = y + underline.min(height * 1.25 - deep - thick) + thick / 2.0;
                let low = top + deep;
                let mut wave = PathBuilder::stroke(px(thick / scale * self.part));
                wave.move_to(self.at(from, low));
                let mut x = from;
                while x < to {
                    let at = |part: f32, y| self.at(x + width * part, y);
                    wave.cubic_bezier_to(at(0.5, top), at(0.2, low), at(0.3, top));
                    wave.cubic_bezier_to(at(1.0, low), at(0.7, top), at(0.8, low));
                    x += width;
                }
                if let Ok(wave) = wave.build() {
                    window.paint_path(wave, color);
                }
            }
        }
    }

    fn cursor(&self, window: &mut Window, cx: &App) {
        let drawing = self.drawing;
        let Metrics { width, height, cursor: thick, underline, .. } = drawing.metrics;
        let Some((col, row)) = drawing.frame.cursor.at else { return };
        let y = f32::from(row) * height + drawing.shift;
        let colors = &drawing.frame.colors;
        let (text, behind) = (color(colors.foreground), color(colors.background));
        if let Some(composed) = &drawing.composed {
            // Moved left when it would end outside.
            let col = col.min(drawing.frame.cols.saturating_sub(composed.cols));
            let cols = col..col.saturating_add(composed.cols);
            window.paint_quad(fill(self.cells(&cols, y), behind));
            for glyph in &composed.glyphs {
                self.glyph(glyph, f32::from(col) * width, y, text, window);
            }
            self.line(&cols, Line::Under(Underline::Single), text, y, window);
            return;
        }
        let Some(shape) = drawing.cursor else { return };
        let (ink, behind) = (color(drawing.cursor_colors.0), color(drawing.cursor_colors.1));
        let left = f32::from(col) * width;
        let wide = if drawing.frame.cursor.wide { width * 2.0 } else { width };
        let mut bar = |x, top, w, h| window.paint_quad(fill(self.rect(x, y + top, w, h), ink));
        match shape {
            // Between two characters, not over the second.
            CursorShape::Bar => {
                bar((left - ((thick + 1.0) / 2.0).floor()).max(0.0), 0.0, thick, height);
            }
            CursorShape::Underline => {
                bar(left, underline.min(height - thick), wide, thick);
            }
            CursorShape::Hollow => {
                bar(left, 0.0, wide, thick);
                bar(left, height - thick, wide, thick);
                bar(left, thick, thick, height - thick * 2.0);
                bar(left + wide - thick, thick, thick, height - thick * 2.0);
            }
            CursorShape::Block => {
                bar(left, 0.0, wide, height);
                let end = col + if drawing.frame.cursor.wide { 2 } else { 1 };
                self.again(&(col..end), y, behind, window, cx);
            }
        }
    }

    fn reading(&self, window: &mut Window) {
        let Some(Reading { row, cols, .. }) = &self.drawing.reading else { return };
        let y = f32::from(*row) * self.drawing.metrics.height + self.drawing.shift;
        let ink = color(self.drawing.frame.colors.foreground);
        let edge = outline(self.cells(cols, y), ink, BorderStyle::Solid);
        window.paint_quad(edge.background(ink.opacity(0.28)));
    }

    /// What stands in some cells of the row `y` down once more, in one colour:
    /// they were painted over.
    fn again(&self, cols: &Range<u16>, y: f32, ink: Hsla, window: &mut Window, cx: &App) {
        let Some((_, inks, _)) = self.drawing.rows.iter().find(|(top, ..)| *top == y) else {
            return;
        };
        let width = self.drawing.metrics.width;
        let (left, right) = (f32::from(cols.start) * width, f32::from(cols.end) * width);
        let bounds = self.cells(cols, y);
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for glyph in inks.glyphs.iter().filter(|glyph| cols.contains(&glyph.col)) {
                self.glyph(glyph, 0.0, y, ink, window);
            }
            for (col, icon, _) in inks.icons.iter().filter(|(col, ..)| cols.contains(col)) {
                self.icon(*col, icon, y, ink, window, cx);
            }
            for (shape, _) in &inks.shapes {
                let under = match shape {
                    Shape::Rect { x, w, .. } => *x < right && x + w > left,
                    Shape::Polygon(points) => {
                        points.iter().any(|(x, _)| (left..=right).contains(x))
                    }
                };
                if under {
                    self.shape(shape, y, ink, window);
                }
            }
        });
    }

    fn pictures(&self, layer: Layer, window: &mut Window) {
        for picture in self.drawing.pictures.iter().filter(|picture| picture.layer == layer) {
            let place =
                |(x, y, w, h): (f32, f32, f32, f32)| self.rect(x, y + self.drawing.shift, w, h);
            let image = Arc::clone(&picture.image);
            let _ = window.paint_image(
                place(picture.seen),
                place(picture.whole),
                gpui::Corners::default(),
                image,
                0,
                false,
            );
        }
    }
}

/// The rows of a frame made ready, with the one above it that a half scrolled
/// line shows.
pub fn rows(
    inks: &mut Inks,
    frame: &Frame,
    above: Option<&ghostty_vt::Row>,
    shift: f32,
    window: &Window,
) -> Vec<(f32, Rc<RowInk>, Option<Range<u16>>)> {
    let height = inks.metrics.height;
    let first = above.map(|row| (shift - height, row));
    let shown =
        frame.rows.iter().enumerate().map(|(index, row)| (index as f32 * height + shift, row));
    let mut rows = Vec::with_capacity(frame.rows.len() + 1);
    for (y, row) in first.into_iter().chain(shown) {
        let ink = inks.row(&row.content, &frame.colors, window);
        // To the end of a wide character it is in the middle of.
        let selected = row.selected.clone().map(|cols| {
            let last = cols.end.saturating_sub(1).max(cols.start);
            cols.start..last + columns(&row.content, last)
        });
        rows.push((y, ink, selected));
    }
    let versions = frame.rows.iter().map(|row| row.content.version);
    inks.sweep(versions, frame.rows.len());
    rows
}
