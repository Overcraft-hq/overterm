//! A result's row, its values in fields (Swift's record beside the grid, its
//! cells edited): what is changed goes into the grid's edits, for a Save.
//! Nothing is sent from here.

use gpui::accesskit::Role;
use gpui::{
    App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable, FontWeight,
    KeyDownEvent, Render, Window, div, prelude::*, px,
};
use overterm_database::dialect::CellValue;
use overterm_field::{Field, FieldColors};
use overterm_window::{ChromeTheme, push};

use crate::grid::Grid;

pub enum RowEvent {
    Closed,
}

pub struct RowSheet {
    grid: Entity<Grid>,
    /// The row's place in the result.
    pub row: usize,
    /// A field a column, where it may be written; none where it may not.
    pub fields: Vec<Option<Entity<Field>>>,
    /// Set to NULL by its button.
    pub nulls: Vec<bool>,
    theme: ChromeTheme,
    focus: FocusHandle,
}

impl EventEmitter<RowEvent> for RowSheet {}

impl Focusable for RowSheet {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.fields
            .iter()
            .flatten()
            .next()
            .map_or_else(|| self.focus.clone(), |it| it.focus_handle(cx))
    }
}

impl RowSheet {
    pub fn new(grid: Entity<Grid>, row: usize, theme: ChromeTheme, cx: &mut Context<Self>) -> Self {
        let colors = FieldColors {
            text: theme.text,
            dim: theme.text3,
            selection: theme.accent.opacity(0.35),
        };
        let (values, updatable): (Vec<Option<String>>, Vec<bool>) = {
            let grid = grid.read(cx);
            let values = grid.result.rows.get(row).cloned().unwrap_or_default();
            let values: Vec<Option<String>> = (0..grid.result.columns.len())
                .map(|column| match grid.edits.value(row, column) {
                    Some(CellValue::Text(text)) => Some(text.clone()),
                    Some(_) => None,
                    None => values.get(column).cloned().flatten(),
                })
                .collect();
            let updatable = (0..grid.result.columns.len())
                .map(|column| match &grid.editable {
                    Some(Ok(editable)) => editable.is_updatable(column),
                    _ => false,
                })
                .collect();
            (values, updatable)
        };
        let fields = values
            .iter()
            .zip(&updatable)
            .map(|(value, can)| {
                can.then(|| {
                    cx.new(|cx| {
                        let mut field = Field::new("NULL", cx).stops();
                        field.colors = colors;
                        field.set_text(value.as_deref().unwrap_or_default(), cx);
                        field
                    })
                })
            })
            .collect();
        let nulls = values.iter().map(Option::is_none).collect();
        Self { grid, row, fields, nulls, theme, focus: cx.focus_handle() }
    }

    /// What changed into the grid's edits; a field as it was is left alone.
    pub fn apply(&mut self, cx: &mut Context<Self>) {
        let original: Vec<Option<String>> =
            self.grid.read(cx).result.rows.get(self.row).cloned().unwrap_or_default();
        let mut changes = Vec::new();
        for (column, field) in self.fields.iter().enumerate() {
            let Some(field) = field else { continue };
            let text = field.read(cx).text().to_owned();
            let was = original.get(column).cloned().flatten();
            let value = if self.nulls[column] && text.is_empty() {
                CellValue::Null
            } else {
                CellValue::Text(text.clone())
            };
            let same = match (&value, &was) {
                (CellValue::Null, None) => true,
                (CellValue::Text(now), Some(was)) => now == was,
                _ => false,
            };
            if !same {
                changes.push((column, value));
            }
        }
        let row = self.row;
        self.grid.update(cx, |it, cx| {
            for (column, value) in changes {
                it.set(row, column, value, cx);
            }
        });
        cx.emit(RowEvent::Closed);
    }

    fn null(&mut self, column: usize, cx: &mut Context<Self>) {
        self.nulls[column] = true;
        if let Some(Some(field)) = self.fields.get(column) {
            field.update(cx, |it, cx| it.set_text("", cx));
        }
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "tab" if event.keystroke.modifiers.shift => window.focus_prev(cx),
            "tab" => window.focus_next(cx),
            "escape" => cx.emit(RowEvent::Closed),
            "enter" => self.apply(cx),
            _ => return,
        }
        cx.stop_propagation();
    }
}

impl Render for RowSheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (theme, size) = (self.theme, window.viewport_size());
        let columns = self.grid.read(cx).result.columns.clone();
        let lines = columns.iter().enumerate().map(|(column, name)| {
            let value: gpui::AnyElement = match self.fields.get(column).cloned().flatten() {
                Some(field) => div()
                    .flex()
                    .gap(px(6.0))
                    .child(
                        div()
                            .flex_1()
                            .px(px(8.0))
                            .py(px(3.0))
                            .rounded(px(5.0))
                            .border_1()
                            .border_color(theme.menu_edge)
                            .bg(theme.term)
                            .child(field),
                    )
                    .child(
                        push("NULL", false, &theme)
                            .on_click(cx.listener(move |this, _, _, cx| this.null(column, cx))),
                    )
                    .into_any_element(),
                None => {
                    let grid = self.grid.read(cx);
                    let shown = grid.result.rows.get(self.row).and_then(|it| it.get(column));
                    let shown = shown.cloned().flatten().unwrap_or_else(|| "NULL".into());
                    div().text_color(theme.text3).child(shown).into_any_element()
                }
            };
            div()
                .id(("row line", column))
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(div().w(px(150.0)).flex_none().text_color(theme.text2).child(name.clone()))
                .child(div().flex_1().min_w_0().child(value))
        });
        let cancel = push("Cancel", false, &theme)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(RowEvent::Closed)));
        let apply = push("Change", true, &theme)
            .debug_selector(|| "change the row".into())
            .on_click(cx.listener(|this, _, _, cx| this.apply(cx)));
        div()
            .id("row sheet")
            .role(Role::Dialog)
            .aria_label("Edit Row")
            .tab_group()
            .on_key_down(cx.listener(Self::key))
            .w(px(560.0))
            .max_w(size.width - px(48.0))
            .max_h(size.height - px(64.0))
            .flex()
            .flex_col()
            .gap(px(10.0))
            .p(px(18.0))
            .rounded(px(12.0))
            .bg(theme.menu)
            .border_1()
            .border_color(theme.menu_edge)
            .text_size(px(12.5))
            .text_color(theme.text)
            .child(div().text_size(px(15.0)).font_weight(FontWeight::SEMIBOLD).child("Edit Row"))
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(theme.text3)
                    .child("Nothing is sent until Save; the key's columns aren't changed here."),
            )
            .child(
                div()
                    .id("row fields")
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(lines),
            )
            .child(div().flex().gap(px(8.0)).child(div().flex_1()).child(cancel).child(apply))
    }
}
