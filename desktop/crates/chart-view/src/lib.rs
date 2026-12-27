//! A chart over time, drawn: `overterm-chart` says where everything is, this paints it.
//!
//! A [`ChartView`] fills what it is given. Several of a page share a [`Pointer`]: the moment
//! under the mouse is marked on all of them, and what everything was then stands beside the
//! mouse. Its title and its newest value are its owner's, who knows what they mean.
//!
//! - **The lines aren't drawn again for the mouse.** They are a view of their own
//!   ([`lines`]), kept until the chart or its size is another. What follows the mouse lies
//!   over it.
//! - **Nothing is said by a colour alone.** What the lines are held against has dashes of its
//!   own and its name at its end, and a chart is said in a sentence to who can't see it.

mod cells;
pub mod colors;
mod lines;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use gpui::accesskit::Role as Spoken;
use gpui::{
    Anchor, Bounds, Context, Entity, EntityId, EventEmitter, Hsla, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, Render, SharedString, StyleRefinement,
    Subscription, Window, anchored, canvas, deferred, div, fill, point, prelude::*, px, size,
};
use overterm_chart::{Chart, Hidden, Plot, Series, Tip, Window as Time, Zone};
use overterm_window::{ChromeTheme, tip};

pub use cells::cells;
use lines::Lines;

/// What a line of small words takes.
const WORDS: Pixels = px(12.0);
const SMALL: Pixels = px(10.0);
/// Further than this with the button down is a stretch that is chosen.
const DRAG: Pixels = px(4.0);
/// More of them beside the mouse hide what they are about.
const ROWS: usize = 14;

/// The moment that somebody points at, on all charts of a page.
#[derive(Debug, Default)]
pub struct Pointer {
    at: Option<At>,
    /// What is being chosen: from where the button went down to where the mouse is.
    chosen: Option<(i64, i64)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct At {
    moment: i64,
    /// The chart that the mouse is on, which says what was then.
    on: EntityId,
    mouse: Point<Pixels>,
}

impl Pointer {
    /// The moment under the mouse.
    pub fn moment(&self) -> Option<i64> {
        self.at.map(|at| at.moment)
    }
}

/// What a person does with a chart.
#[derive(Clone, Debug, PartialEq)]
pub enum ChartEvent {
    /// A marker was pressed: what it is about can be opened beside `at`. With Option, or Alt,
    /// the time around it is meant.
    Marker { id: String, at: Point<Pixels>, is_around: bool },
    /// A stretch was dragged over, to be looked at more closely.
    Zoom(Time),
}

/// Where everything is, of a size.
type Sized = ((f32, f32), Rc<Plot>);

/// What is drawn: the chart, what of it is hidden, and where everything of that is.
struct Shown {
    chart: Arc<Chart>,
    hidden: Hidden,
    zone: Zone,
    theme: ChromeTheme,
    /// Without ticks and words, for a chart that is as high as a few lines of text.
    is_bare: bool,
    /// The line that is pointed at in the legend: the others step back.
    looked_at: Option<String>,
    /// Kept while the size is the same.
    plot: RefCell<Option<Sized>>,
    /// Where the lines were drawn last, in the window.
    place: Cell<Bounds<Pixels>>,
}

impl Shown {
    fn plot(&self, bounds: Bounds<Pixels>) -> Rc<Plot> {
        let size = (bounds.size.width.as_f32(), bounds.size.height.as_f32());
        let mut kept = self.plot.borrow_mut();
        if let Some((_, plot)) = kept.as_ref().filter(|(of, _)| *of == size) {
            return plot.clone();
        }
        let plot = match self.is_bare {
            true => Plot::bare(&self.chart, size, &self.hidden, self.zone),
            false => Plot::new(&self.chart, size, &self.hidden, self.zone),
        };
        let plot = Rc::new(plot);
        *kept = Some((size, plot.clone()));
        plot
    }

