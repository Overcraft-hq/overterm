//! A connection's history in its console's place (Swift's `HistoryPopover`):
//! searched; each statement with when it ran, its rows or its error, and who
//! ran it — you, or which agent; one into the console, or kept as a saved
//! query. Its passwords were masked as it was kept.

use gpui::{
    AppContext as _, Context, Entity, EventEmitter, Render, Subscription, Window, div, prelude::*,
    px,
};
use overterm_database::connection::Connection;
use overterm_database::history::{self, PER_CONNECTION, Who, words};
use overterm_field::{Field, FieldEvent, here};
use overterm_window::{ChromeTheme, push};

use crate::hub::Databases;

/// What the history asks of its console.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HistoryEvent {
    /// Into the console at the caret, not run.
    Insert(String),
    /// Kept as a saved query: its name asked first.
    SaveAs(String),
}

pub struct HistoryView {
    hub: Entity<Databases>,
    connection: Connection,
    pub search: Entity<Field>,
    pub who: Who,
    theme: ChromeTheme,
    _hears: Vec<Subscription>,
}

impl EventEmitter<HistoryEvent> for HistoryView {}

/// A field's copy and paste, through the clipboard.
pub(crate) fn clipboard(field: &Entity<Field>, event: &FieldEvent, cx: &mut gpui::App) {
    match event {
        FieldEvent::Copied(text) => {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.clone()));
        }
        FieldEvent::Pasted => {
            if let Some(text) = cx.read_from_clipboard().and_then(|it| it.text()) {
                field.update(cx, |it, cx| it.insert(&text, cx));
            }
        }
        _ => {}
    }
}

/// A statement's first lines, as a row shows it.
fn first_lines(text: &str, most: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let mut shown = lines.iter().take(most).copied().collect::<Vec<_>>().join("\n");
    if lines.len() > most {
        shown.push('…');
    }
    shown
}

impl HistoryView {
    pub fn new(
        hub: Entity<Databases>,
        connection: Connection,
        theme: ChromeTheme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| Field::new("Search statements, errors, agents", cx));
        let hears = vec![
            cx.observe(&hub, |_, _, cx| cx.notify()),
            here::subscribe(&search, window, cx, |_, field, event: &FieldEvent, _, cx| {
                clipboard(field, event, cx);
                cx.notify();
            }),
        ];
        Self { hub, connection, search, who: Who::All, theme, _hears: hears }
    }

    /// What it lists now: the connection's, matching the search and who.
    pub fn items(&self, cx: &gpui::App) -> Vec<history::HistoryItem> {
        let search = self.search.read(cx).text().to_owned();
        let kept = &self.hub.read(cx).kept;
        history::matching(&kept.history, &self.connection.id, &search, self.who)
            .into_iter()
            .cloned()
            .collect()
    }

    pub fn connection_name(&self) -> &str {
        &self.connection.name
    }

    pub fn set_who(&mut self, who: Who, cx: &mut Context<Self>) {
        self.who = who;
        cx.notify();
    }

    pub fn apply(&mut self, theme: &ChromeTheme, cx: &mut Context<Self>) {
        self.theme = *theme;
        cx.notify();
    }
}

impl Render for HistoryView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let items = self.items(cx);
        let search = self.search.read(cx).text().trim().to_owned();
        let agents = {
            let kept = &self.hub.read(cx).kept;
            words::agent_summary(history::matching(
                &kept.history,
                &self.connection.id,
                "",
                Who::Agents,
            ))
        };
        let header = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .flex_1()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(format!("History — {}", self.connection.name)),
            )
            .child(div().text_color(theme.text3).child(words::count(items.len())));
        let whose = div().flex().gap(px(4.0)).children(Who::ALL.into_iter().map(|who| {
            push(who.title(), who == self.who, &theme)
                .debug_selector(move || format!("history {}", who.title()))
                .on_click(cx.listener(move |this, _, _, cx| this.set_who(who, cx)))
        }));
        let bar = div().flex().items_center().gap(px(8.0)).child(whose).child(
            div()
                .flex_1()
                .px(px(6.0))
                .py(px(3.0))
                .rounded(px(4.0))
                .border_1()
                .border_color(theme.border)
                .child(self.search.clone()),
        );
        let now = history::now();
        let rows = items.into_iter().enumerate().map(|(at, item)| {
            let (insert, save, copy) = (item.sql.clone(), item.sql.clone(), item.sql.clone());
            let outcome = words::outcome(&item);
            let failed = item.error.is_some();
            div()
                .id(("history row", at))
                .debug_selector(move || format!("history row {at}"))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .px(px(6.0))
                .py(px(4.0))
                .rounded(px(5.0))
                .hover(|it| it.bg(theme.row_hovered))
                .cursor_pointer()
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.emit(HistoryEvent::Insert(insert.clone()));
                }))
                .child(div().child(first_lines(&item.sql, 3)))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .text_color(theme.text3)
                        .child(words::when(item.date, now))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .when(failed, |it| it.text_color(theme.orange_text))
                                .child(outcome),
                        )
                        .child(words::who(&item).to_owned())
                        .child(
                            push("Save as Query…", false, &theme)
                                .debug_selector(move || format!("history save {at}"))
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    cx.stop_propagation();
                                    cx.emit(HistoryEvent::SaveAs(save.clone()));
                                })),
                        )
                        .child(push("Copy", false, &theme).on_click(cx.listener(
                            move |_, _, _, cx| {
                                cx.stop_propagation();
                                cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                    copy.clone(),
                                ));
                            },
                        ))),
                )
        });
        let list = div()
            .id("history")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .children(rows);
        let empty = self.items(cx).is_empty().then(|| {
            let said = if search.is_empty() {
                "Nothing run on this connection yet.".to_owned()
            } else {
                format!("Nothing matches “{search}”.")
            };
            div().py(px(20.0)).text_color(theme.text3).child(said)
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .p(px(12.0))
            .child(header)
            .child(bar)
            .children(agents.map(|it| div().text_color(theme.text3).child(it)))
            .children(empty)
            .child(list)
            .child(div().text_color(theme.text3).child(format!(
                "Click one to put it in the console. The last {PER_CONNECTION} are kept for each connection."
            )))
    }
}
