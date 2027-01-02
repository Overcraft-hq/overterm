//! A table in its pane: the columns' names, the rows, and what is known of
//! them. Only what is on the screen is drawn, and only what is near it read.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    AnyElement, Bounds, ClickEvent, ClipboardItem, Context, CursorStyle, DispatchPhase, Entity,
    FocusHandle, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Role,
    ScrollEvent, SharedString, Stateful, Task, Window, anchored, canvas, deferred, div, font,
    point, prelude::*, px, size,
};
use gpui_base::{Scrollbar, ScrollbarHandle};
use overterm_field::edit::words;
use overterm_model3d::grouped;
use overterm_reader::{Cancel, plain};
use overterm_table::{Error, Format, Limits, Row, State, Table, Written};

use super::Opened;
use super::chosen::Chosen;
use super::columns::{Columns, FITTED, SIZE, USUAL, fitting, is_cut};
use super::pages::Pages;
use super::place::{Place, ROW};
use crate::keys::{self, *};
use crate::look::{HEADING, Look, empty, hint, line, menu, menu_item, note};

/// How often a table that is still being gone through says how far.
const TICK: Duration = Duration::from_millis(100);

/// The height of the names.
const HEAD: Pixels = px(26.);

/// Rows that a column is fitted to when it is asked for.
const FITTING: u64 = 5000;

/// Letters of a cell that are drawn: no column is wider.
const LETTERS: usize = 600;

/// Where it is, for the view and its scroll bars.
#[derive(Clone, Default)]
struct Shared(Rc<RefCell<(Place, Bounds<Pixels>)>>);

impl ScrollbarHandle for Shared {
    fn viewport_bounds(&self) -> Bounds<Pixels> {
        self.0.borrow().1
    }

    fn offset(&self) -> Point<Pixels> {
        let (_, [x, y]) = self.0.borrow().0.bar();
        point(px(x), px(y))
    }

    fn set_offset(&self, offset: Point<Pixels>) {
        self.0.borrow_mut().0.set_bar([offset.x.into(), offset.y.into()]);
    }

    fn content_size(&self) -> gpui::Size<Pixels> {
        let ([width, height], _) = self.0.borrow().0.bar();
        size(px(width), px(height))
    }
}

/// The rows by a column.
struct Order {
    column: usize,
    is_descending: bool,
    /// None while they are being sorted.
    rows: Option<Arc<Vec<u32>>>,
    work: Option<Work>,
}