    /// Of a line, seen through as it steps back behind the one that is looked at.
    fn alpha(&self, id: &str) -> f32 {
        if self.looked_at.as_deref().is_none_or(|it| it == id) { 1.0 } else { 0.25 }
    }
}

type Kept = Rc<RefCell<Shown>>;

/// A chart in as much room as it is given.
pub struct ChartView {
    shown: Kept,
    lines: Entity<Lines>,
    pointer: Entity<Pointer>,
    zooms: bool,
    _observing: Subscription,
}

impl EventEmitter<ChartEvent> for ChartView {}

impl ChartView {
    pub fn new(
        chart: Arc<Chart>,
        pointer: Entity<Pointer>,
        zone: Zone,
        theme: &ChromeTheme,
        cx: &mut Context<Self>,
    ) -> Self {
        let shown = Rc::new(RefCell::new(Shown {
            hidden: Hidden::at_first(&chart),
            chart,
            zone,
            theme: *theme,
            is_bare: false,
            looked_at: None,
            plot: RefCell::default(),
            place: Cell::default(),
        }));
        let lines = cx.new(|_| Lines::new(shown.clone()));
        let _observing = cx.observe(&pointer, |_, _, cx| cx.notify());
        Self { shown, lines, pointer, zooms: false, _observing }
    }

    /// Without the axes and the legend: a line in a card, or in a row.
    pub fn bare(self) -> Self {
        self.shown.borrow_mut().is_bare = true;
        self
    }

    /// Lets a person drag over a stretch of it ([`ChartEvent::Zoom`]).
    pub fn zooms(mut self) -> Self {
        self.zooms = true;
        self
    }

    pub fn chart(&self) -> Arc<Chart> {
        self.shown.borrow().chart.clone()
    }

    /// What of it a person has hidden, for a copy of what is shown.
    pub fn hidden(&self) -> Hidden {
        self.shown.borrow().hidden.clone()
    }

    pub fn set_chart(&mut self, chart: Arc<Chart>, cx: &mut Context<Self>) {
        let mut shown = self.shown.borrow_mut();
        if Arc::ptr_eq(&shown.chart, &chart) || shown.chart == chart {
            return;
        }
        // A line that wasn't there before and is off by itself is off now too.
        let is_new = |series: &&Series| !shown.chart.series.iter().any(|it| it.id == series.id);
        let new = chart.series.iter().filter(is_new).filter(|series| series.is_off);
        let new: Vec<_> = new.map(|series| series.id.clone()).collect();
        shown.hidden.series.extend(new);
        shown.chart = chart;
        drop(shown);
        self.draw_again(cx);
    }

    pub fn apply(&mut self, theme: &ChromeTheme, cx: &mut Context<Self>) {
        if self.shown.borrow().theme != *theme {
            self.shown.borrow_mut().theme = *theme;
            self.draw_again(cx);
        }
    }

    fn draw_again(&mut self, cx: &mut Context<Self>) {
        self.shown.borrow_mut().plot.take();
        self.lines.update(cx, |_, cx| cx.notify());
        cx.notify();
    }

    // The legend.

    /// A press shows this line alone, and another all of them again. With the menu's key it
    /// is one more or one less, but never none.
    fn press(&mut self, id: &str, is_one_more: bool, cx: &mut Context<Self>) {
        {
            let mut shown = self.shown.borrow_mut();
            let all: Vec<String> = shown.chart.legend().map(|series| series.id.clone()).collect();
            let hidden = &mut shown.hidden.series;
            if is_one_more {
                let left = all.iter().filter(|it| !hidden.contains(*it)).count();
                if !hidden.remove(id) && left > 1 {
                    hidden.insert(id.to_owned());
                }
            } else {
                let alone = all.into_iter().filter(|it| it != id).collect();
                *hidden = if *hidden == alone { Default::default() } else { alone };
            }
        }
        self.draw_again(cx);
    }

