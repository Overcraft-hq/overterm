//! A document in its pane: the tools over it, its pages, and what is known of
//! it. What is seen is asked of the worker as it is drawn, and drawn again as
//! it comes.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui::{
    Bounds, ClipboardItem, Context, CursorStyle, DispatchPhase, Entity, FocusHandle, Hsla,
    MouseButton, MouseMoveEvent, MouseUpEvent, PinchEvent, Pixels as Px, Point, Role, ScrollDelta,
    ScrollEvent, SharedString, Stateful, Task, Window, canvas, div, point, prelude::*, px, size,
};
use gpui_base::input::InputState;
use gpui_base::{Scrollbar, ScrollbarHandle};
use overterm_pages::{Document, Page};

use super::choosing::{Copying, Held};
use super::finding::Finding;
use super::place::{ACTUAL, Fit, Place};
use super::sheet::Sheet;
use super::tiles::{Pictures, areas, size as pixels};
use super::words::{Letter, Library};
use super::work::{Got, PATIENCE, Wish, Worker};
use crate::keys::{self, *};
use crate::look::{Look, field_style, line, note};

/// After the size changed last, until pages are drawn at it that are there at
/// another: a finger may be going on.
const SETTLE: Duration = Duration::from_millis(80);

/// So many pages are read before a search or a copy comes to them.
const AHEAD: usize = 64;

/// Letters are looked through for so long at once.
const BRIEF: Duration = Duration::from_millis(8);

/// More than this isn't copied.
const COPIED: usize = 64 << 20;

/// By an arrow key, and by one line of a wheel.
const STEP: f64 = 60.0;

/// Where it is, for the view and its scroll bars.
#[derive(Clone)]
pub(super) struct Shared(pub(super) Rc<RefCell<(Place, Bounds<Px>)>>);

impl ScrollbarHandle for Shared {
    fn viewport_bounds(&self) -> Bounds<Px> {
        self.0.borrow().1
    }

    fn offset(&self) -> Point<Px> {
        let (_, [x, y]) = self.0.borrow().0.bar();
        point(px(x), px(y))
    }

    fn set_offset(&self, offset: Point<Px>) {
        self.0.borrow_mut().0.set_bar([offset.x.into(), offset.y.into()]);
    }

    fn content_size(&self) -> gpui::Size<Px> {
        let ([width, height], _) = self.0.borrow().0.bar();
        size(px(width), px(height))
    }
}

/// What a test looks at.
#[cfg(test)]
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Seen {
    pub pages: Range<usize>,
    pub current: usize,
    pub scale: f64,
    pub fit: Fit,
    pub chosen: Option<(Letter, Letter)>,
    pub bounds: Bounds<Px>,
    pub areas: Vec<[f64; 4]>,
    pub found: Option<String>,
    pub line: String,
}

pub(crate) struct PagesView {
    pub(super) name: SharedString,
    pub(super) pages: Arc<[Page]>,
    pub(super) bytes: u64,
    pub(super) place: Shared,
    /// Of the window's pixels to the interface's.
    pub(super) factor: f32,
    pub(super) worker: Worker,
    pub(super) pictures: Pictures,
    pub(super) library: Library,
    /// Pages that couldn't be drawn, at which scale, and why.
    pub(super) undrawn: HashMap<u32, (f32, SharedString)>,
    pub(super) unread: HashSet<usize>,
    /// When its size changed last.
    pub(super) sized: Option<Instant>,
    /// Looks again after a while whether there is more to be done.
    pub(super) again: Option<Task<()>>,
    /// From where to where: the keys and the pointer move the second.
    pub(super) chosen: Option<(Letter, Letter)>,
    pub(super) held: Option<Held>,
    /// Where the pointer was last, while it is held.
    pub(super) pointer: Point<Px>,
    pub(super) going: Option<Task<()>>,
    pub(super) is_over_words: bool,
    pub(super) menu: Option<Point<Px>>,
    pub(super) copying: Option<Copying>,
    pub(super) said: Option<String>,
    pub(super) find: Option<Finding>,
    /// The number of a page is being written.
    pub(super) number: Option<Entity<InputState>>,
    pub(super) look: Look,
    pub(super) focus: FocusHandle,
    _hears: Task<()>,
}

