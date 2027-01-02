//! A tab's icon: what it runs on a small ground of its own, and stuck to its
//! corner what it has to tell you.

use std::time::Duration;

use gpui::{
    AnyElement, Div, FontWeight, Hsla, IntoElement as _, ParentElement as _, Pixels, SharedString,
    Styled as _, TimedTransformation, Transformation, canvas, div, point, prelude::*, px, relative,
    size, svg,
};
use overterm_layout::{Activity, Glyph, Mark, Tile};

use crate::icons::{Icon, icon};
use crate::theme::{ChromeTheme, color, status};

/// How often a mark that moves is drawn: no more than the eye asks for.
const FRAMES: f32 = 30.0;

pub(crate) fn glyph(tile: &Tile, size: Pixels, ink: Hsla) -> AnyElement {
    match tile.glyph {
        Glyph::Symbol(symbol) => icon(symbol, size, ink).into_any_element(),
        Glyph::Letters(letters) => div()
            .text_size(size - px(1.0))
            .font_weight(FontWeight::BOLD)
            .text_color(ink)
            .child(SharedString::from(letters))
            .into_any_element(),
    }
}

/// One tile, or two side by side for a tab whose panes run different things.
/// `tinted`: the colour a person gave the tab, over its programs' own.
pub(crate) fn tiles(
    tiles: &[Tile],
    tinted: Option<Hsla>,
    selected: bool,
    theme: &ChromeTheme,
) -> Div {
    let quiet = if selected { theme.text } else { theme.text2 };
    div().flex().flex_none().items_center().children(tiles.iter().enumerate().map(|(at, tile)| {
        let side = if at == 0 { px(20.0) } else { px(16.0) };
        let own = tile.tint.map(|it| color(it.rgb(theme.is_dark)));
        div()
            .flex()
            .items_center()
            .justify_center()
            .size(side)
            .rounded(px(5.0))
            .when(at > 0, |it| it.ml(px(-2.0)))
            .bg(theme.icon)
            .child(glyph(tile, side * 0.58, tinted.or(own).unwrap_or(quiet)))
    }))
}

/// Without a ground: a pinned tab's.
pub(crate) fn bare(
    tiles: &[Tile],
    tinted: Option<Hsla>,
    selected: bool,
    theme: &ChromeTheme,
) -> Div {
    let quiet = if selected { theme.text } else { theme.text2 };
    let size = if tiles.len() > 1 { px(12.0) } else { px(14.0) };
    div().flex().items_center().gap(px(2.0)).children(tiles.iter().map(|tile| {
        let own = tile.tint.map(|it| color(it.rgb(theme.is_dark)));
        glyph(tile, size, tinted.or(own).unwrap_or(quiet))
    }))
}

/// The same while it is at work: it breathes.
pub(crate) fn breathing(tile: &Tile) -> AnyElement {
    let ink = color(status::SIGNAL);
    let Glyph::Symbol(symbol) = tile.glyph else { return glyph(tile, px(14.0), ink) };
    let faint = Transformation::default().with_alpha(0.35);
    let breath = TimedTransformation::new(Duration::from_millis(1500)).to(faint).alternate();
    let breath = breath.with_max_fps(FRAMES);
    icon(symbol, px(14.0), ink).with_timed_transformation(breath).into_any_element()
}

/// Turning for as long as something works.
pub(crate) fn spinner(side: Pixels, ink: Hsla) -> Div {
    let turn = TimedTransformation::rotation(Duration::from_millis(900), Transformation::default());
    let arc = icon(Icon::ARC, side, ink).with_timed_transformation(turn.with_max_fps(FRAMES));
    let ring = icon(Icon::RING, side, ink.opacity(0.3)).absolute().top_0().left_0();
    div().relative().flex_none().size(side).child(ring).child(arc)
}

/// It waits for you: a dot, and a ring that grows from it and fades.
pub(crate) fn waiting(side: Pixels) -> Div {
    let ink = color(status::WAITING);
    let grown = Transformation::default().with_scaling(size(2.4, 2.4)).with_alpha(0.0);
    let start = Transformation::default().with_alpha(0.7);
    let grow = TimedTransformation::new(Duration::from_millis(1400)).from(start).to(grown);
    let ring = icon(Icon::DISC, side, ink).with_timed_transformation(grow.with_max_fps(FRAMES));
    let dot = icon(Icon::DISC, side, ink).absolute().top_0().left_0();
    div().relative().flex_none().size(side).child(ring).child(dot)
}

/// Its mark alone, None when it has nothing to tell.
pub(crate) fn mark(activity: &Activity, side: Pixels) -> Option<AnyElement> {
    let (picture, tone) = match activity.mark() {
        Mark::Waiting => (Icon::WAITS, status::WAITING),
        Mark::Failed => (Icon::FAILED, status::FAILED),
        Mark::Done => (Icon::DONE, status::DONE),
        Mark::None => return None,
    };
    Some(icon(picture, side, color(tone)).into_any_element())
}

/// At the tile's corner, ringed by the ground it lies on so that it is told
/// from the glyph.
pub(crate) fn badge(activity: &Activity, ground: Hsla) -> Option<AnyElement> {
    let mark = mark(activity, px(12.0)).or_else(|| {
        let working = activity.is_working().then(|| spinner(px(10.0), color(status::WORKING)));
        working.map(|it| div().p(px(1.0)).child(it).into_any_element())
    })?;
    let badge = div()
        .absolute()
        .right(px(-5.5))
        .bottom(px(-5.5))
        .p(px(1.5))
        .rounded_full()
        .bg(ground)
        .child(mark);
    Some(badge.into_any_element())
}

/// Along a tab's foot while it works: how far it is, or that it goes on.
pub(crate) fn bar(percent: Option<u8>) -> AnyElement {
    let ink = color(status::WORKING);
    let track = div().w_full().h(px(2.0)).rounded_full().overflow_hidden();
    let Some(percent) = percent else {
        // How far it runs is known once it is laid out.
        let runner = canvas(
            move |bounds, window, cx| {
                let (width, height) = (bounds.size.width, bounds.size.height);
                let along = |part: f32| {
                    Transformation::default().with_translation(point(width * part, px(0.0)))
                };
                let run = TimedTransformation::new(Duration::from_millis(1100));
                let run = run.from(along(-0.39)).to(along(1.0)).with_max_fps(FRAMES);
                let runner = svg().data(Icon::BAR.text().as_bytes()).text_color(ink);
                let runner = runner.w(width * 0.4).h(height).with_timed_transformation(run);
                let mut runner = runner.into_any_element();
                let room = bounds.size.map(gpui::AvailableSpace::Definite);
                runner.prepaint_as_root(bounds.origin, room, window, cx);
                runner
            },
            |_, mut runner, window, cx| runner.paint(window, cx),
        );
        return track.bg(ink.opacity(0.18)).child(runner.size_full()).into_any_element();
    };
    let done = relative(f32::from(percent) / 100.0);
    let done = div().h_full().min_w(px(2.0)).w(done).rounded_full().bg(ink);
    track.bg(ink.opacity(0.25)).child(done).into_any_element()
}
