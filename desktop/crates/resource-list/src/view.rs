//! The list drawn, and what the pointer does to it.

use std::ops::Range;
use std::time::Instant;

use gpui::accesskit::Role;
use gpui::{
    AnyElement, ClickEvent, Context, CursorStyle, DispatchPhase, Div, FontWeight, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, ScrollEvent, SharedString, Stateful,
    Window, canvas, div, font, prelude::*, px, uniform_list,
};
use gpui_base::Scrollbar;
use overterm_window::{ChromeTheme, Entry, Icon, MenuItem, icon, tip};

use crate::keys::{choose, menu};
use crate::{Cell, Column, Lists, ROW, Shows, Sort};

const HEAD: Pixels = px(24.0);
const INDENT: f32 = 14.0;
/// Of a cell, on both sides.
const SIDE: Pixels = px(6.0);
/// The columns behind the first are seen at least so wide.
const LEAST: f32 = 120.0;

/// The page's rows under their columns. `empty` is in their place where there
/// are none.
pub fn list<T: Lists>(
    page: &mut T,
    id: &'static str,
    empty: Option<AnyElement>,
    window: &mut Window,
    cx: &mut Context<T>,
) -> AnyElement {
    let count = page.count();
    let is_focused = page.focus().is_focused(window);
    let listing = page.listing_mut();
    if is_focused {
        // The menu that had the keyboard is closed.
        listing.hold.ask(false);
    }
    listing.side.set_total(listing.columns.others());
    let (scroll, side) = (listing.scroll.clone(), listing.side.clone());
    let thumb = page.theme().idle;
    let rows = match empty.filter(|_| count == 0) {
        Some(empty) => div().size_full().child(empty).into_any_element(),
        None => {
            let draw = |page: &mut T, range: Range<usize>, _: &mut Window, cx: &mut Context<T>| {
                range.map(|at| row(page, at, cx)).collect::<Vec<_>>()
            };
            let mut rows = uniform_list("rows", count, cx.processor(draw)).track_scroll(&scroll);
            // Sideways is the columns' own.
            rows.style().restrict_scroll_to_axis = Some(true);
            rows.size_full().into_any_element()
        }
    };
    let bar = |bar: Scrollbar| {
        bar.styles(move |styles| styles.thumb(|it| it.bg(thumb)).thumb_hover(|it| it.bg(thumb)))
    };
    let body = div()
        .id("body")
        .role(Role::RowGroup)
        .relative()
        .flex_1()
        .min_h_0()
        .on_mouse_move(cx.listener(|page, _, _, _| {
            page.listing_mut().hold.moved(Instant::now());
        }))
        .on_hover(cx.listener(|page, is_over, _, _| {
            if !is_over {
                page.listing_mut().hold.left();
            }
        }))
        .on_scroll(cx.listener(|page, event: &ScrollEvent, window, cx| {
            let by = event.delta.pixel_delta(window.line_height());
            // Fingers go a little sideways on the way down.
            if by.x.abs() > by.y.abs() && page.listing().side.move_by((-by.x).into()) {
                cx.notify();
            }
        }))
        // Below the last row: nothing is meant.
        .on_click(cx.listener(|page, _, window, cx| {
            window.focus(&page.focus().clone(), cx);
            if page.listing_mut().chosen.clear() {
                page.chose(window, cx);
            }
            cx.notify();
        }))
        .child(rows)
        .child(bar(Scrollbar::vertical(&scroll)))
        .when(side.overflows(), |it| it.child(bar(Scrollbar::horizontal(&side))));
    div()
        .id(id)
        .role(Role::Table)
        .aria_row_count(count + 1)
        .relative()
        .size_full()
        .flex()
        .flex_col()
        .font_weight(FontWeight::NORMAL)
        .child(head(page, cx))
        .child(body)
        .children(page.listing().drag.is_some().then(|| drags_a_side(cx)))
        .into_any_element()
}

/// Follows the pointer wherever it goes with what it holds, until it lets go.
pub(crate) fn drags<T: Render>(
    cx: &Context<T>,
    goes: impl Fn(&mut T, Pixels, &mut Context<T>) + 'static,
    ends: impl Fn(&mut T, &mut Context<T>) + 'static,
) -> AnyElement {
    let view = cx.entity();
    let follow = move |window: &mut Window| {
        let own = view.clone();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
            if phase == DispatchPhase::Bubble {
                own.update(cx, |page, cx| goes(page, event.position.x, cx));
            }
        });
        window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
            if phase == DispatchPhase::Bubble {
                view.update(cx, |page, cx| ends(page, cx));
            }
        });
    };
    let follow = canvas(|_, _, _| {}, move |_, (), window, _| follow(window));
    follow.absolute().size_0().into_any_element()
}