impl PagesView {
    pub fn new(
        name: SharedString,
        document: Document,
        look: Look,
        focus: FocusHandle,
        cx: &mut Context<Self>,
    ) -> Self {
        let pages = Arc::clone(document.pages());
        let bytes = document.bytes();
        let (worker, hears) = Self::hire(document, cx);
        // Pictures are the window's until it is told.
        cx.on_release(|view, cx| {
            view.pictures.clear();
            for image in view.pictures.gone.drain(..) {
                cx.drop_image(image, None);
            }
        })
        .detach();
        Self {
            name,
            place: Shared(Rc::new(RefCell::new((
                Place::new(Arc::clone(&pages)),
                Bounds::default(),
            )))),
            pages,
            bytes,
            factor: 1.0,
            worker,
            pictures: Pictures::default(),
            library: Library::default(),
            undrawn: HashMap::new(),
            unread: HashSet::new(),
            sized: None,
            again: None,
            chosen: None,
            held: None,
            pointer: Point::default(),
            going: None,
            is_over_words: false,
            menu: None,
            copying: None,
            said: None,
            find: None,
            number: None,
            look,
            focus,
            _hears: hears,
        }
    }

    fn hire(document: Document, cx: &mut Context<Self>) -> (Worker, Task<()>) {
        let (got, mut comes) = mpsc::unbounded();
        let hears = cx.spawn(async move |view, cx| {
            while let Some(got) = comes.next().await {
                if view.update(cx, |view: &mut Self, cx| view.receive(got, cx)).is_err() {
                    return;
                }
            }
        });
        (Worker::new(document, got), hears)
    }

    /// The file was written again.
    pub fn replace(&mut self, document: Document, cx: &mut Context<Self>) {
        self.pages = Arc::clone(document.pages());
        self.bytes = document.bytes();
        (self.worker, self._hears) = Self::hire(document, cx);
        // What was drawn stays until it is drawn again.
        self.pictures.outdate();
        self.library = Library::default();
        self.undrawn.clear();
        self.unread.clear();
        (self.chosen, self.held, self.menu) = (None, None, None);
        (self.copying, self.said, self.going) = (None, None, None);
        let pages = Arc::clone(&self.pages);
        self.place.0.borrow_mut().0.set_pages(pages);
        if let Some(find) = &self.find {
            let query = find.search.query().clone();
            self.look_for(query, None, cx);
        }
        cx.notify();
    }

    pub fn set_look(&mut self, look: Look, cx: &mut Context<Self>) {
        self.look = look;
        cx.notify();
    }

    #[cfg(test)]
    pub fn seen(&self) -> Seen {
        let place = self.place();
        Seen {
            pages: place.seen(),
            current: place.current(),
            scale: place.scale(),
            fit: place.fit(),
            chosen: self.chosen,
            bounds: self.place.0.borrow().1,
            areas: place.seen().map(|page| place.area(page)).collect(),
            found: self.find.as_ref().map(|find| find.search.words()),
            line: self.words(),
        }
    }

    #[cfg(any(test, feature = "diagnose"))]
    pub fn is_at_rest(&self) -> bool {
        let is_drawn = self.place().view()[1] > 0.0 && self.worker.is_idle();
        is_drawn
            && self.sized.is_none()
            && self.copying.is_none()
            && self.find.as_ref().is_none_or(|find| find.search.is_done())
            && self.place().seen().all(|page| {
                self.undrawn.contains_key(&(page as u32)) || self.pictures.has_some(page)
            })
    }

    pub(super) fn place(&self) -> Place {
        self.place.0.borrow().0.clone()
    }

    pub(super) fn change(&mut self, change: impl FnOnce(&mut Place), cx: &mut Context<Self>) {
        let mut shared = self.place.0.borrow_mut();
        let before = shared.0.scale();
        change(&mut shared.0);
        if shared.0.scale() != before {
            self.sized = Some(Instant::now());
        }
        drop(shared);
        self.menu = None;
        cx.notify();
    }

