//! A result's rows under its columns (Swift's `ResultGrid`): the list draws
//! only the rows in sight, so a hundred thousand scroll as ten do. A header
//! sorts the fetched rows here, never asking the database again; what is
//! chosen is copied as tab-separated text, or as any of the export's formats.
//!
//! - The search shows only the fetched rows holding every word; the database
//!   isn't asked.
//! - A result that is one table's (`TableBrowse`) is filtered and sorted on
//!   the server: its statement written again and run in its place.
//! - The record shows the chosen row's values one under another, JSON laid out.

use gpui::{
    AppContext as _, ClipboardItem, Context, Entity, FocusHandle, KeyDownEvent, Pixels, Point,
    Render, SharedString, Subscription, Window, div, prelude::*, px,
};
use overterm_database::browse::{Direction, TableBrowse};
use overterm_database::dialect::CellValue;
use overterm_database::editing::{EditableResult, PendingEdits};
use overterm_database::export::{self, Format};
use overterm_database::inspection;
use overterm_database::result::QueryResult;
use overterm_field::{Field, FieldEvent};
use overterm_resource_list::{self as resource_list, Cell, Column, Listing, Lists, Look};
use overterm_window::{ChromeTheme, Entry, MenuItem, Workspace};

/// What the person asked of the rows that the console does.
pub enum GridEvent {
    /// The row's values, to edit.
    EditRow(usize),
    Save,
    /// The statement written again — filtered or sorted —, to run in its place.
    Rewrite(String),
}

impl gpui::EventEmitter<GridEvent> for Grid {}

pub struct Grid {
    pub result: QueryResult,
    /// The statement it is the answer of.
    pub statement: String,
    /// Whether its rows can be edited: `None` while that is found out, else
    /// the result's table, key and columns, or why not.
    pub editable: Option<Result<EditableResult, String>>,
    /// What was changed and isn't saved: by the rows' places in the result.
    pub edits: PendingEdits,
    /// The rows in the order shown, as places in the result's.
    pub order: Vec<usize>,
    pub listing: Listing<usize, usize>,
    pub theme: ChromeTheme,
    pub focus: FocusHandle,
    window: gpui::WeakEntity<Workspace>,
    /// What the last copy said.
    pub said: Option<String>,
    /// What a copy holding a column named like a secret is marked by.
    pub platform: Option<overterm_platform::Platform>,
    /// The rows a run of it fetched at most; `None`: the settings' limit.
    pub limit: Option<usize>,
    /// The rows' order sorted, before the search.
    sorted_order: Vec<usize>,
    /// Words the fetched rows are searched for.
    pub search: Entity<Field>,
    /// The statement as one table's rows, filtered and sorted on the server.
    pub browse: Option<TableBrowse>,
    /// The WHERE typed in the bar.
    pub filter: Entity<Field>,
    /// The column a header click sorted on the server by.
    pub header_sort: Option<String>,
    /// The record beside the rows.
    pub shows_record: bool,
    _fields: Vec<Subscription>,
}

/// Each column a little wider than its title, as wide as its longest value
/// among the first rows, within bounds.
fn columns(result: &QueryResult) -> Vec<Column<usize>> {
    result
        .columns
        .iter()
        .enumerate()
        .map(|(at, name)| {
            let longest = result
                .rows
                .iter()
                .take(200)
                .filter_map(|row| row.get(at).and_then(Option::as_ref))
                .map(|it| it.chars().count().min(60))
                .max()
                .unwrap_or(4)
                .max(name.chars().count());
            let width = (longest as f32 * 7.2 + 24.0).clamp(70.0, 420.0);
            let mut column = Column::new(at, name.clone(), width);
            if result.types.get(at).is_some_and(|it| export::is_numeric(it)) {
                column = column.number();
            }
            column
        })
        .collect()
}

