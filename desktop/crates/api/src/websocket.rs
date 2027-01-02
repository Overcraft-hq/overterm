//! A Bruno WebSocket request in the editor (Swift's `WebSocketRequestView`):
//! its address and Connect on top, the message composer (Bruno's `body:ws`
//! messages — JSON, text or XML) on its Message tab, and under them the
//! transcript of what went over the socket, newest at the bottom.

use gpui::{AnyElement, ClickEvent, Context, FontWeight, Window, div, prelude::*, px};
use overterm_api::response::format_duration;
use overterm_window::{ChromeTheme, Entry, color, push, status};

use crate::form;
use crate::request::{Does, RequestView};
use crate::socket::{Kind, State};

const TYPES: [(&str, &str); 3] = [("json", "JSON"), ("text", "Text"), ("xml", "XML")];

impl RequestView {
    pub fn is_websocket(&self) -> bool {
        self.kind == form::Kind::Request && self.file.is_websocket()
    }

    fn socket_active(&self, cx: &gpui::App) -> bool {
        self.hub.read(cx).sockets.get(&self.path).is_some_and(|it| it.is_active())
    }

    fn socket_open(&self, cx: &gpui::App) -> bool {
        self.hub.read(cx).sockets.get(&self.path).is_some_and(|it| it.is_open())
    }