    pub(super) fn zoom(&mut self, factor: f64, cx: &mut Context<Self>) {
        self.change(|place| place.zoom(factor, place.view().map(|side| side / 2.0)), cx);
    }

    pub(super) fn actual_size(&mut self, cx: &mut Context<Self>) {
        self.change(|place| place.set_scale(ACTUAL, place.view().map(|side| side / 2.0)), cx);
    }

    /// Sideways, or by a page where there is nothing beside what is seen.
    fn sideways(&mut self, by: f64, cx: &mut Context<Self>) {
        self.change(
            |place| {
                let before = place.bar().1[0];
                let is_wide = f64::from(place.bar().0[0]) > place.view()[0] + 1.0;
                place.move_by(by * STEP, 0.0);
                if !is_wide && place.bar().1[0] == before {
                    place.go(place.current().saturating_add_signed(by as isize));
                }
            },
            cx,
        );
    }

    /// After a while everything is looked at once more.
    pub(super) fn look_again(&mut self, after: Duration, cx: &mut Context<Self>) {
        self.again = Some(cx.spawn(async move |view, cx| {
            cx.background_executor().timer(after).await;
            let _ = view.update(cx, |view, cx| {
                view.advance(cx);
                cx.notify();
            });
        }));
    }

    /// Tells the worker what is wanted now, the first most.
    fn plan(&mut self, cx: &mut Context<Self>) {
        let place = self.place();
        let factor = f64::from(self.factor);
        let scale = (place.scale() * factor) as f32;
        let [width, height] = place.view();
        if height == 0.0 {
            return;
        }
        let is_moving = self.sized.is_some_and(|since| since.elapsed() < SETTLE);
        if !is_moving {
            self.sized = None;
        }
        let seen = place.seen();
        let (mut wishes, mut soon, mut wanted) = (Vec::new(), Vec::new(), Vec::new());
        let mut is_waiting = false;
        for number in seen.start.saturating_sub(1)..(seen.end + 1).min(self.pages.len()) {
            let [left, top, ..] = place.area(number);
            // Half a view more above and below: what is seen next.
            let part = |more: f64| {
                [-left, -top - more, width - left, height - top + more].map(|side| side * factor)
            };
            let page = self.pages[number];
            let now = areas(number, page, scale, part(0.0));
            let next = areas(number, page, scale, part(height / 2.0));
            wanted.extend(next.iter().copied());
            let is_undrawn =
                self.undrawn.get(&(number as u32)).is_some_and(|(at, _)| scale > at / 2.0);
            if is_undrawn {
                continue;
            }
            if is_moving && self.pictures.has_some(number) {
                is_waiting |= !next.iter().all(|area| self.pictures.has(area));
                continue;
            }
            for area in next {
                if !self.pictures.has(&area) {
                    let list = if now.contains(&area) { &mut wishes } else { &mut soon };
                    list.push(Wish::Draw(area));
                }
            }
        }
        self.pictures.keep(&wanted, &self.pages);
        // The words under the pointer, and those that are read out.
        let words = seen.filter(|page| !self.library.has(*page) && !self.unread.contains(page));
        wishes.extend(words.map(Wish::Read));
        // Some at once: one a frame would be as slow as the screen.
        let some = |pages: &mut dyn Iterator<Item = usize>| -> Vec<Wish> {
            let lacks = |page: &usize| !self.library.has(*page) && !self.unread.contains(page);
            pages.take(AHEAD).filter(lacks).map(Wish::Read).collect()
        };
        if let Some(copying) = &self.copying {
            wishes.extend(some(&mut (copying.page..=copying.to.page)));
        }
        wishes.extend(soon);
        if let Some(find) = &self.find {
            wishes.extend(some(&mut find.search.ahead()));
        }
        let is_vain = self.worker.want(wishes);
        if is_waiting || is_moving {
            self.look_again(SETTLE, cx);
        } else if is_vain {
            self.look_again(PATIENCE, cx);
        }
    }