/// Something that goes through the file. Dropped, it stops.
struct Work(Cancel, #[allow(dead_code, reason = "held so that it goes on")] Task<()>);

impl Drop for Work {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

/// What the main button holds.
enum Held {
    Rows,
    /// A column's right side: where it was taken, and how wide it was.
    Side(usize, Pixels, f32),
}

/// What a test looks at.
#[cfg(test)]
#[derive(Debug, Clone)]
pub(crate) struct Seen {
    pub rows: Range<u64>,
    pub cells: Vec<Vec<String>>,
    pub columns: Range<usize>,
    pub widths: Vec<f32>,
    pub chosen: Vec<Range<u64>>,
    pub bounds: Bounds<Pixels>,
    pub has_menu: bool,
    pub line: String,
}

type Act = Box<dyn Fn(&mut TableView, &mut Context<TableView>)>;

enum Menu {
    Rows(Point<Pixels>),
    Column(usize, Point<Pixels>),
}

pub(crate) struct TableView {
    name: SharedString,
    table: Arc<Table>,
    state: State,
    /// As many as there were in what was here before, until it is known how
    /// many there are now: so that the place isn't lost.
    rows: u64,
    titles: Vec<SharedString>,
    columns: Columns,
    bytes: u64,
    place: Shared,
    pages: Pages,
    order: Option<Order>,
    chosen: Chosen,
    /// The column a cell of which was pressed last.
    column: Option<usize>,
    held: Option<Held>,
    menu: Option<Menu>,
    /// What couldn't be done, or read.
    said: Option<String>,
    copying: Option<Work>,
    following: Option<Task<()>>,
    look: Look,
    focus: FocusHandle,
}

impl TableView {
    pub fn new(
        name: SharedString,
        opened: Opened,
        look: Look,
        focus: FocusHandle,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut view = Self {
            name,
            state: opened.table.state(),
            table: opened.table,
            rows: 0,
            titles: Vec::new(),
            columns: Columns::default(),
            bytes: opened.bytes,
            place: Shared::default(),
            pages: Pages::default(),
            order: None,
            chosen: Chosen::default(),
            column: None,
            held: None,
            menu: None,
            said: None,
            copying: None,
            following: None,
            look,
            focus,
        };
        view.set_titles(opened.titles, &opened.first);
        view.follow(cx);
        view
    }

    /// The file was written again, or the text.
    pub fn replace(&mut self, opened: Opened, cx: &mut Context<Self>) {
        let is_alike = self.titles.len() <= opened.titles.len()
            && self.titles.iter().zip(&opened.titles).all(|(a, b)| **a == **b);
        (self.table, self.bytes, self.said) = (opened.table, opened.bytes, None);
        self.state = self.table.state();
        self.pages.forget();
        (self.menu, self.copying) = (None, None);
        if !is_alike {
            (self.titles, self.columns) = (Vec::new(), Columns::default());
            (self.order, self.column, self.rows) = (None, None, 0);
            self.chosen.clear();
        }
        self.set_titles(opened.titles, &opened.first);
        // Sorted again, once all of it was gone through.
        if let Some(order) = &mut self.order {
            (order.rows, order.work) = (None, None);
        }
        self.follow(cx);
        cx.notify();
    }

    fn set_titles(&mut self, titles: Vec<String>, rows: &[Row]) {
        let count = titles.len().max(self.state.columns);
        let widths = (self.titles.len()..count).map(|column| {
            let title = titles.get(column).map_or("", |title| title);
            fitting(title, cells(rows, column), USUAL)
        });
        self.columns.add(widths);
        self.titles = titles.into_iter().map(Into::into).collect();
        self.titles.resize(count, SharedString::default());
    }

    pub fn rows(&self) -> u64 {
        self.state.rows
    }

    pub fn set_look(&mut self, look: Look, cx: &mut Context<Self>) {
        self.look = look;
        cx.notify();
    }

    #[cfg(test)]
    pub(crate) fn seen(&self) -> Seen {
        let place = self.place();
        let columns = self.columns.between(place.left(), place.left() + place.view()[0]);
        let words = |row| {
            let cell = |column| Some(self.pages.row(row)?.cell(column)?.to_owned());
            columns.clone().map(|column| cell(column).unwrap_or_default()).collect()
        };
        Seen {
            rows: place.seen(),
            cells: place.seen().map(words).collect(),
            columns: columns.clone(),
            widths: columns.clone().map(|column| self.columns.width(column)).collect(),
            chosen: self.chosen.ranges().to_vec(),
            bounds: self.place.0.borrow().1,
            has_menu: self.menu.is_some(),
            line: self.said(),
        }
    }

    #[cfg(any(test, feature = "diagnose"))]
    pub fn is_at_rest(&self) -> bool {
        self.state.is_done
            && self.pages.is_whole()
            && self.copying.is_none()
            && self.order.as_ref().is_none_or(|order| order.rows.is_some())
    }

    /// Until all of it was gone through.
    fn follow(&mut self, cx: &mut Context<Self>) {
        self.grown(cx);
        if self.state.is_done {
            self.following = None;
            return;
        }
        self.following = Some(cx.spawn(async move |view, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                let is_done = view.update(cx, |view, cx| {
                    view.grown(cx);
                    view.state.is_done
                });
                if is_done.unwrap_or(true) {
                    return;
                }
            }
        }));
    }

    /// There may be more of it than when it was looked at last.
    fn grown(&mut self, cx: &mut Context<Self>) {
        let state = self.table.state();
        if state.is_latin1 != self.state.is_latin1 {
            self.pages.forget();
        }
        if state.columns > self.titles.len() {
            let titles = match self.table.written() {
                Written::Objects => self.table.titles().unwrap_or_default(),
                Written::Separated(_) => self.titles.iter().map(ToString::to_string).collect(),
            };
            self.state.columns = state.columns;
            self.set_titles(titles, &[]);
        }
        self.rows = if state.is_done { state.rows } else { self.rows.max(state.rows) };
        self.state = state;
        if self.state.is_done {
            self.chosen.hold(self.rows);
            self.sort(cx);
        }
        self.set_place(|place, rows, width| place.set_table(rows, width));
        cx.notify();
    }

    fn set_place(&self, change: impl FnOnce(&mut Place, u64, f32)) {
        change(&mut self.place.0.borrow_mut().0, self.rows, self.columns.total());
    }

    fn place(&self) -> Place {
        self.place.0.borrow().0
    }

    /// Reads what is seen and isn't here.
    fn ask(&mut self, seen: &Range<u64>, cx: &mut Context<Self>) {
        let order = match &self.order {
            None => None,
            Some(Order { rows: Some(rows), .. }) => Some(rows),
            // They come in their order, and until then those from before stay.
            Some(_) if !self.state.is_done => None,
            Some(_) => return,
        };
        for missing in self.pages.missing(seen, self.state.rows) {
            let (table, order) = (Arc::clone(&self.table), order.cloned());
            cx.spawn(async move |view, cx| {
                let rows = missing.rows.clone();
                let read = cx.background_executor().spawn(async move {
                    match order {
                        None => table.rows(rows, Limits::SHOWN),
                        Some(order) => {
                            let places = rows.start as usize..(rows.end as usize).min(order.len());
                            let numbers = order.get(places).unwrap_or_default();
                            table.picked(numbers, Limits::SHOWN)
                        }
                    }
                });
                let read = read.await;
                let _ = view.update(cx, |view, cx| {
                    let rows = read.unwrap_or_else(|error| {
                        view.said = Some(error.to_string());
                        Vec::new()
                    });
                    view.pages.put(&missing, rows, &view.place().seen());
                    cx.notify();
                });
            })
            .detach();
        }
    }

    /// A press on a name: up, down, and as the file has them.
    fn turn_order(&mut self, column: usize, cx: &mut Context<Self>) {
        let next = match &self.order {
            Some(order) if order.column == column && order.is_descending => None,
            Some(order) if order.column == column => Some(true),
            _ => Some(false),
        };
        self.set_order(next.map(|is_descending| (column, is_descending)), cx);
    }

    pub(crate) fn set_order(&mut self, order: Option<(usize, bool)>, cx: &mut Context<Self>) {
        // The rows that were chosen are others by their places.
        self.chosen.clear();
        self.said = None;
        self.order = order.map(|(column, is_descending)| Order {
            column,
            is_descending,
            rows: None,
            work: None,
        });
        if self.order.is_none() {
            self.pages.forget();
        }
        self.sort(cx);
        cx.notify();
    }

    /// If that was asked for, isn't done, and can be.
    fn sort(&mut self, cx: &mut Context<Self>) {
        let Some(order) = &mut self.order else { return };
        if !self.state.is_done || order.rows.is_some() || order.work.is_some() {
            return;
        }
        let (table, column, is_descending) =
            (Arc::clone(&self.table), order.column, order.is_descending);
        let cancel = Cancel::new();
        let own = cancel.clone();
        let sorted = cx
            .background_executor()
            .spawn(async move { table.sorted(column, is_descending, || !own.is_cancelled()) });
        let task = cx.spawn(async move |view, cx| {
            let sorted = sorted.await;
            let _ = view.update(cx, |view, cx| {
                match sorted {
                    Ok(rows) => {
                        if let Some(order) = &mut view.order {
                            order.rows = Some(Arc::new(rows));
                        }
                    }
                    Err(Error::Stopped) => return,
                    Err(error) => {
                        (view.order, view.said) = (None, Some(error.to_string()));
                    }
                }
                view.pages.forget();
                cx.notify();
            });
        });
        order.work = Some(Work(cancel, task));
    }

    fn copy(&mut self, format: Format, has_titles: bool, cx: &mut Context<Self>) {
        if self.chosen.is_empty() {
            return;
        }
        let (table, ranges) = (Arc::clone(&self.table), self.chosen.ranges().to_vec());
        let order = self.order.as_ref().and_then(|order| order.rows.clone());
        let name = self.name.rsplit_once('.').map_or(&*self.name, |(name, _)| name).to_owned();
        self.put_on_clipboard(cx, move || {
            let order = order.as_ref().map(|order| &order[..]);
            table.copied(&ranges, order, format, &name, has_titles).map(Some)
        });
    }

    fn copy_value(&mut self, cx: &mut Context<Self>) {
        let (Some(row), Some(column)) = (self.chosen.lead(), self.column) else { return };
        let Some(row) = self.number(row) else { return };
        let table = Arc::clone(&self.table);
        self.put_on_clipboard(cx, move || table.value(row, column));
    }

    /// The number of the row at a place, in the file.
    fn number(&self, place: u64) -> Option<u64> {
        match self.order.as_ref().and_then(|order| order.rows.as_ref()) {
            Some(order) => order.get(place as usize).map(|number| u64::from(*number)),
            None => Some(place),
        }
    }

    fn put_on_clipboard(
        &mut self,
        cx: &mut Context<Self>,
        make: impl FnOnce() -> Result<Option<String>, Error> + Send + 'static,
    ) {
        self.said = None;
        let made = cx.background_executor().spawn(async move { make() });
        let task = cx.spawn(async move |view, cx| {
            let made = made.await;
            let _ = view.update(cx, |view, cx| {
                match made {
                    Ok(text) => {
                        cx.write_to_clipboard(ClipboardItem::new_string(text.unwrap_or_default()));
                    }
                    Err(error) => view.said = Some(error.to_string()),
                }
                view.copying = None;
                cx.notify();
            });
        });
        self.copying = Some(Work(Cancel::new(), task));
        cx.notify();
    }

    /// As wide as what is in it, or all of them so.
    fn fit(&mut self, column: Option<usize>, cx: &mut Context<Self>) {
        let table = Arc::clone(&self.table);
        let read = cx
            .background_executor()
            .spawn(async move { table.rows(0..FITTING, Limits::SHOWN).unwrap_or_default() });
        cx.spawn(async move |view, cx| {
            let rows = read.await;
            let _ = view.update(cx, |view, cx| {
                let all = column.map_or(0..view.columns.len(), |column| column..column + 1);
                for column in all {
                    let Some(title) = view.titles.get(column) else { break };
                    let width = fitting(title, cells(&rows, column), FITTED);
                    view.columns.set_width(column, width);
                }
                view.set_place(|place, rows, width| place.set_table(rows, width));
                cx.notify();
            });
        })
        .detach();
    }

    /// The keys go to this row; the others stay chosen if it `extends`.
    pub(crate) fn go(&mut self, row: u64, extends: bool, cx: &mut Context<Self>) {
        let Some(last) = self.rows.checked_sub(1) else { return };
        let row = row.min(last);
        match extends {
            true => self.chosen.until(row),
            false => self.chosen.only(row),
        }
        self.set_place(|place, _, _| place.show_row(row));
        cx.notify();
    }

    fn step(&mut self, by: i64, extends: bool, cx: &mut Context<Self>) {
        let row = match self.chosen.lead() {
            Some(row) => row.saturating_add_signed(by),
            // The first press chooses what is seen first.
            None => self.place().row_at(ROW - 1.0).unwrap_or(0),
        };
        self.go(row, extends, cx);
    }

    fn page(&mut self, by: i64, extends: bool, cx: &mut Context<Self>) {
        self.step(self.place().page() as i64 * by, extends, cx);
    }

    fn go_sideways(&mut self, by: isize, cx: &mut Context<Self>) {
        let Some(last) = self.columns.len().checked_sub(1) else { return };
        let column = self.column.map_or(0, |column| column.saturating_add_signed(by)).min(last);
        self.column = Some(column);
        let range = self.columns.range(column);
        self.set_place(|place, _, _| place.show_columns(range));
        cx.notify();
    }

    /// The row and the column under the pointer.
    fn under(&self, at: Point<Pixels>) -> (Option<u64>, Option<usize>) {
        let shared = self.place.0.borrow();
        let (place, bounds) = &*shared;
        let at = at - bounds.origin;
        (place.row_at(at.y.into()), self.columns.at(f32::from(at.x) + place.left()))
    }

    fn press(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        (self.menu, self.said) = (None, None);
        let (Some(row), column) = self.under(event.position) else { return cx.notify() };
        let is_below = self.place().y(row) + ROW < {
            let bounds = self.place.0.borrow().1;
            f32::from(event.position.y - bounds.origin.y)
        };
        let is_main = event.button == MouseButton::Left;
        if is_below {
            if is_main {
                self.chosen.clear();
            }
            return cx.notify();
        }
        self.column = column.or(self.column);
        if !is_main {
            if !self.chosen.contains(row) {
                self.chosen.only(row);
            }
            self.menu = Some(Menu::Rows(event.position));
        } else if event.modifiers.secondary(cx) {
            self.chosen.turn(row);
        } else if event.modifiers.shift {
            self.chosen.until(row);
        } else {
            self.chosen.only(row);
            self.held = Some(Held::Rows);
        }
        cx.notify();
    }

    fn drag(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if event.pressed_button != Some(MouseButton::Left) {
            // It was let go where nobody told us.
            self.held = None;
            return;
        }
        match self.held {
            Some(Held::Rows) => {
                let Some(row) = self.under(event.position).0 else { return };
                if self.chosen.lead() != Some(row) {
                    self.go(row, true, cx);
                }
            }
            Some(Held::Side(column, from, width)) => {
                let width = width + f32::from(event.position.x - from);
                self.columns.set_width(column, width);
                self.set_place(|place, rows, width| place.set_table(rows, width));
                cx.notify();
            }
            None => {}
        }
    }

    fn head(&self, seen: Range<usize>, cx: &mut Context<Self>) -> impl IntoElement {
        let look = self.look;
        let left = self.place().left();
        let names = seen.map(|column| {
            let range = self.columns.range(column);
            div()
                .absolute()
                .top_0()
                .left(px(range.start - left))
                .w(px(range.end - range.start))
                .h_full()
                .child(self.title(column, cx))
                .child(self.side(column, cx))
        });
        div()
            .id("names")
            .role(Role::RowGroup)
            .relative()
            .flex_none()
            .h(HEAD)
            .overflow_hidden()
            .border_b_1()
            .border_color(look.border)
            .bg(look.raised)
            .child(
                div().id("names-row").role(Role::Row).aria_row_index(1).size_full().children(names),
            )
    }

    fn title(&self, column: usize, cx: &mut Context<Self>) -> Stateful<gpui::Div> {
        let look = self.look;
        let title = &self.titles[column];
        let order = self.order.as_ref().filter(|order| order.column == column);
        let arrow = order.map(|order| if order.is_descending { "↓" } else { "↑" });
        // One that has none is called by its place.
        let shown: SharedString = match title.is_empty() {
            true => format!("{}", column + 1).into(),
            false => plain(title, LETTERS).into(),
        };
        let sorted = match order {
            Some(Order { is_descending: true, .. }) => ", sorted, the highest first",
            Some(_) => ", sorted, the lowest first",
            None => "",
        };
        div()
            .id(("name", column))
            .role(Role::ColumnHeader)
            .aria_column_index(column + 1)
            .aria_label(format!("{shown}{sorted}"))
            .aria_description("Sorts the rows by it")
            .tooltip(hint(shown.clone(), look))
            .flex()
            .items_center()
            .gap(px(4.))
            .size_full()
            .px(px(8.))
            .border_r_1()
            .border_color(look.border)
            .text_color(if title.is_empty() { look.dim } else { look.text })
            .hover(move |style| style.bg(look.text.opacity(0.06)))
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_click(cx.listener(move |view, event: &ClickEvent, window, cx| {
                if event.standard_click() {
                    window.focus(&view.focus, cx);
                    view.column = Some(column);
                    view.turn_order(column, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |view, event: &MouseDownEvent, _, cx| {
                    view.menu = Some(Menu::Column(column, event.position));
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .child(div().min_w_0().truncate().font_weight(HEADING).child(shown))
            .children(arrow.map(|arrow| div().flex_none().text_color(look.dim).child(arrow)))
    }

    /// What a column is made wider by.
    fn side(&self, column: usize, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id(("side", column))
            .absolute()
            .top_0()
            .right_0()
            .w(px(6.))
            .h_full()
            .cursor(CursorStyle::ResizeColumn)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |view, event: &MouseDownEvent, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                    if event.click_count == 2 {
                        view.held = None;
                        return view.fit(Some(column), cx);
                    }
                    let width = view.columns.width(column);
                    view.held = Some(Held::Side(column, event.position.x, width));
                    cx.notify();
                }),
            )
            // Not the name's.
            .on_click(|_, _, cx| cx.stop_propagation())
    }

    fn row(&self, row: u64, seen: Range<usize>) -> impl IntoElement {
        let look = &self.look;
        let place = self.place();
        let is_chosen = self.chosen.contains(row);
        let is_lead = self.chosen.lead() == Some(row);
        let there = self.pages.row(row);
        let cells = seen.map(|column| {
            let range = self.columns.range(column);
            let is_current = is_lead && self.column == Some(column);
            self.cell(there, row, column)
                .absolute()
                .top_0()
                .left(px(range.start - place.left()))
                .w(px(range.end - range.start))
                .when(is_current, |cell| cell.border_1().border_color(look.dim).px(px(7.)))
        });
        div()
            .id(("row", row as usize))
            .role(Role::Row)
            // The names are the first.
            .aria_row_index(row as usize + 2)
            .aria_selected(is_chosen)
            .absolute()
            .left_0()
            .top(px(place.y(row)))
            .w(px((self.columns.total() - place.left()).min(place.view()[0])))
            .h(px(ROW))
            .when(row % 2 == 1, |row| row.bg(look.text.opacity(0.03)))
            .when(is_chosen, |row| row.bg(look.selection))
            .children(cells)
    }

    fn cell(&self, row: Option<&Row>, at: u64, column: usize) -> Stateful<gpui::Div> {
        let look = self.look;
        let value = row.and_then(|row| row.cell(column));
        let is_null = row.is_some() && value.is_none() && self.table.written() == Written::Objects;
        // A line break is told from a space.
        let text: SharedString = match value {
            Some(value) if value.contains('\n') => {
                plain(&value.replace("\r\n", "↵").replace('\n', "↵"), LETTERS).into()
            }
            Some(value) => plain(value, LETTERS).into(),
            None if is_null => "null".into(),
            None => SharedString::default(),
        };
        let is_cut = is_cut(&text, self.columns.width(column));
        div()
            .id(("cell", (at as usize).wrapping_mul(overterm_table::COLUMNS) + column))
            .role(Role::Cell)
            .aria_column_index(column + 1)
            .aria_label(text.clone())
            .h_full()
            .px(px(8.))
            .border_r_1()
            .border_color(look.text.opacity(0.07))
            .overflow_hidden()
            .truncate()
            .when(is_null, |cell| cell.text_color(look.dim))
            .when(is_cut, |cell| cell.tooltip(hint(text.clone(), look)))
            .child(text)
    }

    fn body(&mut self, cx: &mut Context<Self>) -> Stateful<gpui::Div> {
        let place = self.place();
        let rows = place.seen();
        self.ask(&rows, cx);
        let [width, _] = place.view();
        let columns = self.columns.between(place.left(), place.left() + width);
        let rows: Vec<AnyElement> =
            rows.map(|row| self.row(row, columns.clone()).into_any_element()).collect();
        let bars = Scrollbar::new(&self.place);
        div()
            .id("rows")
            .role(Role::RowGroup)
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .font(font(overterm_fonts::TEXT))
            .text_size(px(SIZE))
            .line_height(px(ROW))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::press))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::press))
            .on_scroll(cx.listener(|view, event: &ScrollEvent, _, cx| {
                let by = event.delta.pixel_delta(px(ROW * 3.0));
                view.set_place(|place, _, _| place.move_by((-by.x).into(), (-by.y).into()));
                view.menu = None;
                cx.stop_propagation();
                cx.notify();
            }))
            .children(rows)
            .child(laid_out(cx.entity(), self.held.is_some()))
            .child(div().absolute().inset_0().child(bars))
    }

    /// What there is to know of it.
    fn said(&self) -> String {
        let State { rows, columns, .. } = self.state;
        let plural = |count: u64| if count == 1 { "" } else { "s" };
        let count = |count: u64| grouped(count as usize);
        let mut said = format!(
            "{} row{}{}, {} column{} — {}",
            count(rows),
            plural(rows),
            if self.state.is_done { "" } else { " so far" },
            count(columns as u64),
            plural(columns as u64),
            overterm_reader::size(self.bytes),
        );
        let chosen = self.chosen.count();
        let mut add = |words: String| said = format!("{said} — {words}");
        if let (1, Some(row)) = (chosen, self.chosen.lead().and_then(|row| self.number(row))) {
            add(format!("row {}", count(row + 1)));
        } else if chosen > 1 {
            add(format!("{} chosen", count(chosen)));
        }
        if self.copying.is_some() {
            add("copying…".to_owned());
        }
        if self.order.as_ref().is_some_and(|order| order.rows.is_none()) {
            add("sorting…".to_owned());
        }
        match self.state.strange {
            0 => {}
            1 => add("1 line that is no object isn't shown".to_owned()),
            lines => add(format!("{} lines that are no objects aren't shown", count(lines))),
        }
        if self.state.has_more_columns {
            add("further columns aren't shown".to_owned());
        }
        if self.state.is_latin1 {
            add("read as Latin-1".to_owned());
        }
        if let Some(why) = &self.state.failed {
            add(format!("no more could be read: {why}"));
        }
        said
    }

    fn menu(&self, open: &Menu, cx: &mut Context<Self>) -> impl IntoElement {
        let item = |title: &'static str, act: Act| {
            menu_item(&self.look, title).on_click(cx.listener(move |view, _, _, cx| {
                view.menu = None;
                act(view, cx);
                cx.notify();
            }))
        };
        let rule = || div().my(px(4.)).h(px(1.)).bg(self.look.border);
        let (at, menu) = match *open {
            Menu::Rows(at) => {
                let as_format = Format::ALL.map(|format| {
                    item(copy_as(format), Box::new(move |view, cx| view.copy(format, true, cx)))
                });
                let menu = menu(&self.look)
                    .aria_label("Rows")
                    .child(item(
                        words::COPY,
                        Box::new(|view, cx| view.copy(Format::Tabs, false, cx)),
                    ))
                    .child(item("Copy Value", Box::new(Self::copy_value)))
                    .child(rule())
                    .children(as_format);
                (at, menu)
            }
            Menu::Column(column, at) => {
                let order = |order: Option<bool>| -> Act {
                    Box::new(move |view, cx| {
                        view.set_order(order.map(|is_descending| (column, is_descending)), cx);
                    })
                };
                let menu = menu(&self.look)
                    .aria_label("Column")
                    .child(item("Sort Ascending", order(Some(false))))
                    .child(item("Sort Descending", order(Some(true))))
                    .when(self.order.is_some(), |menu| menu.child(item("Don't Sort", order(None))))
                    .child(rule())
                    .child(item(
                        "Fit to Content",
                        Box::new(move |view, cx| view.fit(Some(column), cx)),
                    ))
                    .child(item(
                        "Fit All Columns to Content",
                        Box::new(|view, cx| view.fit(None, cx)),
                    ));
                (at, menu)
            }
        };
        let menu = menu.on_mouse_down_out(cx.listener(|view, _, _, cx| {
            view.menu = None;
            cx.notify();
        }));
        deferred(anchored().position(at).snap_to_window().child(menu))
    }
}

