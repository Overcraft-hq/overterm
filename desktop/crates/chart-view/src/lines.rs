//! What of a chart doesn't move: the ticks and what stands at them, what is marked, the lines
//! and what they are held against.

use gpui::{
    App, Bounds, ContentMask, Context, Hsla, IntoElement, PathBuilder, Pixels, Point, Render,
    SharedString, TextAlign, TextRun, Window, canvas, fill, point, prelude::*, px,
};
use overterm_chart::{Drawn, Plot, Role};

use crate::{Kept, SMALL, Shown, WORDS, colors};

pub(crate) struct Lines {
    shown: Kept,
    /// How often they were drawn.
    #[cfg(test)]
    pub drawn: std::rc::Rc<std::cell::Cell<usize>>,
}

impl Lines {
    pub fn new(shown: Kept) -> Self {
        Self {
            shown,
            #[cfg(test)]
            drawn: Default::default(),
        }
    }
}

impl Render for Lines {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let shown = self.shown.clone();
        #[cfg(test)]
        let drawn = self.drawn.clone();
        canvas(
            |_, _, _| (),
            move |bounds, (), window, cx| {
                #[cfg(test)]
                drawn.set(drawn.get() + 1);
                let shown = shown.borrow();
                Brush { shown: &shown, plot: &shown.plot(bounds), bounds }.paint(window, cx);
            },
        )
        .size_full()
    }
}

struct Brush<'a> {
    shown: &'a Shown,
    plot: &'a Plot,
    bounds: Bounds<Pixels>,
}

/// Where words end up beside the point that they are given.
#[derive(Clone, Copy, PartialEq)]
enum Beside {
    Left,
    Right,
    Middle,
}

impl Brush<'_> {
    fn at(&self, [x, y]: [f32; 2]) -> Point<Pixels> {
        self.bounds.origin + point(px(x), px(y))
    }

    fn block(&self, from: [f32; 2], to: [f32; 2]) -> Bounds<Pixels> {
        Bounds::from_corners(self.at(from), self.at(to))
    }

    /// `place`: the middle of the line of words, and the edge or the middle of the words.
    fn words(
        &self,
        words: &str,
        place: [f32; 2],
        beside: Beside,
        color: Hsla,
        window: &mut Window,
        cx: &mut App,
    ) {
        // Names are the cluster's, and a line is a line.
        let words: String =
            words.chars().map(|it| if it.is_control() { ' ' } else { it }).collect();
        let run = TextRun {
            len: words.len(),
            font: window.text_style().font(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let line = window.text_system().shape_line(SharedString::from(words), SMALL, &[run], None);
        let left = match beside {
            Beside::Right => px(0.0),
            Beside::Left => line.width(),
            Beside::Middle => line.width() / 2.0,
        };
        let mut at = self.at(place) - point(left, WORDS / 2.0);
        if beside == Beside::Middle {
            let last = (self.bounds.right() - line.width()).max(self.bounds.left());
            at.x = at.x.clamp(self.bounds.left(), last);
        }
        let _ = line.paint(at, WORDS, TextAlign::Left, None, window, cx);
    }

    /// Through all of `points`, or around them.
    fn path(&self, mut path: PathBuilder, points: &[[f32; 2]], color: Hsla, window: &mut Window) {
        let points: Vec<_> = points.iter().map(|at| self.at(*at)).collect();
        path.add_polygon(&points, false);
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
    }

    fn area(&self, of: &Drawn, alpha: f32, window: &mut Window) {
        let color = colors::line(of.colour, self.shown.theme.is_dark);
        for area in of.areas.iter().filter(|area| area.len() > 2) {
            let color = color.opacity(alpha * self.shown.alpha(&of.id));
            let mut path = PathBuilder::fill();
            path.move_to(self.at(area[0]));
            area[1..].iter().for_each(|to| path.line_to(self.at(*to)));
            path.close();
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        }
    }

    fn paint(&self, window: &mut Window, cx: &mut App) {
        let (plot, theme) = (self.plot, &self.shown.theme);
        let (left, right, top, bottom) = (plot.left, plot.right, plot.top, plot.bottom);
        if !self.shown.is_bare {
            for tick in &plot.ticks {
                let high = if tick.at >= bottom - 0.5 { 1.0 } else { 0.5 };
                window.paint_quad(fill(
                    self.block([left, tick.at - high], [right, tick.at]),
                    theme.border,
                ));
                let y = tick.at.clamp(6.0, (bottom - 6.0).max(6.0));
                self.words(&tick.text, [left - 6.0, y], Beside::Left, theme.text3, window, cx);
            }
            for moment in &plot.moments {
                let place = [moment.at, bottom + 8.0];
                self.words(&moment.text, place, Beside::Middle, theme.text3, window, cx);
            }
        }
        let warns = colors::marker(overterm_chart::Tone::Trouble, theme.is_dark);
        for band in &plot.bands {
            let block = self.block([band.from, top], [band.to.max(band.from + 1.0), bottom]);
            window.paint_quad(fill(block, warns.opacity(0.12)));
            if !self.shown.is_bare {
                window.with_content_mask(Some(ContentMask { bounds: block }), |window| {
                    let place = [band.from + 2.0, top + 6.0];
                    self.words(&band.title, place, Beside::Right, warns, window, cx);
                });
            }
        }
        plot.peaks.iter().for_each(|peak| self.area(peak, 0.1, window));
        plot.lines.iter().for_each(|line| self.area(line, 0.12, window));
        for line in &plot.lines {
            let color = colors::line(line.colour, theme.is_dark);
            let color = color.opacity(self.shown.alpha(&line.id));
            for stroke in &line.strokes {
                if let [[x, y]] = stroke[..] {
                    let dot = self.block([x - 1.5, y - 1.5], [x + 1.5, y + 1.5]);
                    window.paint_quad(fill(dot, color).corner_radii(px(1.5)));
                } else {
                    self.path(PathBuilder::stroke(px(1.5)), stroke, color, window);
                }
            }
        }
        for held in &plot.held {
            let color = colors::beside(held.role, theme.is_dark);
            let dashes: Vec<_> = held.role.dashes().iter().map(|it| px(*it)).collect();
            self.path(
                PathBuilder::stroke(px(1.0)).dash_array(&dashes),
                &held.stroke,
                color,
                window,
            );
            let is_said = !held.label.is_empty() && !self.shown.is_bare;
            if is_said && held.role != Role::Projection {
                let place = [right - 2.0, held.label_y];
                self.words(&held.label, place, Beside::Left, color, window, cx);
            }
        }
        for mark in &plot.marks {
            let marker = &self.shown.chart.markers[mark.marker];
            let color = colors::marker(marker.tone, theme.is_dark);
            let line = self.block([mark.x - 0.5, top], [mark.x + 0.5, bottom]);
            window.paint_quad(fill(line, color.opacity(0.35)));
            let foot = self.block([mark.x - 1.5, bottom - 7.0], [mark.x + 1.5, bottom]);
            window.paint_quad(fill(foot, color));
        }
        let earlier = self.shown.chart.earlier;
        if earlier > 0 && !self.shown.is_bare {
            let words = format!("+{earlier} earlier");
            let place = [left + 4.0, bottom - 14.0];
            self.words(&words, place, Beside::Right, theme.text3, window, cx);
        }
    }
}
