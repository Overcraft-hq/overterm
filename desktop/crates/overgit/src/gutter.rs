//! The lanes beside one commit's row, drawn from its `graph::Row` (Swift's
//! `GraphGutter`): a canvas a row, so only rows in sight are drawn. The rows
//! are one height, or the lines wouldn't meet.

use gpui::{
    Bounds, Hsla, IntoElement, PathBuilder, Pixels, Styled as _, Window, canvas, point, px, rgb,
};
use overterm_git::graph::Row;

/// What one lane is given. Six of them is the widest the gutter gets.
pub const LANE: f32 = 11.0;
const STROKE: f32 = 1.6;
const DOT: f32 = 3.5;

/// A ring of lane colours: fixed hues that read on a light ground and a dark
/// one alike, as Swift's are — the chrome's tokens are too few to tell six
/// branches apart.
const COLORS: [u32; 6] = [0x6b9ef2, 0x78c785, 0xe69952, 0xc785e0, 0x5cc2c7, 0xeb788c];

pub fn color(lane: usize) -> Hsla {
    rgb(COLORS[lane % COLORS.len()]).into()
}

pub fn width(lanes: usize) -> f32 {
    lanes.max(1) as f32 * LANE
}

/// The gutter for `row`, `lanes` wide so the subjects line up.
pub fn gutter(row: Row, lanes: usize, high: f32) -> impl IntoElement {
    canvas(|_, _, _| {}, move |bounds, _, window, _| paint(&row, bounds, window))
        .w(px(width(lanes)))
        .h(px(high))
        .flex_none()
}

fn paint(row: &Row, bounds: Bounds<Pixels>, window: &mut Window) {
    let (left, top) = (bounds.origin.x, bounds.origin.y);
    let (high, middle) = (bounds.size.height, bounds.size.height / 2.0);
    let x = |lane: usize| left + px(LANE * (lane as f32 + 0.5));
    for edge in &row.through {
        line(window, color(edge.from), (x(edge.from), top), (x(edge.to), top + high));
    }
    for lane in &row.incoming {
        bend(window, color(*lane), (x(*lane), top), (x(row.lane), top + middle));
    }
    for lane in &row.outgoing {
        bend(window, color(*lane), (x(row.lane), top + middle), (x(*lane), top + high));
    }
    let mut dot = PathBuilder::fill();
    let center = point(x(row.lane), top + middle);
    // A circle as two half turns.
    dot.move_to(point(center.x - px(DOT), center.y));
    dot.arc_to(point(px(DOT), px(DOT)), px(0.0), false, true, point(center.x + px(DOT), center.y));
    dot.arc_to(point(px(DOT), px(DOT)), px(0.0), false, true, point(center.x - px(DOT), center.y));
    dot.close();
    if let Ok(path) = dot.build() {
        window.paint_path(path, color(row.lane));
    }
}

type At = (Pixels, Pixels);

fn line(window: &mut Window, ink: Hsla, from: At, to: At) {
    let mut path = PathBuilder::stroke(px(STROKE));
    path.move_to(point(from.0, from.1));
    path.line_to(point(to.0, to.1));
    if let Ok(path) = path.build() {
        window.paint_path(path, ink);
    }
}

/// Straight down its own lane, or a quarter turn into another, rounded by a
/// control point at the turn.
fn bend(window: &mut Window, ink: Hsla, from: At, to: At) {
    if from.0 == to.0 {
        return line(window, ink, from, to);
    }
    let mut path = PathBuilder::stroke(px(STROKE));
    path.move_to(point(from.0, from.1));
    path.curve_to(point(to.0, to.1), point(from.0, to.1));
    if let Ok(path) = path.build() {
        window.paint_path(path, ink);
    }
}