    fn receive(&mut self, got: Got, cx: &mut Context<Self>) {
        match got {
            Got::Drawn(area, image) => {
                self.undrawn.remove(&area.page);
                self.pictures.put(area, image);
            }
            Got::Words(page, words) => self.library.put(page, words),
            Got::Not(Wish::Draw(area), why) => {
                self.undrawn.insert(area.page, (area.scale, why.into()));
            }
            Got::Not(Wish::Read(page), _) => {
                self.unread.insert(page);
            }
        }
        self.advance(cx);
        cx.notify();
    }

    /// Goes on with what needs the words of page after page, as far as they
    /// are here.
    pub(super) fn advance(&mut self, cx: &mut Context<Self>) {
        let begun = Instant::now();
        while let Some(copying) = &mut self.copying {
            let Copying { from, to, page, text } = copying;
            let words = self.library.get(*page);
            if words.is_none() && !self.unread.contains(page) {
                break;
            }
            if let Some(words) = words {
                let first = if *page == from.page { from.at } else { 0 };
                let last = if *page == to.page { to.at } else { words.len() };
                if !text.is_empty() {
                    text.push('\n');
                }
                text.push_str(words.part(&(first..last.max(first))));
            }
            *page += 1;
            if text.len() > COPIED {
                self.said = Some("That is too much text to copy at once.".to_owned());
                self.copying = None;
            } else if *page > to.page {
                cx.write_to_clipboard(ClipboardItem::new_string(std::mem::take(text)));
                self.copying = None;
            }
        }
        let mut is_first = false;
        while let Some(find) = &mut self.find
            && let Some(page) = find.search.next()
        {
            let words = self.library.get(page);
            if words.is_none() && !self.unread.contains(&page) {
                break;
            }
            is_first |= find.search.look(words.as_deref());
            if begun.elapsed() > BRIEF {
                self.look_again(Duration::ZERO, cx);
                break;
            }
        }
        if is_first {
            self.show_match(cx);
        }
    }

    fn scroll(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let zooms = event.modifiers.platform || event.modifiers.control;
        let by = match event.delta {
            ScrollDelta::Pixels(by) if zooms => f64::from(by.y) * 0.01,
            ScrollDelta::Lines(by) if zooms => f64::from(by.y) * 0.12,
            delta => {
                let by = delta.pixel_delta(px(STEP as f32));
                return self.change(|place| place.move_by((-by.x).into(), (-by.y).into()), cx);
            }
        };
        self.zoom_at(by.clamp(-1.0, 1.0).exp(), event.position, cx);
    }

    fn zoom_at(&mut self, factor: f64, at: Point<Px>, cx: &mut Context<Self>) {
        let at = at - self.place.0.borrow().1.origin;
        self.change(|place| place.zoom(factor, [at.x.into(), at.y.into()]), cx);
    }

    // What is seen.

    /// What there is to know of it.
    pub(super) fn words(&self) -> String {
        let count = |count: usize, what: &str| {
            format!("{count} {what}{}", if count == 1 { "" } else { "s" })
        };
        let mut words =
            format!("{} — {}", count(self.pages.len(), "page"), overterm_reader::size(self.bytes));
        if self.copying.is_some() {
            words += " — copying…";
        }
        if !self.unread.is_empty() {
            words += &format!(" — the words of {} can't be read", count(self.unread.len(), "page"));
        }
        words
    }

