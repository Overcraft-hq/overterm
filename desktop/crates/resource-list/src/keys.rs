//! What the keys do to a list.

use gpui::{Context, KeyDownEvent, Modifiers, Pixels, Point, Window, point, px};

use crate::{Lists, ROW, chosen_names};

/// The sign that a key writes on the keyboard in use, for a page's own
/// letters.
pub fn typed(event: &KeyDownEvent) -> Option<&str> {
    let held = event.keystroke.modifiers;
    let has_more = held.control || held.platform || held.function;
    event.keystroke.key_char.as_deref().filter(|_| !has_more)
}

/// Where the keys go on from.
fn lead<T: Lists>(page: &T) -> Option<usize> {
    page.listing().chosen.lead().and_then(|it| page.place(it))
}

/// The next row on that way that can be chosen, `at` itself first; else the
/// last one before it.
fn nearest<T: Lists>(page: &T, at: usize, down: bool) -> Option<usize> {
    let is_one = |at: &usize| page.name(*at).is_some();
    let below = || (at..page.count()).find(is_one);
    let above = || (0..=at).rev().find(is_one);
    if down { below().or_else(above) } else { above().or_else(below) }
}

/// Chooses the row, or all from where a range began.
pub(crate) fn choose<T: Lists>(
    page: &mut T,
    at: usize,
    extends: bool,
    window: &mut Window,
    cx: &mut Context<T>,
) {
    let Some(name) = page.name(at) else { return };
    let anchor = page.listing().chosen.anchor().and_then(|it| page.place(it));
    let is_news = match anchor.filter(|_| extends) {
        Some(anchor) => {
            let rows = anchor.min(at)..=anchor.max(at);
            let names: Vec<_> = rows.filter_map(|it| page.name(it)).collect();
            page.listing_mut().chosen.range(names, name);
            true
        }
        None => page.listing_mut().chosen.one(name),
    };
    let listing = page.listing_mut();
    listing.chosen.place = at;
    listing.show(at);
    if is_news {
        page.chose(window, cx);
    }
    cx.notify();
}

fn step<T: Lists>(
    page: &mut T,
    by: isize,
    extends: bool,
    window: &mut Window,
    cx: &mut Context<T>,
) {
    let Some(last) = page.count().checked_sub(1) else { return };
    let before = page.listing().chosen.place;
    let to = match lead(page) {
        Some(at) => at.saturating_add_signed(by),
        // It is gone, and another is in its place.
        None if before > 0 => before,
        None if by < 0 => last,
        None => 0,
    };
    if let Some(at) = nearest(page, to.min(last), by > 0) {
        choose(page, at, extends, window, cx);
    }
}

/// Opens or closes what is under the row, or goes to it, or up to what the
/// row is under.
fn fold<T: Lists>(page: &mut T, opens: bool, window: &mut Window, cx: &mut Context<T>) -> bool {
    let Some(at) = lead(page) else { return false };
    let look = page.look(at, cx);
    match look.is_open {
        Some(is_open) if is_open != opens => page.folded(at, opens, cx),
        Some(_) if opens => step(page, 1, false, window, cx),
        _ if !opens && look.depth > 0 => {
            let above = (0..at).rev().find(|it| page.look(*it, cx).depth < look.depth);
            let above = above.filter(|it| page.name(*it).is_some());
            let Some(above) = above else { return false };
            choose(page, above, false, window, cx);
        }
        _ => return false,
    }
    true
}

/// Asks what to do to those chosen, below the one that leads.
fn ask<T: Lists>(page: &mut T, at: usize, window: &mut Window, cx: &mut Context<T>) {
    menu(page, below(page, at), window, cx);
}

/// Below the row that leads: where a menu opens that a key asked for.
pub fn below_lead<T: Lists>(page: &T) -> Option<Point<Pixels>> {
    lead(page).map(|at| below(page, at))
}

fn below<T: Lists>(page: &T, at: usize) -> Point<Pixels> {
    let list = page.listing().scroll.0.borrow().base_handle.clone();
    let bounds = list.bounds();
    let below = bounds.top() + list.offset().y + ROW * (at + 1) as f32;
    point(bounds.left() + px(24.0), below.clamp(bounds.top(), bounds.bottom()))
}

pub(crate) fn menu<T: Lists>(
    page: &mut T,
    at: Point<Pixels>,
    window: &mut Window,
    cx: &mut Context<T>,
) {
    let names = chosen_names(page);
    let entries = page.menu(&names, cx);
    if !entries.is_empty() {
        page.listing_mut().hold.ask(true);
        page.open_menu(entries, at, window, cx);
    }
}

/// Does what a list does with the key; `false` where that is nothing, and the
/// key is the page's. No letter is the list's but `m`, the menu's.
pub fn key<T: Lists>(
    page: &mut T,
    event: &KeyDownEvent,
    window: &mut Window,
    cx: &mut Context<T>,
) -> bool {
    let (key, held) = (event.keystroke.key.as_str(), event.keystroke.modifiers);
    let extends = held == Modifiers::shift();
    let is_plain = !held.modified();
    let rows = isize::try_from(page.listing().page()).unwrap_or(1);
    match (key, lead(page)) {
        ("a", at) if held == Modifiers::secondary_key(cx) => {
            let names: Vec<_> = (0..page.count()).filter_map(|it| page.name(it)).collect();
            let lead = at.and_then(|it| page.name(it)).or_else(|| names.first().cloned());
            if let Some(lead) = lead {
                page.listing_mut().chosen.range(names, lead);
                page.chose(window, cx);
            }
        }
        ("f10", Some(at)) if extends => ask(page, at, window, cx),
        _ if !is_plain && !extends => return false,
        ("down", _) => step(page, 1, extends, window, cx),
        ("up", _) => step(page, -1, extends, window, cx),
        ("pagedown", _) => step(page, rows, extends, window, cx),
        ("pageup", _) => step(page, -rows, extends, window, cx),
        ("home" | "end", _) => {
            let is_end = key == "end";
            let at = if is_end { page.count().saturating_sub(1) } else { 0 };
            if let Some(at) = nearest(page, at, !is_end) {
                choose(page, at, extends, window, cx);
            }
        }
        ("right" | "left", _) if is_plain => {
            let is_right = key == "right";
            let by = if is_right { 60.0 } else { -60.0 };
            if !fold(page, is_right, window, cx) && !page.listing().side.move_by(by) {
                return false;
            }
        }
        ("enter", Some(at)) if is_plain => page.opened(at, window, cx),
        ("space", Some(at)) if is_plain => page.peeked(at, window, cx),
        ("m", Some(at)) if is_plain => ask(page, at, window, cx),
        _ => return false,
    }
    cx.stop_propagation();
    cx.notify();
    true
}