    /// Opens the socket; to production only once it is confirmed, the
    /// environment's name typed — a message may change anything, so
    /// connecting is asked as a write (Swift's `webSocketQuestion`).
    pub fn connect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ask = self.ask();
        let production = ask.collection.as_ref().and_then(|it| {
            let name = self.hub.read(cx).production(it)?;
            Some((name, it.name.clone()))
        });
        let Some((environment, collection)) = production else {
            return self.hub.update(cx, |it, cx| it.connect(&ask, cx));
        };
        let request = self.name();
        let url = self.file.url();
        let asks = overterm_window::Confirmation {
            title: format!("Connect “{request}” to production?").into(),
            scope: Some(self.hub.read(cx).scope(&environment, &collection).into()),
            is_grave: true,
            lines: vec![
                format!(
                    "“{environment}” is a production environment, and a message sent over a WebSocket may change anything: connecting is asked as a write. Type “{environment}” to connect to {url}."
                )
                .into(),
            ],
            typed: Some(environment.into()),
            button: "Connect".into(),
            is_destructive: true,
            ..overterm_window::Confirmation::default()
        };
        let hub = self.hub.clone();
        let answered = move |yes: bool, _: &mut Window, cx: &mut gpui::App| {
            if yes {
                hub.update(cx, |it, cx| it.connect(&ask, cx));
            }
        };
        let _ = self.window.update(cx, |it, cx| it.confirm(asks, answered, window, cx));
    }

    pub fn disconnect(&mut self, cx: &mut Context<Self>) {
        let path = self.path.clone();
        self.hub.update(cx, |it, cx| it.disconnect(&path, cx));
    }

    /// Sends the message shown, its variables filled in as they are now.
    pub fn send_message(&mut self, cx: &mut Context<Self>) {
        let ask = self.ask();
        let at = form::message_at(&self.file);
        self.hub.update(cx, |hub, cx| {
            let made = hub.websocket_plan(&ask);
            match made {
                Ok(plan) => {
                    if let Some(message) = plan.messages.get(at) {
                        hub.send_message(&ask.path, &message.content, cx);
                    }
                }
                Err(why) => {
                    if let Some(session) = hub.sockets.get_mut(&ask.path) {
                        session.note(why);
                        cx.notify();
                    }
                }
            }
        });
    }

    /// ⌘↩: the message sent while connected, else Connect.
    pub fn websocket_return(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.socket_open(cx) {
            self.send_message(cx);
        } else if !self.socket_active(cx) {
            self.connect(window, cx);
        }
    }

    /// The JSON message indented, or why not.
    fn prettify_message(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = form::text_of(&self.file, form::MESSAGE);
        if overterm_api::import::parse_json_fragment(&text).is_none() {
            self.said = Some("The message isn't JSON as it is: nothing changed.".into());
            return cx.notify();
        }
        let pretty = overterm_api::response::indent_json(&text);
        self.said = None;
        self.edit(|file| form::set_text(file, form::MESSAGE, &pretty), window, cx);
    }

    pub(crate) fn message_entries(&self, cx: &Context<Self>) -> Vec<Entry> {
        let shown = form::message_at(&self.file);
        let items = self
            .file
            .websocket_messages()
            .into_iter()
            .enumerate()
            .map(|(at, message)| {
                let name = if message.name.is_empty() {
                    format!("message {}", at + 1)
                } else {
                    message.name
                };
                let does: Box<Does> = Box::new(move |it, window, cx| {
                    it.edit(|file| form::select_message(file, at), window, cx);
                });
                (name, at == shown, does)
            })
            .collect();
        self.menu(items, cx)
    }

    fn type_entries(&self, cx: &Context<Self>) -> Vec<Entry> {
        let now = self.message_type();
        let items = TYPES
            .into_iter()
            .map(|(kind, title)| {
                let does: Box<Does> = Box::new(move |it, window, cx| {
                    it.edit(|file| form::edit_message(file, |m| m.kind = kind.into()), window, cx);
                });
                (title.to_owned(), kind == now, does)
            })
            .collect();
        self.menu(items, cx)
    }

    fn message_type(&self) -> String {
        let all = self.file.websocket_messages();
        let kind = all.get(form::message_at(&self.file)).map(|it| it.kind.clone());
        kind.filter(|it| !it.is_empty()).unwrap_or_else(|| "text".into())
    }

    /// "WS", where an HTTP request has its method.
    pub(crate) fn websocket_label(&self) -> AnyElement {
        div()
            .flex_none()
            .px(px(8.0))
            .font_weight(FontWeight::BOLD)
            .text_color(self.theme.accent_text)
            .child("WS")
            .into_any_element()
    }

    /// Connect, or Disconnect while it is connecting or open.
    pub(crate) fn connect_button(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        if self.socket_active(cx) {
            push("Disconnect", false, &theme)
                .debug_selector(|| "ws connect".into())
                .h(px(22.0))
                .on_click(cx.listener(|this, _, _, cx| this.disconnect(cx)))
                .into_any_element()
        } else {
            push("Connect", true, &theme)
                .debug_selector(|| "ws connect".into())
                .h(px(22.0))
                .on_click(cx.listener(|this, _, window, cx| this.connect(window, cx)))
                .into_any_element()
        }
    }

    /// The composer's bar: which message, its type, Prettify, Add, Remove, Send.
    pub(crate) fn message_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let messages = self.file.websocket_messages();
        let shown = messages.get(form::message_at(&self.file)).cloned();
        let picker = (messages.len() > 1).then(|| {
            let name = shown.as_ref().map(|it| it.name.clone()).unwrap_or_default();
            push(name, false, &theme).debug_selector(|| "ws message".into()).h(px(22.0)).on_click(
                cx.listener(|this, event: &ClickEvent, window, cx| {
                    let entries = this.message_entries(cx);
                    this.open_menu(entries, event, window, cx);
                }),
            )
        });
        let kind = self.message_type();
        let title = TYPES.iter().find(|(it, _)| *it == kind).map_or("Text", |(_, title)| title);
        let types = push(title, false, &theme)
            .debug_selector(|| "ws type".into())
            .h(px(22.0))
            .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                let entries = this.type_entries(cx);
                this.open_menu(entries, event, window, cx);
            }));
        let prettify = (kind == "json").then(|| {
            push("Prettify", false, &theme)
                .debug_selector(|| "ws prettify".into())
                .h(px(22.0))
                .on_click(cx.listener(|this, _, window, cx| this.prettify_message(window, cx)))
        });
        let add = push("Add Message", false, &theme)
            .debug_selector(|| "ws add".into())
            .h(px(22.0))
            .on_click(cx.listener(|this, _, window, cx| {
                this.edit(form::add_message, window, cx);
            }));
        let remove = (messages.len() > 1).then(|| {
            push("Remove", false, &theme)
                .debug_selector(|| "ws remove".into())
                .h(px(22.0))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.edit(form::remove_message, window, cx);
                }))
        });
        let open = self.socket_open(cx);
        let send = div().id("ws send area").child(
            push("Send", open, &theme)
                .debug_selector(|| "ws send".into())
                .h(px(22.0))
                .when(!open, |it| it.opacity(0.5))
                .on_click(cx.listener(|this, _, _, cx| this.send_message(cx))),
        );
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.0))
            .px(px(10.0))
            .pt(px(6.0))
            .children(picker)
            .child(types)
            .children(prettify)
            .child(div().flex_1())
            .child(add)
            .children(remove)
            .child(send)
            .into_any_element()
    }

    /// The lower half: how the socket stands, and what went over it.
    pub(crate) fn transcript_half(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let hub = self.hub.read(cx);
        let session = hub.sockets.get(&self.path);
        let (words, tone, counts) = match session {
            None => ("Not connected".to_owned(), theme.text3, String::new()),
            Some(session) => {
                let tone = match session.state {
                    State::Open => color(status::DONE),
                    State::Connecting => theme.accent_text,
                    State::Idle => theme.text3,
                    State::Closed(_) => theme.text3,
                };
                let counts = format!("{} sent · {} received", session.sent, session.received);
                (session.status(), tone, counts)
            }
        };
        let dropped = session.map_or(0, |it| it.dropped);
        let lines: Vec<AnyElement> = session
            .map(|it| it.transcript.as_slice())
            .unwrap_or_default()
            .iter()
            .map(|entry| self.transcript_line(entry, &theme))
            .collect();
        let none = lines
            .is_empty()
            .then(|| div().text_color(theme.text3).child("Connect, then send a message."));
        let earlier = (dropped > 0).then(|| {
            div().text_color(theme.text3).child(format!("{dropped} earlier lines let go"))
        });
        let head = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.0))
            .px(px(10.0))
            .py(px(6.0))
            .border_b_1()
            .border_color(theme.border)
            .child(div().size(px(7.0)).rounded(px(4.0)).bg(tone))
            .child(
                div()
                    .debug_selector(|| "ws status".into())
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .child(words),
            )
            .child(div().text_color(theme.text3).child(counts))
            .child(
                push("Clear", false, &theme)
                    .debug_selector(|| "ws clear".into())
                    .h(px(20.0))
                    .on_click(cx.listener(|this, _, _, cx| {
                        let path = this.path.clone();
                        this.hub.update(cx, |it, cx| {
                            if let Some(session) = it.sockets.get_mut(&path) {
                                session.clear();
                                cx.notify();
                            }
                        });
                    })),
            );
        let count = lines.len();
        if self.events_followed.replace(count) != count {
            self.events_scroll.scroll_to_bottom();
        }
        div()
            .flex()
            .flex_col()
            .h(gpui::relative(0.5))
            .flex_none()
            .border_t_1()
            .border_color(theme.border)
            .child(head)
            .child(
                div()
                    .id("ws transcript")
                    .debug_selector(|| "ws transcript".into())
                    .flex_1()
                    .min_h_0()
                    .p(px(10.0))
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .overflow_y_scroll()
                    .track_scroll(&self.events_scroll)
                    .children(earlier)
                    .children(none)
                    .children(lines),
            )
            .into_any_element()
    }

    pub(crate) fn transcript_line(
        &self,
        entry: &crate::socket::Entry,
        theme: &ChromeTheme,
    ) -> AnyElement {
        let (mark, tone) = match entry.kind {
            Kind::Sent => ("↑", theme.accent_text),
            Kind::Received => ("↓", color(status::DONE)),
            Kind::Event => ("•", theme.text3),
            Kind::Error => ("!", theme.orange_text),
        };
        let text_tone = match entry.kind {
            Kind::Event => theme.text2,
            Kind::Error => theme.orange_text,
            _ => theme.text,
        };
        div()
            .flex()
            .gap(px(10.0))
            .child(
                div()
                    .w(px(64.0))
                    .flex_none()
                    .text_color(theme.text3)
                    .child(format!("+{}", format_duration(entry.at))),
            )
            .child(div().w(px(12.0)).flex_none().text_color(tone).child(mark))
            .child(div().flex_1().min_w_0().text_color(text_tone).child(entry.shown()))
            .into_any_element()
    }
}