/// A column's side with the pointer.
fn drags_a_side<T: Lists>(cx: &Context<T>) -> AnyElement {
    let goes = |page: &mut T, at: Pixels, cx: &mut Context<T>| {
        let listing = page.listing_mut();
        if let Some((column, from, width)) = listing.drag.clone() {
            listing.columns.set_width(&column, width + f32::from(at - from));
            cx.notify();
        }
    };
    drags(cx, goes, |page, cx| {
        if page.listing_mut().drag.take().is_some() {
            page.arranged(cx);
            cx.notify();
        }
    })
}

/// The first column's cell and, beside it, the others', of a row or of the
/// titles: laid out alike, they stand under one another.
fn beside<T: Lists>(page: &T, first: Div, others: Vec<(usize, AnyElement)>) -> [Div; 2] {
    let listing = page.listing();
    let columns = &listing.columns;
    let width = columns.get(0).map_or(0.0, |it| columns.width(&it.id));
    let first = first
        .flex_basis(px(width))
        .flex_grow(if columns.fills() { 1.0 } else { 0.0 })
        .flex_shrink(1.0)
        .min_w(px(columns.least()))
        .h_full();
    let (total, x) = (columns.others(), listing.side.x());
    let others = others.into_iter().map(|(at, cell)| {
        let range = columns.range(at);
        let place = div().absolute().top_0().h_full();
        place.left(px(range.start - x)).w(px(range.end - range.start)).child(cell)
    });
    let others = div()
        .relative()
        .h_full()
        .overflow_hidden()
        .flex_basis(px(total))
        .flex_grow(0.0)
        // Long before the first one does.
        .flex_shrink(1000.0)
        .min_w(px(total.min(LEAST)))
        .children(others);
    [first, others]
}

/// Those of the others that are in sight.
pub(crate) fn seen<T: Lists>(page: &T) -> Range<usize> {
    let listing = page.listing();
    match listing.side.width() {
        Some(width) => listing.columns.between(listing.side.x(), listing.side.x() + width),
        None => 1..listing.columns.len().max(1),
    }
}

fn head<T: Lists>(page: &mut T, cx: &mut Context<T>) -> impl IntoElement + use<T> {
    let theme = *page.theme();
    let others: Vec<_> = seen(page).filter_map(|at| Some((at, title(page, at, cx)?))).collect();
    let [first, others] = beside(page, div().children(title(page, 0, cx)), others);
    // What is drawn tells how much room there is.
    let (view, side) = (cx.entity(), page.listing().side.clone());
    let measure = canvas(
        move |bounds, _, cx| {
            if side.set_view(bounds) {
                view.update(cx, |_, cx| cx.notify());
            }
        },
        |_, (), _, _| {},
    );
    div()
        .id("titles")
        .role(Role::Row)
        .aria_row_index(1)
        .flex_none()
        .w_full()
        .h(HEAD)
        .px(px(4.0))
        .flex()
        .border_b_1()
        .border_color(theme.border)
        .text_size(px(11.0))
        .text_color(theme.text3)
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(|page, event: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                let entries = choices(page, cx);
                page.open_menu(entries, event.position, window, cx);
            }),
        )
        .child(first)
        .child(others.child(measure.absolute().inset_0().size_full()))
}

/// Which columns there are to show.
fn choices<T: Lists>(page: &T, cx: &Context<T>) -> Vec<Entry> {
    type Does<T> = Box<dyn Fn(&mut T)>;
    let columns = &page.listing().columns;
    let view = cx.entity().downgrade();
    let item = |title: SharedString, does: Does<T>| {
        let view = view.clone();
        MenuItem::new(title, move |_, cx| {
            let _ = view.update(cx, |page, cx| {
                does(page);
                page.arranged(cx);
                cx.notify();
            });
        })
    };
    let mut entries: Vec<Entry> = Vec::new();
    for (column, is_shown) in columns.choices() {
        let id = column.id.clone();
        let does = move |page: &mut T| page.listing_mut().columns.show(&id, !is_shown);
        entries.push(item(column.title.clone(), Box::new(does)).checked(is_shown).into());
    }
    if !entries.is_empty() {
        entries.push(Entry::Line);
    }
    let reset = item("Reset Columns".into(), Box::new(|page| page.listing_mut().columns.reset()));
    entries.push(reset.enabled(columns.is_changed()).into());
    entries
}