    fn look_at(&mut self, id: Option<&str>, cx: &mut Context<Self>) {
        self.shown.borrow_mut().looked_at = id.map(str::to_owned);
        self.lines.update(cx, |_, cx| cx.notify());
    }

    fn legend(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let shown = self.shown.borrow();
        let (chart, theme) = (&shown.chart, &shown.theme);
        let series: Vec<_> = chart.legend().collect();
        let beside: Vec<_> = chart.beside().map(|series| &*series.name).collect();
        let item = |id: String, name: &str, is_hidden: bool| {
            let ring = theme.accent;
            div()
                .id(SharedString::from(id))
                .role(Spoken::CheckBox)
                .aria_label(SharedString::from(name.to_owned()))
                .aria_toggled(if is_hidden { false.into() } else { true.into() })
                .tab_index(0)
                .border_1()
                .border_color(gpui::transparent_black())
                .rounded(px(4.0))
                .focus_visible(move |style| style.border_color(ring))
                .flex()
                .items_center()
                .gap(px(4.0))
                .max_w(px(220.0))
                .opacity(if is_hidden { 0.5 } else { 1.0 })
        };
        let mut items = Vec::new();
        for (place, of) in series.iter().enumerate().filter(|_| series.len() > 1) {
            let color = colors::line(place, theme.is_dark);
            let (id, hovered) = (of.id.clone(), of.id.clone());
            let one = item(format!("line {}", of.id), &of.name, shown.hidden.series.contains(&id))
                .child(div().flex_none().size(px(8.0)).rounded(px(2.0)).bg(color))
                .child(div().min_w_0().truncate().child(of.name.clone()))
                .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                    this.press(&id, event.modifiers().secondary(cx), cx);
                }))
                .on_hover(cx.listener(move |this, is_over: &bool, _, cx| {
                    this.look_at(is_over.then_some(&*hovered), cx);
                }));
            items.push(one);
        }
        if !beside.is_empty() {
            let ink = theme.text3;
            let dashes = canvas(
                |_, _, _| (),
                move |bounds, (), window, _| {
                    for at in [0.0, 5.0, 10.0] {
                        let from = bounds.origin + point(px(at), px(0.0));
                        window.paint_quad(fill(Bounds::new(from, size(px(3.0), px(1.0))), ink));
                    }
                },
            );
            let does = if shown.hidden.beside { "shown again" } else { "hidden" };
            let one = item("levels".into(), "Lines", shown.hidden.beside)
                .child(dashes.flex_none().w(px(13.0)).h(px(1.0)))
                .child("Lines")
                .tooltip(tip(format!("{}: {does}", beside.join(", ")), theme))
                .on_click(cx.listener(|this, _, _, cx| {
                    let is_hidden = this.shown.borrow().hidden.beside;
                    this.shown.borrow_mut().hidden.beside = !is_hidden;
                    this.draw_again(cx);
                }));
            items.push(one);
        }
        let legend = div().flex().flex_none().flex_wrap().justify_end().gap_x(px(6.0));
        let legend = legend.pb(px(2.0)).text_size(px(11.0)).text_color(theme.text3);
        (!items.is_empty()).then(|| legend.children(items))
    }

    // The mouse.

    fn moves(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let (plot, x) = self.under(event.position);
        let on = cx.entity_id();
        let moment = plot.tip(x).map(|tip| tip.at);
        let to = plot.at(x);
        let is_down = event.pressed_button == Some(MouseButton::Left);
        self.pointer.update(cx, |pointer, cx| {
            let at = moment.map(|moment| At { moment, on, mouse: event.position });
            // It was let go outside the window.
            let chosen = pointer.chosen.filter(|_| is_down).map(|(from, _)| (from, to));
            if (pointer.at, pointer.chosen) != (at, chosen) {
                (pointer.at, pointer.chosen) = (at, chosen);
                cx.notify();
            }
        });
    }

    fn leaves(&mut self, cx: &mut Context<Self>) {
        let on = cx.entity_id();
        self.pointer.update(cx, |pointer, cx| {
            if pointer.at.take_if(|at| at.on == on).is_some() {
                cx.notify();
            }
        });
    }

    fn goes_down(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        let (plot, x) = self.under(event.position);
        let place = self.shown.borrow().place.get();
        // On its foot, where it is thick enough to be hit.
        let is_low = event.position.y > place.bottom() - px(14.0);
        if let Some(marker) = plot.marker(x).filter(|_| is_low) {
            let id = self.shown.borrow().chart.markers[marker].id.clone();
            let at = event.position;
            cx.emit(ChartEvent::Marker { id, at, is_around: event.modifiers.alt });
        } else if self.zooms {
            let from = plot.at(x);
            self.pointer.update(cx, |pointer, _| pointer.chosen = Some((from, from)));
        }
    }

    fn goes_up(&mut self, _: &MouseUpEvent, cx: &mut Context<Self>) {
        let chosen = self.pointer.update(cx, |pointer, cx| {
            let chosen = pointer.chosen.take();
            cx.notify();
            chosen
        });
        let Some((a, b)) = chosen else { return };
        let place = self.shown.borrow().place.get();
        let plot = self.shown.borrow().plot(place);
        if px((plot.x(a) - plot.x(b)).abs()) >= DRAG {
            cx.emit(ChartEvent::Zoom(Time { start: a.min(b), end: a.max(b) }));
        }
    }

    /// What is at a place in the window.
    fn under(&self, position: Point<Pixels>) -> (Rc<Plot>, f32) {
        let shown = self.shown.borrow();
        let place = shown.place.get();
        (shown.plot(place), (position.x - place.left()).as_f32())
    }

    /// What follows the mouse: the moment on the lines, and a stretch that is chosen.
    fn over(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let pointer = self.pointer.read(cx);
        let (at, chosen, shown) = (pointer.moment(), pointer.chosen, self.shown.clone());
        let paint = move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut gpui::App| {
            let shown = shown.borrow();
            let (plot, theme) = (shown.plot(bounds), &shown.theme);
            let mut bar = |from: f32, to: f32, color: Hsla| {
                let from_top = bounds.origin + point(px(from), px(plot.top));
                let size = size(px(to - from), px(plot.bottom - plot.top));
                window.paint_quad(fill(Bounds::new(from_top, size), color));
            };
            if let Some((a, b)) = chosen {
                let [a, b] = [a, b].map(|at| plot.x(at).clamp(plot.left, plot.right));
                bar(a.min(b), a.max(b), theme.text3.opacity(0.18));
            }
            let Some(x) = at.map(|at| plot.x(at)) else { return };
            if !(plot.left..=plot.right).contains(&x) {
                return;
            }
            bar(x - 0.5, x + 0.5, theme.text3);
            for (colour, y) in at.map(|at| plot.dots(at)).unwrap_or_default() {
                let corner = bounds.origin + point(px(x - 3.0), px(y - 3.0));
                let dot = Bounds::new(corner, size(px(6.0), px(6.0)));
                let color = colors::line(colour, theme.is_dark);
                window.paint_quad(fill(dot, color).corner_radii(px(3.0)));
            }
        };
        canvas(|_, _, _| (), paint).absolute().size_full()
    }

    /// What everything was at the moment under the mouse, beside it.
    fn beside(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let at = self.pointer.read(cx).at.filter(|at| at.on == cx.entity_id())?;
        let shown = self.shown.borrow();
        let place = shown.place.get();
        let plot = shown.plot(place);
        let Tip { x, time, rows, .. } = plot.tip_at(at.moment)?;
        let theme = &shown.theme;
        let quiet = |words: String| div().text_color(theme.text3).child(words);
        let mark = |color: Hsla, is_line: bool| {
            let mark = div().flex_none().w(px(6.0)).bg(color);
            if is_line { mark.h(px(6.0)).rounded(px(3.0)) } else { mark.h(px(1.0)) }
        };
        let row = |row: &overterm_chart::TipRow| {
            let color = match row.colour {
                Some(place) => colors::line(place, theme.is_dark),
                None => colors::beside(row.role, theme.is_dark),
            };
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(mark(color, row.colour.is_some()))
                .child(quiet(row.name.clone()).flex_1().min_w_0().max_w(px(260.0)).truncate())
                .child(div().flex_none().child(row.value.clone()))
        };
        let left = rows.len().saturating_sub(ROWS);
        let near = plot.marker((at.mouse.x - place.left()).as_f32());
        let marker = near.map(|marker| &shown.chart.markers[marker]).map(|marker| {
            let color = colors::marker(marker.tone, theme.is_dark);
            div().max_w(px(320.0)).text_color(color).child(marker.title.clone())
        });
        let card = div()
            .flex()
            .flex_col()
            .gap(px(1.0))
            .p(px(6.0))
            .rounded(px(4.0))
            .bg(theme.menu)
            .border_1()
            .border_color(theme.menu_edge)
            .text_size(SMALL)
            .line_height(px(13.0))
            .text_color(theme.text)
            .child(time)
            .children(rows.iter().take(ROWS).map(row))
            .children((left > 0).then(|| quiet(format!("+{left} more"))))
            .children(marker);
        // On the side that has the room.
        let is_right = x > (plot.left + plot.right) / 2.0;
        let (anchor, x) = match is_right {
            true => (Anchor::TopRight, px(x - 10.0)),
            false => (Anchor::TopLeft, px(x + 10.0)),
        };
        let corner = place.origin + point(x, px(4.0));
        let card = anchored()
            .anchor(anchor)
            .position(corner)
            .snap_to_window_with_margin(px(8.0))
            .child(card);
        Some(deferred(card).with_priority(1))
    }
}