impl Grid {
    pub fn new(
        result: QueryResult,
        window: gpui::WeakEntity<Workspace>,
        theme: ChromeTheme,
        cx: &mut Context<Self>,
    ) -> Self {
        let order: Vec<usize> = (0..result.rows.len()).collect();
        let listing = Listing::new(columns(&result));
        let search = cx.new(|cx| Field::new("Search fetched rows", cx));
        let filter = cx.new(|cx| Field::new("WHERE …, ↩ runs it", cx));
        let fields = vec![
            cx.subscribe(&search, |this: &mut Self, field, event: &FieldEvent, cx| match event {
                FieldEvent::Changed => this.searched(cx),
                said => crate::history::clipboard(&field, said, cx),
            }),
            cx.subscribe(&filter, |this: &mut Self, field, event: &FieldEvent, cx| match event {
                FieldEvent::Entered(_) => this.filter_typed(cx),
                FieldEvent::Changed | FieldEvent::Escaped => {}
                said => crate::history::clipboard(&field, said, cx),
            }),
        ];
        Self {
            result,
            statement: String::new(),
            platform: None,
            editable: None,
            edits: PendingEdits::default(),
            order: order.clone(),
            listing,
            theme,
            focus: cx.focus_handle(),
            window,
            said: None,
            limit: None,
            sorted_order: order,
            search,
            browse: None,
            filter,
            header_sort: None,
            shows_record: false,
            _fields: fields,
        }
    }

    /// Read as one table's rows where `dialect` writes SQL: the bar offered,
    /// with the statement's own WHERE in it.
    pub fn browse_as(
        &mut self,
        dialect: Option<overterm_database::dialect::Dialect>,
        cx: &mut Context<Self>,
    ) {
        self.browse = dialect.and_then(|it| TableBrowse::parse(&self.statement, it));
        let filter = self.browse.as_ref().map(|it| it.filter.clone()).unwrap_or_default();
        self.filter.update(cx, |it, cx| it.set_text(&filter, cx));
    }

    /// The search applied to the sorted rows; the choice let go.
    pub fn searched(&mut self, cx: &mut Context<Self>) {
        let text = self.search.read(cx).text().to_owned();
        let kept: std::collections::HashSet<usize> =
            inspection::matching(&self.result.rows, &text, None).into_iter().collect();
        self.order = self.sorted_order.iter().copied().filter(|it| kept.contains(it)).collect();
        self.listing.chosen.clear();
        cx.notify();
    }

    /// ↩ in the bar: the expression as the statement's WHERE.
    pub fn filter_typed(&mut self, cx: &mut Context<Self>) {
        let Some(browse) = &self.browse else { return };
        let expression = self.filter.read(cx).text().to_owned();
        match browse.filtered(&expression) {
            Ok(new) if new.statement == browse.statement => {}
            Ok(new) => cx.emit(GridEvent::Rewrite(new.statement)),
            Err(refusal) => {
                self.said = Some(refusal.message());
                cx.notify();
            }
        }
    }

    /// The chosen rows' words: how many, nothing more without a column.
    pub fn selection(&self) -> Option<String> {
        let rows: Vec<Vec<Option<String>>> = resource_list::chosen_names(self)
            .into_iter()
            .filter_map(|at| self.row(at).cloned())
            .collect();
        inspection::summary(&self.result.columns, &rows, None)
    }

    /// The chosen row's values, for the record.
    pub fn record(&self) -> Option<Vec<(String, Option<String>)>> {
        let at = *self.listing.chosen.lead()?;
        let row = self.row(at)?;
        Some(
            self.result
                .columns
                .iter()
                .enumerate()
                .map(|(column, name)| (name.clone(), row.get(column).cloned().flatten()))
                .collect(),
        )
    }

    pub fn toggle_record(&mut self, cx: &mut Context<Self>) {
        self.shows_record = !self.shows_record;
        cx.notify();
    }

