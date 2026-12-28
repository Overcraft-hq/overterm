//! A result's rows under its columns (Swift's `ResultGrid`): the list draws
//! only the rows in sight, so a hundred thousand scroll as ten do. A header
//! sorts the fetched rows here, never asking the database again; what is
//! chosen is copied as tab-separated text, or as any of the export's formats.

use gpui::{
    ClipboardItem, Context, FocusHandle, KeyDownEvent, Pixels, Point, Render, SharedString, Window,
    div, prelude::*,
};
use overterm_database::dialect::CellValue;
use overterm_database::editing::{EditableResult, PendingEdits};
use overterm_database::export::{self, Format};
use overterm_database::result::QueryResult;
use overterm_resource_list::{self as resource_list, Cell, Column, Listing, Lists, Look};
use overterm_window::{ChromeTheme, Entry, MenuItem, Workspace};

/// What the person asked of the rows that the console does.
pub enum GridEvent {
    /// The row's values, to edit.
    EditRow(usize),
    Save,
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
        let order = (0..result.rows.len()).collect();
        let listing = Listing::new(columns(&result));
        Self {
            result,
            statement: String::new(),
            editable: None,
            edits: PendingEdits::default(),
            order,
            listing,
            theme,
            focus: cx.focus_handle(),
            window,
            said: None,
        }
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
        cx.write_to_clipboard(ClipboardItem::new_string(self.text(format)));
        let rows = if count == 1 { "row" } else { "rows" };
        self.said = Some(format!("Copied {count} {rows} as {}.", format.title()));
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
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
        self.order = match &self.listing.sort {
            Some(sort) => {
                export::sorted_indexes(&self.result.rows, sort.column, !sort.is_descending)
            }
            None => (0..self.result.rows.len()).collect(),
        };
        self.listing.chosen.clear();
        cx.notify();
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
        div()
            .id("result grid")
            .track_focus(&self.focus)
            .key_context("DatabaseResult")
            .on_key_down(cx.listener(Self::key))
            .size_full()
            .child(list)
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