fn copy_as(format: Format) -> &'static str {
    match format {
        Format::Tabs => "Copy with Column Names",
        Format::Commas => "Copy as CSV",
        Format::Json => "Copy as JSON",
        Format::Markdown => "Copy as Markdown Table",
        Format::Insert => "Copy as INSERT Statements",
    }
}

fn cells(rows: &[Row], column: usize) -> impl Iterator<Item = &str> {
    rows.iter().filter_map(move |row| row.cell(column))
}

/// Says where the rows are, and hears of the pointer wherever it goes while a
/// button is held.
fn laid_out(view: Entity<TableView>, is_held: bool) -> impl IntoElement {
    let own = view.clone();
    canvas(
        move |bounds, _, cx| {
            own.update(cx, |view, cx| {
                let size = [bounds.size.width.into(), bounds.size.height.into()];
                let mut shared = view.place.0.borrow_mut();
                shared.1 = bounds;
                if shared.0.set_view(size) {
                    cx.notify();
                }
            });
        },
        move |_, (), window, _| {
            if !is_held {
                return;
            }
            let own = view.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase == DispatchPhase::Bubble {
                    own.update(cx, |view, cx| view.drag(event, cx));
                }
            });
            window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Bubble {
                    view.update(cx, |view, cx| {
                        view.held = None;
                        cx.notify();
                    });
                }
            });
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}