    /// The values of a row as shown.
    fn row(&self, at: usize) -> Option<&Vec<Option<String>>> {
        self.result.rows.get(*self.order.get(at)?)
    }

    /// The row's place in the result, of its place as shown.
    pub fn place_in_result(&self, at: usize) -> Option<usize> {
        self.order.get(at).copied()
    }

    /// Why its rows can't be edited, where they can't.
    pub fn refusal(&self) -> Option<String> {
        match &self.editable {
            None => Some("Looking for its table's key…".into()),
            Some(Err(why)) => Some(why.clone()),
            Some(Ok(_)) => None,
        }
    }

    /// The chosen rows (as shown) marked to be deleted at the next Save.
    pub fn delete_chosen(&mut self, cx: &mut Context<Self>) {
        if self.refusal().is_some() {
            self.said = self.refusal();
            return cx.notify();
        }
        let rows: Vec<usize> = resource_list::chosen_names(self)
            .into_iter()
            .filter_map(|at| self.place_in_result(at))
            .collect();
        self.edits.delete(&rows);
        cx.notify();
    }

    /// A cell's value set, for the next Save.
    pub fn set(&mut self, row: usize, column: usize, value: CellValue, cx: &mut Context<Self>) {
        let Some(Ok(editable)) = &self.editable else { return };
        if !editable.is_updatable(column) {
            return;
        }
        let original = self.result.rows.get(row).and_then(|it| it.get(column)).cloned().flatten();
        self.edits.set(row, column, value, original.as_deref());
        cx.notify();
    }

    pub fn discard(&mut self, cx: &mut Context<Self>) {
        self.edits.discard();
        cx.notify();
    }

    /// The chosen rows in the order shown, all of them where none is.
    fn chosen_rows(&self) -> Vec<Vec<Option<String>>> {
        let chosen = resource_list::chosen_names(self);
        let places: Vec<usize> =
            if chosen.is_empty() { (0..self.order.len()).collect() } else { chosen };
        places.into_iter().filter_map(|at| self.row(at).cloned()).collect()
    }

    /// The chosen rows (all, where none is) as `format`, the header first.
    pub fn text(&self, format: Format) -> String {
        let rows = self.chosen_rows();
        export::text(format, &self.result.columns, &rows, "table_name", true, None)
    }

    pub fn copy(&mut self, format: Format, cx: &mut Context<Self>) {
        let count = self.chosen_rows().len();
        let text = self.text(format);
        // A column named like a password: copied as one of Overterm's secrets,
        // never kept by a clipboard history (Swift's `ResultGrid`).
        let secret =
            self.result.columns.iter().any(|it| overterm_masking::names::is_secret_column(it));
        if !(secret && crate::copying::copy_secret(self.platform.as_ref(), &text)) {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
        let rows = if count == 1 { "row" } else { "rows" };
        self.said = Some(format!("Copied {count} {rows} as {}.", format.title()));
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // The bar's fields have their own keys.
        let typing = [&self.search, &self.filter]
            .into_iter()
            .any(|it| gpui::Focusable::focus_handle(it.read(cx), cx).is_focused(window));
        if typing {
            return;
        }
        let keys = &event.keystroke;
        if keys.key == "c" && keys.modifiers.secondary(cx) && !keys.modifiers.shift {
            self.copy(Format::Tsv, cx);
            return cx.stop_propagation();
        }
        if keys.key == "s" && keys.modifiers.secondary(cx) {
            cx.emit(GridEvent::Save);
            return cx.stop_propagation();
        }
        if matches!(keys.key.as_str(), "backspace" | "delete") && !keys.modifiers.modified() {
            self.delete_chosen(cx);
            return cx.stop_propagation();
        }
        if resource_list::key(self, event, window, cx) {
            cx.stop_propagation();
        }
    }
}

impl Grid {
    fn opened_at(&mut self, at: usize, cx: &mut Context<Self>) {
        if let Some(place) = self.place_in_result(at) {
            cx.emit(GridEvent::EditRow(place));
        }
    }
}

impl Lists for Grid {
    type Name = usize;
    type Column = usize;