fn title<T: Lists>(page: &T, at: usize, cx: &Context<T>) -> Option<AnyElement> {
    let theme = *page.theme();
    let listing = page.listing();
    let column = listing.columns.get(at)?;
    let (is_number, sorts) = (column.is_number(), column.sorts());
    let Column { id, title, help, .. } = column.clone();
    let sort = listing.sort.as_ref().filter(|it| it.column == id).map(|it| it.is_descending);
    let (arrow, spoken) = match sort {
        Some(true) => (Some("↓"), ", sorted, the highest first"),
        Some(false) => (Some("↑"), ", sorted, the lowest first"),
        None => (None, ""),
    };
    let named = id.clone();
    let press = cx.listener(move |page: &mut T, _: &ClickEvent, window, cx| {
        let listing = page.listing_mut();
        let before = listing.sort.as_ref().filter(|it| it.column == named);
        let is_descending = before.map_or(is_number, |it| !it.is_descending);
        listing.sort = Some(Sort { column: named.clone(), is_descending });
        window.focus(&page.focus().clone(), cx);
        page.sorted(window, cx);
        cx.notify();
    });
    let cell = div()
        .id(("title", at))
        .role(Role::ColumnHeader)
        .aria_column_index(at + 1)
        .aria_label(format!("{title}{spoken}"))
        .size_full()
        .flex()
        .items_center()
        .gap(px(3.0))
        .px(SIDE)
        .when(at == 0, |it| it.pl(px(8.0)))
        .when(is_number, |it| it.justify_end())
        .when(sort.is_some(), |it| it.text_color(theme.text))
        .when_some(help, |it, help| it.tooltip(tip(help, &theme)))
        .when(sorts, |it| it.hover(move |style| style.text_color(theme.text)).on_click(press))
        .child(div().min_w_0().truncate().child(title))
        .children(arrow.map(|it| div().flex_none().child(it)));
    Some(div().relative().size_full().child(cell).child(side(at, id, cx)).into_any_element())
}

/// What a column is made wider by.
fn side<T: Lists>(at: usize, id: T::Column, cx: &Context<T>) -> impl IntoElement + use<T> {
    div()
        .id(("side", at))
        .absolute()
        .top_0()
        .right_0()
        .w(px(6.0))
        .h_full()
        .cursor(CursorStyle::ResizeColumn)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |page, event: &MouseDownEvent, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
                let listing = page.listing_mut();
                if event.click_count == 2 {
                    listing.drag = None;
                    listing.columns.reset_width(&id);
                    page.arranged(cx);
                } else {
                    let width = listing.columns.width(&id);
                    listing.drag = Some((id.clone(), event.position.x, width));
                }
                cx.notify();
            }),
        )
        // Not the title's.
        .on_click(|_, _, cx| cx.stop_propagation())
}

fn row<T: Lists>(page: &mut T, at: usize, cx: &mut Context<T>) -> AnyElement {
    if at >= page.count() {
        return div().h(ROW).into_any_element();
    }
    let theme = *page.theme();
    let look = page.look(at, cx);
    let name = page.name(at);
    let is_heading = name.is_none();
    let is_chosen = name.is_some_and(|it| page.listing().chosen.contains(&it));
    let hovered = theme.row_hovered;
    let ground = div()
        .absolute()
        .top_0()
        .left(px(4.0))
        .right(px(4.0))
        .h_full()
        .rounded(px(6.0))
        .when_some(look.tint, |it, tint| it.bg(tint))
        .when(is_chosen, |it| it.bg(theme.row_selected))
        .when(!is_chosen && !is_heading, |it| {
            it.group_hover("row", move |style| style.bg(hovered))
        });
    let before = div()
        .pl(px(8.0 + INDENT * look.depth as f32))
        .flex_none()
        .h_full()
        .when(page.listing().has_folds, |it| it.child(chevron(at, look.is_open, &theme, cx)));
    let inside = match look.across {
        Some(across) => vec![before, div().flex_1().min_w_0().h_full().child(across)],
        None => {
            let cell = |page: &T, place: usize| {
                let column = page.listing().columns.get(place)?;
                let cell = page.cell(at, &column.id, cx);
                Some(drawn(cell, (at, place), column.is_number(), &theme))
            };
            let first = cell(page, 0).map(|it| div().flex_1().min_w_0().h_full().child(it));
            let first = div().flex().child(before).children(first);
            let others: Vec<_> =
                seen(page).filter_map(|place| Some((place, cell(page, place)?))).collect();
            beside(page, first, others).into()
        }
    };
    line(at, cx)
        .role(Role::Row)
        .aria_label(look.spoken)
        // The titles are the first.
        .aria_row_index(at + 2)
        .aria_selected(is_chosen)
        .aria_level(look.depth + 1)
        .when_some(look.is_open, |it, is_open| it.aria_expanded(is_open))
        .when(look.is_dim, |it| it.opacity(0.45))
        .text_color(if is_chosen { theme.text } else { theme.text2 })
        .child(ground)
        .children(inside)
        .on_click(cx.listener(move |page, event, window, cx| press(page, at, event, window, cx)))
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |page, event: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                window.focus(&page.focus().clone(), cx);
                let Some(name) = page.name(at) else { return };
                if !page.listing().chosen.contains(&name) {
                    choose(page, at, false, window, cx);
                }
                menu(page, event.position, window, cx);
                cx.notify();
            }),
        )
        .into_any_element()
}

