//! The page drawn: its head, the tree, what the last thing done said; and its
//! keys.

use gpui::{
    AnyElement, Context, Focusable as _, FontWeight, KeyDownEvent, Window, div, prelude::*, px,
};
use overterm_resource_list::{self as resource_list, filter_box};
use overterm_window::{ChromeTheme, Icon, button, push};

use crate::page::DatabasePage;
use crate::tree::Node;

impl DatabasePage {
    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // What is typed into the filter or a name is the field's: `r` or `d`
        // there refreshed or disconnected the connection chosen.
        let typing = self.filter.focus_handle(cx).is_focused(window)
            || self
                .renaming
                .as_ref()
                .is_some_and(|(_, it, _)| it.focus_handle(cx).is_focused(window));
        let key = event.keystroke.key.as_str();
        if typing && (key.chars().count() == 1 || matches!(key, "backspace" | "delete" | "space")) {
            return;
        }
        let keys = &event.keystroke;
        if !keys.modifiers.modified() || keys.modifiers == gpui::Modifiers::shift() {
            let chosen = self.chosen().cloned();
            let connection =
                chosen.as_ref().and_then(Node::connection).and_then(|id| self.connection(id, cx));
            let done = match (keys.key.as_str(), connection) {
                ("n", _) => {
                    self.edit(None, window, cx);
                    true
                }
                ("u", _) => {
                    self.paste_url(window, cx);
                    true
                }
                ("e", Some(connection)) => {
                    self.edit(Some(connection), window, cx);
                    true
                }
                ("c", Some(connection)) => {
                    self.console_of(&connection, None, window, cx);
                    true
                }
                ("d", Some(connection)) => {
                    self.disconnect(&connection.id, cx);
                    true
                }
                ("r", Some(connection)) => {
                    self.refresh(&connection.id, cx);
                    true
                }
                ("backspace" | "delete", Some(_)) if matches!(chosen, Some(Node::Query(..))) => {
                    if let Some(Node::Query(_, query)) = &chosen {
                        self.ask_delete_query(query, window, cx);
                    }
                    true
                }
                ("backspace" | "delete", Some(connection)) => {
                    self.ask_delete(connection, window, cx);
                    true
                }
                ("/", _) => {
                    window.focus(&self.filter.focus_handle(cx), cx);
                    true
                }
                _ => false,
            };
            if done {
                cx.stop_propagation();
                return;
            }
        }
        if resource_list::key(self, event, window, cx) {
            cx.stop_propagation();
        }
    }

    fn head(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let title = div().font_weight(FontWeight::SEMIBOLD).text_size(px(13.0)).child("Databases");
        let new = button("new connection", Icon::PLUS, px(22.0), "New Connection…", &theme)
            .on_click(cx.listener(|this, _, window, cx| this.edit(None, window, cx)));
        let filter = filter_box(&self.filter, Icon::SEARCH, &theme).w(px(200.0));
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.0))
            .px(px(12.0))
            .py(px(8.0))
            .child(title)
            .child(div().flex_1())
            .child(filter)
            .child(new)
    }

    fn empty(&self, theme: &ChromeTheme, cx: &mut Context<Self>) -> AnyElement {
        let note = self.hub.read(cx).note();
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(8.0))
            .child(div().text_color(theme.text2).child("No connections yet"))
            .children(note.map(|it| div().text_size(px(11.0)).text_color(theme.text3).child(it)))
            .child(
                push("New Connection…", true, theme)
                    .debug_selector(|| "new connection".into())
                    .on_click(cx.listener(|this, _, window, cx| this.edit(None, window, cx))),
            )
            .into_any_element()
    }
}

impl DatabasePage {
    /// A tab a console, the shown one marked; × closes one.
    fn console_tabs(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let tabs = self.consoles.iter().enumerate().map(|(at, console)| {
            let name = console.read(cx).connection.name.clone();
            let is_shown = self.console == Some(at);
            let close =
                button(("close console", at), Icon::CLOSE, px(16.0), "Close Console", &theme)
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.close_console(at, window, cx)),
                    );
            div()
                .id(("console tab", at))
                .flex()
                .items_center()
                .gap(px(4.0))
                .px(px(8.0))
                .py(px(3.0))
                .rounded(px(5.0))
                .when(is_shown, |it| it.bg(theme.row_selected))
                .child(name)
                .child(close)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.console = Some(at);
                    this.tell_consoles(cx);
                    cx.notify();
                }))
        });
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.0))
            .px(px(8.0))
            .py(px(5.0))
            .border_b_1()
            .border_color(theme.border)
            .children(tabs)
    }
}

impl Render for DatabasePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let empty = self.empty(&theme, cx);
        let list = resource_list::list(self, "databases", Some(empty), window, cx);
        let said = self.said.clone().map(|it| {
            div()
                .flex_none()
                .px(px(12.0))
                .py(px(4.0))
                .text_size(px(11.0))
                .text_color(theme.text3)
                .child(it)
        });
        let cannot = self.hub.read(cx).cannot.clone().map(|it| {
            div().flex_none().px(px(12.0)).py(px(4.0)).text_color(theme.orange_text).child(it)
        });
        // What couldn't be read or written of the history and saved queries.
        let notes = self.hub.read(cx).kept_notes().into_iter().map(|it| {
            div()
                .flex_none()
                .px(px(12.0))
                .py(px(4.0))
                .text_size(px(11.0))
                .text_color(theme.text3)
                .child(it)
        });
        let renaming = self.renaming.as_ref().map(|(_, field, _)| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(6.0))
                .px(px(12.0))
                .py(px(4.0))
                .child(div().text_color(theme.text3).child("Rename Query"))
                .child(
                    div()
                        .flex_1()
                        .px(px(6.0))
                        .py(px(3.0))
                        .rounded(px(4.0))
                        .border_1()
                        .border_color(theme.border)
                        .child(field.clone()),
                )
                .child(
                    push("Rename", true, &theme)
                        .debug_selector(|| "rename the query".into())
                        .on_click(cx.listener(|this, _, window, cx| this.renamed(window, cx))),
                )
        });
        let tree = div()
            .id("database page")
            .track_focus(&self.focus)
            .key_context("Databases")
            .on_key_down(cx.listener(Self::key))
            .h_full()
            .flex()
            .flex_col()
            .child(self.head(cx))
            .child(div().flex_none().h(px(1.0)).w_full().bg(theme.border))
            .children(cannot)
            .children(notes)
            .children(renaming)
            .child(div().flex_1().min_h_0().child(list))
            .children(said);
        let shown = self.console.and_then(|at| self.consoles.get(at)).cloned();
        let body =
            div().size_full().flex().bg(theme.term).text_color(theme.text).text_size(px(12.0));
        match shown {
            None => body.child(tree.flex_1()),
            Some(console) => body
                .child(tree.w(px(320.0)).flex_none())
                .child(div().w(px(1.0)).h_full().flex_none().bg(theme.border))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .flex()
                        .flex_col()
                        .child(self.console_tabs(cx))
                        .child(div().flex_1().min_h_0().child(console)),
                ),
        }
    }
}