    fn listing(&self) -> &Listing<usize, usize> {
        &self.listing
    }

    fn listing_mut(&mut self) -> &mut Listing<usize, usize> {
        &mut self.listing
    }

    fn theme(&self) -> &ChromeTheme {
        &self.theme
    }

    fn focus(&self) -> &FocusHandle {
        &self.focus
    }

    fn count(&self) -> usize {
        self.order.len()
    }

    fn name(&self, at: usize) -> Option<usize> {
        (at < self.order.len()).then_some(at)
    }

    fn place(&self, name: &usize) -> Option<usize> {
        (*name < self.order.len()).then_some(*name)
    }

    fn look(&self, at: usize, _: &Context<Self>) -> Look {
        let spoken = self.row(at).map(|row| {
            let cells = row.iter().map(|it| it.as_deref().unwrap_or("NULL"));
            cells.collect::<Vec<_>>().join(", ")
        });
        let deleted = self.place_in_result(at).is_some_and(|it| self.edits.deleted().contains(&it));
        Look {
            spoken: SharedString::from(spoken.unwrap_or_default()),
            is_dim: deleted,
            ..Look::default()
        }
    }

    fn cell(&self, at: usize, column: &usize, _: &Context<Self>) -> Cell {
        let place = self.place_in_result(at).unwrap_or(usize::MAX);
        match self.edits.value(place, *column) {
            Some(CellValue::Text(text)) => {
                return Cell::words(text.clone()).color(self.theme.accent);
            }
            Some(CellValue::Null) => return Cell::words("NULL").color(self.theme.accent),
            Some(CellValue::Absent) => return Cell::words("—").color(self.theme.accent),
            None => {}
        }
        match self.row(at).and_then(|row| row.get(*column)) {
            Some(Some(value)) => {
                // One line of it: a break would make the row higher than the others.
                let line: String =
                    value.chars().take(400).map(|c| if c == '\n' { ' ' } else { c }).collect();
                Cell::words(line)
            }
            Some(None) => Cell::words("NULL").color(self.theme.text3),
            None => Cell::words(""),
        }
    }

    fn sorted(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        // One table's rows: sorted by the server, the statement written again.
        if let Some(browse) = &self.browse {
            let (column, direction) = match &self.listing.sort {
                Some(sort) => {
                    let name = self.result.columns.get(sort.column).cloned().unwrap_or_default();
                    let direction = if sort.is_descending {
                        Direction::Descending
                    } else {
                        Direction::Ascending
                    };
                    (name, direction)
                }
                None => match &self.header_sort {
                    Some(name) => (name.clone(), Direction::None),
                    None => return,
                },
            };
            match browse.sorted(&column, direction, self.header_sort.as_deref()) {
                Ok(new) => cx.emit(GridEvent::Rewrite(new.statement)),
                Err(refusal) => self.said = Some(refusal.message()),
            }
            return cx.notify();
        }
        self.sorted_order = match &self.listing.sort {
            Some(sort) => {
                export::sorted_indexes(&self.result.rows, sort.column, !sort.is_descending)
            }
            None => (0..self.result.rows.len()).collect(),
        };
        self.searched(cx);
    }

    fn opened(&mut self, at: usize, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(place) = self.place_in_result(at) {
            cx.emit(GridEvent::EditRow(place));
        }
    }