fn turn<T: Lists>(page: &mut T, at: usize, cx: &mut Context<T>) {
    if let Some(is_open) = page.look(at, cx).is_open {
        page.folded(at, !is_open, cx);
        cx.notify();
    }
}

fn press<T: Lists>(
    page: &mut T,
    at: usize,
    event: &ClickEvent,
    window: &mut Window,
    cx: &mut Context<T>,
) {
    cx.stop_propagation();
    window.focus(&page.focus().clone(), cx);
    let Some(name) = page.name(at) else { return turn(page, at, cx) };
    let held = event.modifiers();
    let look = page.look(at, cx);
    if look.across.is_some() && look.is_open.is_some() && !held.modified() {
        // All of a heading is its switch, one that the keys come to as well.
        choose(page, at, false, window, cx);
        turn(page, at, cx);
    } else if event.click_count() == 2 && !held.modified() {
        page.opened(at, window, cx);
    } else if held.secondary(cx) {
        let chosen = &mut page.listing_mut().chosen;
        chosen.toggle(name);
        chosen.place = at;
        page.chose(window, cx);
    } else {
        choose(page, at, held.shift, window, cx);
        if !held.modified() {
            page.pressed(at, window, cx);
        }
    }
    cx.notify();
}

/// Room for it is left where nothing folds.
fn chevron<T: Lists>(
    at: usize,
    is_open: Option<bool>,
    theme: &ChromeTheme,
    cx: &Context<T>,
) -> impl IntoElement + use<T> {
    let shape = is_open.map(|is_open| if is_open { Icon::DOWN } else { Icon::MORE });
    div()
        .id(("fold", at))
        .w(px(14.0))
        .h_full()
        .flex()
        .items_center()
        .children(shape.map(|it| icon(it, px(10.0), theme.text3)))
        .when(is_open.is_some(), |it| {
            it.on_click(cx.listener(move |page, _, _, cx| {
                cx.stop_propagation();
                turn(page, at, cx);
            }))
        })
}

/// The row itself. While one is pressed, none moves.
fn line<T: Lists>(at: usize, cx: &Context<T>) -> Stateful<Div> {
    let release = |page: &mut T, _: &MouseUpEvent, _: &mut Window, _: &mut Context<T>| {
        page.listing_mut().hold.press(false, Instant::now());
    };
    div()
        .id(("row", at))
        .group("row")
        .relative()
        .flex()
        .w_full()
        .h(ROW)
        .px(px(4.0))
        .text_size(px(12.0))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|page, _, _, _| page.listing_mut().hold.press(true, Instant::now())),
        )
        .on_mouse_up(MouseButton::Left, cx.listener(release))
        .on_mouse_up_out(MouseButton::Left, cx.listener(release))
}

/// `key`: its row and column.
fn drawn(cell: Cell, key: (usize, usize), is_number: bool, theme: &ChromeTheme) -> AnyElement {
    let Cell { shows, icon: shape, color, help } = cell;
    let inside = div().size_full().flex().items_center();
    let inside = match shows {
        Shows::Drawn(element) => inside.child(element),
        Shows::Words(words) => {
            let shade = color.unwrap_or(theme.text2);
            inside
                .gap(px(5.0))
                .when(is_number, |it| {
                    it.justify_end().font(font(overterm_fonts::TEXT)).text_size(px(11.0))
                })
                .children(shape.map(|it| div().flex_none().child(icon(it, px(13.0), shade))))
                .child(div().min_w_0().truncate().child(words))
        }
    };
    div()
        .id(("cell", key.0.wrapping_mul(1024) + key.1))
        .role(Role::Cell)
        .aria_column_index(key.1 + 1)
        .size_full()
        .overflow_hidden()
        .when(key.1 > 0, |it| it.px(SIDE))
        .when_some(color, |it, color| it.text_color(color))
        .when_some(help, |it, help| it.tooltip(tip(help, theme)))
        .child(inside)
        .into_any_element()
}