    /// A page with all that lies on it.
    fn sheet(&mut self, number: usize, place: &Place) -> Sheet {
        let page = self.pages[number];
        let mut marks = Vec::new();
        let words = self.library.get(number);
        if let Some(words) = &words {
            let mut mark = |letters: &Range<usize>, color: Hsla| {
                marks.extend(words.bars(letters).into_iter().map(|bar| (bar, color)));
            };
            if let Some(find) = &self.find {
                let chosen = find.search.chosen().filter(|(page, _)| *page == number);
                for letters in find.search.on(number) {
                    let is_chosen = chosen.as_ref().is_some_and(|(_, own)| own == letters);
                    mark(letters, self.look.found[usize::from(is_chosen)]);
                }
            }
            if let Some(letters) = self.chosen_on(number) {
                mark(&letters, gpui::hsla(0.59, 0.9, 0.55, 0.35));
            }
        }
        let scale = (place.scale() * f64::from(self.factor)) as f32;
        let parts = self.pictures.of(number, page, scale);
        let why = self.undrawn.get(&(number as u32)).map(|(_, why)| why.clone());
        Sheet {
            number,
            area: place.area(number),
            size: pixels(page, scale),
            why: why.filter(|_| parts.is_empty()),
            parts,
            marks,
            scale: place.scale() as f32,
            said: words.map(|words| words.said()),
        }
    }

    fn body(&mut self, cx: &mut Context<Self>) -> Stateful<gpui::Div> {
        let place = self.place();
        let sheets: Vec<Sheet> = place.seen().map(|page| self.sheet(page, &place)).collect();
        let labels: Vec<_> = sheets.iter().map(|sheet| self.label(sheet)).collect();
        let cursor = if self.is_over_words || matches!(self.held, Some(Held::Letters)) {
            CursorStyle::IBeam
        } else {
            CursorStyle::Arrow
        };
        let edge = self.look.border;
        div()
            .id("pages")
            .role(Role::Document)
            .aria_label(self.name.clone())
            .key_context(keys::PAGES)
            .track_focus(&self.focus)
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .cursor(cursor)
            .on_action(cx.listener(|view, _: &FitWidth, _, cx| {
                view.change(|place| place.set_fit(Fit::Width), cx);
            }))
            .on_action(cx.listener(|view, _: &crate::keys::Fit, _, cx| {
                view.change(|place| place.set_fit(Fit::Page), cx);
            }))
            .on_action(cx.listener(|view, _: &ActualSize, _, cx| view.actual_size(cx)))
            .on_action(cx.listener(|view, _: &ZoomIn, _, cx| view.zoom(1.25, cx)))
            .on_action(cx.listener(|view, _: &ZoomOut, _, cx| view.zoom(0.8, cx)))
            .on_action(cx.listener(|view, _: &MoveUp, _, cx| {
                view.change(|place| place.move_by(0.0, -STEP), cx);
            }))
            .on_action(cx.listener(|view, _: &MoveDown, _, cx| {
                view.change(|place| place.move_by(0.0, STEP), cx);
            }))
            .on_action(cx.listener(|view, _: &MoveLeft, _, cx| view.sideways(-1.0, cx)))
            .on_action(cx.listener(|view, _: &MoveRight, _, cx| view.sideways(1.0, cx)))
            .on_action(cx.listener(|view, _: &PageUp, _, cx| {
                view.change(|place| place.turn(-1.0), cx);
            }))
            .on_action(cx.listener(|view, _: &PageDown, _, cx| {
                view.change(|place| place.turn(1.0), cx);
            }))
            .on_action(cx.listener(|view, _: &GoToStart, _, cx| {
                view.change(|place| place.move_by(0.0, f64::MIN), cx);
            }))
            .on_action(cx.listener(|view, _: &GoToEnd, _, cx| {
                view.change(|place| place.move_by(0.0, f64::MAX), cx);
            }))
            .on_action(cx.listener(|view, _: &SelectAll, _, cx| view.choose_all(cx)))
            .when(self.is_chosen(), |it| {
                it.on_action(cx.listener(|view, _: &Copy, _, cx| view.copy(cx)))
            })
            .on_mouse_down(MouseButton::Left, cx.listener(Self::press))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::press))
            .on_scroll(cx.listener(|view, event: &ScrollEvent, _, cx| {
                view.scroll(event, cx);
                cx.stop_propagation();
            }))
            .children(labels)
            .child(paper(cx.entity(), sheets, edge))
            .child(div().absolute().inset_0().child(Scrollbar::new(&self.place)))
    }

    /// For a screen reader.
    fn label(&self, sheet: &Sheet) -> impl IntoElement + use<> {
        let [left, top, width, height] = sheet.area.map(|side| px(side as f32));
        let of = self.pages.len();
        let name = format!("Page {} of {of}", sheet.number + 1);
        let said = sheet.why.clone().or_else(|| sheet.said.clone());
        div()
            .id(("page", sheet.number))
            .role(Role::Article)
            .aria_label(name)
            .aria_position_in_set(sheet.number + 1)
            .aria_size_of_set(of)
            .when_some(said, |page, said| page.aria_value(said))
            .absolute()
            .left(left)
            .top(top)
            .w(width)
            .h(height)
    }
}