    fn menu(&self, chosen: &[usize], cx: &Context<Self>) -> Vec<Entry> {
        let grid = cx.weak_entity();
        let mut entries = Vec::new();
        if let [one] = chosen {
            let (grid, at) = (grid.clone(), *one);
            let edit = MenuItem::new("Edit Row…", move |_, cx| {
                let _ = grid.update(cx, |it, cx| it.opened_at(at, cx));
            });
            let edit = edit.refused(self.refusal().map(SharedString::from));
            entries.push(Entry::Item(edit));
        }
        let deletes = grid.clone();
        let delete = MenuItem::new("Delete Rows", move |_, cx| {
            let _ = deletes.update(cx, |it, cx| it.delete_chosen(cx));
        });
        let delete = delete.refused(self.refusal().map(SharedString::from));
        entries.push(Entry::Item(delete));
        entries.push(Entry::Line);
        entries.extend(Format::ALL.into_iter().map(|format| {
            let grid = grid.clone();
            Entry::Item(MenuItem::new(format!("Copy as {}", format.title()), move |_, cx| {
                let _ = grid.update(cx, |it, cx| it.copy(format, cx));
            }))
        }));
        entries
    }

    fn open_menu(
        &mut self,
        entries: Vec<Entry>,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let _ = self.window.update(cx, |it, cx| it.open_menu(entries, at, window, cx));
    }
}

impl Render for Grid {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let empty = div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .text_color(theme.text3)
            .child("No rows")
            .into_any_element();
        let list = resource_list::list(self, "result", Some(empty), window, cx);
        let field_box = |field: Entity<Field>, width: f32| {
            div()
                .w(px(width))
                .px(px(6.0))
                .py(px(2.0))
                .rounded(px(4.0))
                .border_1()
                .border_color(theme.border)
                .child(field)
        };
        let filter = self.browse.as_ref().map(|_| {
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(div().text_color(theme.text3).child("WHERE"))
                .child(field_box(self.filter.clone(), 260.0))
        });
        let record_words = if self.shows_record { "Rows" } else { "Record" };
        let bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.0))
            .px(px(10.0))
            .py(px(4.0))
            .children(filter)
            .children(self.selection().map(|it| div().text_color(theme.text2).child(it)))
            .child(div().flex_1())
            .child(field_box(self.search.clone(), 160.0))
            .child(
                overterm_window::push(record_words, false, &theme)
                    .debug_selector(|| "record".into())
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_record(cx))),
            );
        let record = self.shows_record.then(|| {
            let lines = match self.record() {
                None => vec![div().text_color(theme.text3).child("Choose a row.")],
                Some(values) => values
                    .into_iter()
                    .map(|(name, value)| {
                        let (words, dim) = match value {
                            Some(value) => (inspection::pretty(&value), false),
                            None => ("NULL".to_owned(), true),
                        };
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(1.0))
                            .child(div().text_color(theme.text3).child(name))
                            .child(div().when(dim, |it| it.text_color(theme.text3)).child(words))
                    })
                    .collect(),
            };
            div()
                .id("record")
                .w(px(300.0))
                .flex_none()
                .h_full()
                .overflow_y_scroll()
                .border_l_1()
                .border_color(theme.border)
                .p(px(8.0))
                .flex()
                .flex_col()
                .gap(px(6.0))
                .children(lines)
        });
        div()
            .id("result grid")
            .track_focus(&self.focus)
            .key_context("DatabaseResult")
            .on_key_down(cx.listener(Self::key))
            .size_full()
            .flex()
            .flex_col()
            .child(bar)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(div().flex_1().min_w_0().child(list))
                    .children(record),
            )
    }
}

/// What the status line says of a result.
pub fn words(result: &QueryResult) -> String {
    let took = result.duration.as_millis();
    if !result.has_rows() {
        let said = match (result.affected, &result.message) {
            (Some(count), _) => {
                format!("{count} row{} changed", if count == 1 { "" } else { "s" })
            }
            (None, Some(message)) => message.clone(),
            (None, None) => "Done".into(),
        };
        return format!("{said} · {took} ms");
    }
    let count = result.rows.len();
    let more = if result.truncated { ", more not fetched" } else { "" };
    let rows = if count == 1 { "row" } else { "rows" };
    format!("{count} {rows}{more} · {took} ms")
}