/// `1h`, `15m`, `7d`: a time as somebody would say it who looks at its chart.
fn length(ms: i64) -> String {
    let minutes = (ms.max(0) + 30_000) / 60_000;
    match (minutes / 1_440, minutes % 1_440 / 60, minutes % 60) {
        (0, 0, minutes) => format!("{minutes}m"),
        (0, hours, 0) => format!("{hours}h"),
        (0, hours, minutes) => format!("{hours}h {minutes}m"),
        (days, 0, 0) => format!("{days}d"),
        (days, hours, _) => format!("{days}d {hours}h"),
    }
}

impl Render for ChartView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (is_bare, says) = {
            let shown = self.shown.borrow();
            let last = format!("last {}", length(shown.chart.window.length()));
            (shown.is_bare, shown.chart.said(&last, shown.zone))
        };
        let legend = (!is_bare).then(|| self.legend(cx)).flatten();
        let kept = self.shown.clone();
        // Before anything of this frame asks where it is.
        let measured =
            canvas(move |bounds, _, _| kept.borrow().place.set(bounds), |_, (), _, _| ());
        let plot = div()
            .id("plot")
            .role(Spoken::Image)
            .aria_label(says)
            .relative()
            .flex_1()
            .min_h_0()
            // Under the lines, for the words of the time.
            .when(!is_bare, |it| it.mb(WORDS + px(2.0)))
            .child(measured.absolute().size_full())
            .child(self.lines.clone().cached(StyleRefinement::default().absolute().size_full()))
            .child(self.over(cx))
            .children(self.beside(cx))
            .on_mouse_move(cx.listener(|this, event, _, cx| this.moves(event, cx)))
            .on_hover(cx.listener(|this, is_over: &bool, _, cx| {
                if !is_over {
                    this.leaves(cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event, _, cx| this.goes_down(event, cx)),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, event, _, cx| this.goes_up(event, cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, event, _, cx| {
                    if this.pointer.read(cx).at.is_none_or(|at| at.on == cx.entity_id()) {
                        this.goes_up(event, cx);
                    }
                }),
            );
        div().size_full().flex().flex_col().children(legend).child(plot)
    }
}

#[cfg(test)]
mod tests;