/// Paints the pages, says how large the view is, and hears of the pointer
/// wherever it goes while a button is held.
fn paper(view: Entity<PagesView>, sheets: Vec<Sheet>, edge: Hsla) -> impl IntoElement {
    let own = view.clone();
    canvas(
        move |bounds, _, cx| {
            own.update(cx, |view, cx| {
                let size = [bounds.size.width.into(), bounds.size.height.into()];
                let mut shared = view.place.0.borrow_mut();
                let before = shared.0.scale();
                shared.1 = bounds;
                if shared.0.set_view(size) {
                    if shared.0.scale() != before {
                        view.sized = Some(Instant::now());
                    }
                    cx.notify();
                }
            });
        },
        move |bounds, (), window, cx| {
            for sheet in &sheets {
                sheet.paint(bounds, edge, window, cx);
            }
            let own = view.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase == DispatchPhase::Bubble {
                    own.update(cx, |view, cx| view.drag(event, cx));
                }
            });
            let own = view.clone();
            window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Bubble && event.button == MouseButton::Left {
                    own.update(cx, |view, cx| {
                        if view.held.is_some() {
                            view.release(cx);
                        }
                    });
                }
            });
            window.on_mouse_event(move |event: &PinchEvent, phase, _, cx| {
                if phase == DispatchPhase::Bubble && bounds.contains(&event.position) {
                    let factor = (1.0 + f64::from(event.delta)).clamp(0.5, 2.0);
                    view.update(cx, |view, cx| view.zoom_at(factor, event.position, cx));
                    cx.stop_propagation();
                }
            });
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}

impl PagesView {
    /// The window has it no more: its fields are closed, and what was drawn is
    /// another's to show.
    pub fn leave_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_find(window, cx);
        (self.held, self.menu) = (None, None);
        let gone: Vec<_> = self.pictures.gone.drain(..).collect();
        for image in gone.iter().chain(self.pictures.all()) {
            let _ = window.drop_image(image.clone());
        }
    }
}

impl Render for PagesView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.factor = window.scale_factor();
        self.plan(cx);
        for image in self.pictures.gone.drain(..) {
            let _ = window.drop_image(image);
        }
        let look = self.look;
        if let Some(number) = &self.number {
            number.update(cx, |field, _| field.set_editor_style(field_style(&look)));
        }
        let find = self.find.take();
        let bar = find.as_ref().map(|find| self.find_bar(find, cx).into_any_element());
        self.find = find;
        div()
            .key_context(keys::DOCUMENT)
            .size_full()
            .flex()
            .flex_col()
            .on_action(cx.listener(|view, _: &crate::keys::Find, window, cx| {
                view.find(window, cx);
            }))
            .on_action(cx.listener(|view, _: &FindNext, window, cx| view.step(true, window, cx)))
            .on_action(
                cx.listener(|view, _: &FindPrevious, window, cx| view.step(false, window, cx)),
            )
            .on_action(cx.listener(|view, _: &GoToPage, window, cx| view.ask_number(window, cx)))
            .on_action(cx.listener(|view, _: &Leave, window, cx| {
                let is_done = view.menu.take().is_some() || view.close_find(window, cx);
                if !is_done {
                    view.chosen = None;
                }
                cx.notify();
            }))
            .child(self.tools(cx))
            .children(bar)
            .child(self.body(cx))
            .children(self.said.clone().map(|words| note(&look, "said", words, true).border_t_1()))
            .child(line(&look, self.words()))
            .children(self.menu.map(|at| self.menu(at, cx)))
    }
}