impl Render for TableView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = self.look;
        if self.titles.is_empty() && self.state.is_done {
            let why = self.state.failed.clone();
            let why = why.unwrap_or_else(|| "No rows in this file.".to_owned());
            return empty(&look, why).track_focus(&self.focus).into_any_element();
        }
        let place = self.place();
        let columns = self.columns.between(place.left(), place.left() + place.view()[0]);
        let menu = self.menu.take();
        let table = div()
            .id("table")
            .role(Role::Table)
            .aria_label(self.name.clone())
            .aria_row_count(self.rows as usize + 1)
            .aria_column_count(self.columns.len())
            .key_context(keys::TABLE)
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .text_size(px(SIZE))
            .line_height(px(18.))
            .on_action(cx.listener(|view, _: &MoveUp, _, cx| view.step(-1, false, cx)))
            .on_action(cx.listener(|view, _: &MoveDown, _, cx| view.step(1, false, cx)))
            .on_action(cx.listener(|view, _: &MoveLeft, _, cx| view.go_sideways(-1, cx)))
            .on_action(cx.listener(|view, _: &MoveRight, _, cx| view.go_sideways(1, cx)))
            .on_action(cx.listener(|view, _: &PageUp, _, cx| view.page(-1, false, cx)))
            .on_action(cx.listener(|view, _: &PageDown, _, cx| view.page(1, false, cx)))
            .on_action(cx.listener(|view, _: &GoToStart, _, cx| view.go(0, false, cx)))
            .on_action(cx.listener(|view, _: &GoToEnd, _, cx| view.go(u64::MAX, false, cx)))
            .on_action(cx.listener(|view, _: &ExtendUp, _, cx| view.step(-1, true, cx)))
            .on_action(cx.listener(|view, _: &ExtendDown, _, cx| view.step(1, true, cx)))
            .on_action(cx.listener(|view, _: &ExtendPageUp, _, cx| view.page(-1, true, cx)))
            .on_action(cx.listener(|view, _: &ExtendPageDown, _, cx| view.page(1, true, cx)))
            .on_action(cx.listener(|view, _: &ExtendToStart, _, cx| view.go(0, true, cx)))
            .on_action(cx.listener(|view, _: &ExtendToEnd, _, cx| view.go(u64::MAX, true, cx)))
            .on_action(cx.listener(|view, _: &SelectAll, _, cx| {
                view.chosen.all(view.rows);
                cx.notify();
            }))
            .when(!self.chosen.is_empty(), |it| {
                it.on_action(cx.listener(|view, _: &Copy, _, cx| {
                    view.copy(Format::Tabs, false, cx);
                }))
            })
            .on_action(cx.listener(|view, _: &Leave, _, cx| {
                if view.menu.take().is_none() {
                    view.chosen.clear();
                }
                cx.notify();
            }))
            .child(self.head(columns, cx))
            .child(self.body(cx))
            .children(self.said.clone().map(|words| note(&look, "said", words, true).border_t_1()))
            .child(line(&look, self.said()))
            .children(menu.as_ref().map(|menu| self.menu(menu, cx)));
        self.menu = menu;
        table.into_any_element()
    }
}
