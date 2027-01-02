//! A Bruno gRPC request in the editor (Swift's `GRPCRequestView`): its
//! server and method on top — the methods as reflection or the collection's
//! .proto files say —, its messages as JSON, its metadata, auth and docs; and
//! what came back: the status, every reply (a stream's as they arrive),
//! headers and trailers.

use gpui::{AnyElement, ClickEvent, Context, FontWeight, Window, div, prelude::*, px};
use overterm_api::protobuf;
use overterm_api::response::format_duration;
use overterm_window::{Entry, MenuItem, color, push, status};

use crate::form;
use crate::grpc_stream::{State, Stream, is_streaming};
use crate::request::RequestView;
use crate::response::ResponseTab;
use crate::rpc::Schema;

impl RequestView {
    pub fn is_grpc(&self) -> bool {
        self.kind == form::Kind::Request && self.file.is_grpc()
    }

    fn grpc_running(&self, cx: &gpui::App) -> bool {
        self.hub.read(cx).grpc_busy(&self.path)
    }

    /// The method's kind, as the server's methods say, else the file.
    fn grpc_kind(&self, cx: &gpui::App) -> String {
        let path = self.file.grpc_method();
        match self.hub.read(cx).grpc_schema(&self.ask()) {
            Some(Schema::Read(registry)) => registry
                .method(&path)
                .map(|(_, it)| it.kind().to_owned())
                .unwrap_or_else(|| self.file.grpc_method_type()),
            _ => self.file.grpc_method_type(),
        }
    }

    /// Whether the open stream takes the person's messages now.
    pub(crate) fn grpc_can_send(&self, cx: &gpui::App) -> bool {
        self.hub.read(cx).grpc_stream(&self.path).is_some_and(|it| it.can_send())
    }

    /// Sends the message at `index` on the open stream, its variables filled
    /// in as they are now.
    pub(crate) fn send_grpc_message(&mut self, index: usize, cx: &mut Context<Self>) {
        let ask = self.ask();
        let path = self.path.clone();
        self.hub.update(cx, |it, cx| match it.grpc_plan(&ask) {
            Ok(plan) => {
                if let Some(message) = plan.messages.get(index) {
                    it.send_on_stream(&path, &protobuf::Value::from_json(message), cx);
                }
            }
            Err(why) => it.note_on_stream(&path, why, cx),
        });
    }

    /// The server's methods read, unless they were.
    pub fn read_grpc_schema(&mut self, again: bool, cx: &mut Context<Self>) {
        let ask = self.ask();
        self.hub.update(cx, |it, cx| it.read_grpc_schema(&ask, again, cx));
    }

    /// Calls the method; to production only once confirmed, the environment's
    /// name typed: a call may change anything, as Bruno's gRPC requests do.
    pub fn invoke(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.grpc_running(cx) {
            let path = self.path.clone();
            return self.hub.update(cx, |it, cx| it.let_go(&path, cx));
        }
        let ask = self.ask();
        let production = ask.collection.as_ref().and_then(|it| {
            let name = self.hub.read(cx).production(it)?;
            Some((name, it.name.clone()))
        });
        let Some((environment, collection)) = production else {
            return self.hub.update(cx, |it, cx| it.invoke(&ask, cx));
        };
        let request = self.name();
        let asks = overterm_window::Confirmation {
            title: format!("Invoke “{request}” on production?").into(),
            scope: Some(self.hub.read(cx).scope(&environment, &collection).into()),
            is_grave: true,
            lines: vec![
                format!(
                    "“{environment}” is a production environment, and a gRPC call may change anything. Type “{environment}” to invoke it."
                )
                .into(),
            ],
            typed: Some(environment.into()),
            button: "Invoke".into(),
            is_destructive: true,
            ..overterm_window::Confirmation::default()
        };
        let hub = self.hub.clone();
        let answered = move |yes: bool, _: &mut Window, cx: &mut gpui::App| {
            if yes {
                hub.update(cx, |it, cx| it.invoke(&ask, cx));
            }
        };
        let _ = self.window.update(cx, |it, cx| it.confirm(asks, answered, window, cx));
    }

    pub(crate) fn grpc_method_entries(&self, cx: &Context<Self>) -> Vec<Entry> {
        let view = cx.weak_entity();
        let now = self.file.grpc_method();
        let note = |words: String| Entry::Item(MenuItem::new(words, |_, _| {}).enabled(false));
        let mut entries = match self.hub.read(cx).grpc_schema(&self.ask()) {
            Some(Schema::Read(registry)) => {
                let mut entries = Vec::new();
                for service in &registry.services {
                    for method in &service.methods {
                        let path = format!("/{}/{}", service.full_name, method.name);
                        let kind = method.kind();
                        let skeleton = protobuf::skeleton(&method.input, &registry).pretty();
                        let (view, picked) = (view.clone(), path.clone());
                        let title = format!("{}  ·  {kind}", path.trim_start_matches('/'));
                        entries.push(Entry::Item(
                            MenuItem::new(title, move |window, cx| {
                                let (path, skeleton) = (picked.clone(), skeleton.clone());
                                let _ = view.update(cx, |it, cx| {
                                    it.edit(
                                        |file| {
                                            form::pick_grpc_method(
                                                file,
                                                &path,
                                                kind,
                                                Some(skeleton),
                                            )
                                        },
                                        window,
                                        cx,
                                    );
                                });
                            })
                            .checked(path == now),
                        ));
                    }
                }
                if entries.is_empty() {
                    entries.push(note("No services".into()));
                }
                entries
            }
            Some(Schema::Reading) => vec![note("Reading the methods…".into())],
            Some(Schema::Failed(why)) => vec![note(why)],
            None => vec![note("Type the server's address first".into())],
        };
        entries.push(Entry::Line);
        entries.push(Entry::Item(MenuItem::new("Read the Methods Again", move |_, cx| {
            let _ = view.update(cx, |it, cx| it.read_grpc_schema(true, cx));
        })));
        entries
    }

    /// "gRPC", where an HTTP request has its method.
    pub(crate) fn grpc_label(&self) -> AnyElement {
        div()
            .flex_none()
            .px(px(8.0))
            .font_weight(FontWeight::BOLD)
            .text_color(self.theme.accent_text)
            .child("gRPC")
            .into_any_element()
    }

    /// The method: its name and kind, the server's methods a press away.
    pub(crate) fn grpc_method_button(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let method = self.file.grpc_method();
        let name = method.rsplit('/').next().filter(|it| !it.is_empty()).unwrap_or("Method");
        let words = if self.methods_asked.is_some() {
            "Reading the methods…".to_owned()
        } else {
            format!("{name} · {}", self.file.grpc_method_type())
        };
        push(words, false, &theme)
            .debug_selector(|| "grpc method".into())
            .h(px(22.0))
            .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                this.ask_methods(event.position(), window, cx);
            }))
            .into_any_element()
    }

    /// The methods' menu at `at`: now when they are read, else once they are
    /// — never a menu that says "Reading…" and stays so.
    pub(crate) fn ask_methods(
        &mut self,
        at: gpui::Point<gpui::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.read_grpc_schema(false, cx);
        if matches!(self.hub.read(cx).grpc_schema(&self.ask()), Some(Schema::Reading)) {
            self.methods_asked = Some(at);
            return cx.notify();
        }
        self.methods_asked = None;
        let entries = self.grpc_method_entries(cx);
        let workspace = self.window.clone();
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| it.open_menu(entries, at, window, cx));
        });
    }

    /// The methods asked for while they were read: their menu, now that they
    /// are (or why not).
    pub(crate) fn methods_read(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(at) = self.methods_asked else { return };
        if matches!(self.hub.read(cx).grpc_schema(&self.ask()), Some(Schema::Reading)) {
            return;
        }
        self.ask_methods(at, window, cx);
    }

    /// Invoke, or Cancel while it goes.
    pub(crate) fn invoke_button(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let running = self.grpc_running(cx);
        push(if running { "Cancel" } else { "Invoke" }, !running, &theme)
            .debug_selector(|| "grpc invoke".into())
            .h(px(22.0))
            .on_click(cx.listener(|this, _, window, cx| this.invoke(window, cx)))
            .into_any_element()
    }

    /// The Message tab's bar: the input's type, Example, Add Message for a
    /// method that takes a stream, Remove for the last of several.
    pub(crate) fn grpc_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let schema = self.hub.read(cx).grpc_schema(&self.ask());
        let registry = match schema {
            Some(Schema::Read(registry)) => Some(registry),
            _ => None,
        };
        let path = self.file.grpc_method();
        let method = registry.as_ref().and_then(|it| it.method(&path).map(|(_, m)| m.clone()));
        let streams_in = method.as_ref().map_or_else(
            || {
                matches!(
                    self.file.grpc_method_type().as_str(),
                    "client-streaming" | "bidi-streaming"
                )
            },
            |it| it.client_streaming,
        );
        let input = method.as_ref().map(|it| it.input.trim_start_matches('.').to_owned());
        let example = registry.zip(method).map(|(registry, method)| {
            let skeleton = protobuf::skeleton(&method.input, &registry).pretty();
            push("Example", false, &theme)
                .debug_selector(|| "grpc example".into())
                .h(px(22.0))
                .on_click(cx.listener(move |this, _, window, cx| {
                    let skeleton = skeleton.clone();
                    let block = format!("{}0", form::GRPC_MESSAGE);
                    this.edit(|file| form::set_text(file, &block, &skeleton), window, cx);
                }))
        });
        let count = self.file.grpc_messages().len();
        let finish = self.grpc_can_send(cx).then(|| {
            push("Finish Sending", false, &theme)
                .debug_selector(|| "grpc finish".into())
                .h(px(22.0))
                .on_click(cx.listener(|this, _, _, cx| {
                    let path = this.path.clone();
                    this.hub.update(cx, |it, cx| it.finish_stream(&path, cx));
                }))
        });
        let add =
            streams_in.then(|| {
                push("Add Message", false, &theme)
                    .debug_selector(|| "grpc add".into())
                    .h(px(22.0))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.edit(form::add_grpc_message, window, cx)
                    }))
            });
        let remove = (count > 1).then(|| {
            push("Remove Last", false, &theme)
                .debug_selector(|| "grpc remove".into())
                .h(px(22.0))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.edit(|file| form::remove_grpc_message(file, count - 1), window, cx);
                }))
        });
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.0))
            .px(px(10.0))
            .pt(px(6.0))
            .children(input.map(|it| div().text_color(theme.text3).child(it)))
            .children(example)
            .child(div().flex_1())
            .children(finish)
            .children(add)
            .children(remove)
            .into_any_element()
    }

    /// The lower half: the status, the replies, headers and trailers — or
    /// the open stream's transcript.
    pub(crate) fn grpc_half(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = self.theme;
        let kind = self.grpc_kind(cx);
        let hub = self.hub.read(cx);
        let stream = hub.grpc_stream(&self.path);
        let called = stream.is_some_and(|it| it.state != State::Idle);
        if is_streaming(&kind) && (called || hub.grpc_call(&self.path).is_none()) {
            return Some(self.stream_half(&kind, cx));
        }
        let call = hub.grpc_call(&self.path)?.clone();
        let mut line = div().flex().items_center().gap(px(8.0)).min_w_0();
        if call.running {
            let count = call.received.len();
            let words = if count == 0 {
                "Calling…".to_owned()
            } else {
                format!("Calling — {count} repl{}", if count == 1 { "y" } else { "ies" })
            };
            line = line.child(div().text_color(theme.text2).child(words));
        } else if let Some(outcome) = &call.outcome {
            let tone = if outcome.succeeded() { status::DONE } else { status::FAILED };
            let mut words = outcome.status_name();
            if !outcome.status_message.is_empty() {
                words = format!("{words} {}", outcome.status_message);
            }
            let millis = outcome.duration.as_secs_f64() * 1000.0;
            line = line
                .child(
                    div()
                        .debug_selector(|| "grpc status".into())
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(color(tone))
                        .child(words),
                )
                .child(div().text_color(theme.text2).child(format_duration(millis)))
                .child(div().text_color(theme.text3).child(outcome.kind.clone()));
        } else if let Some(error) = &call.error {
            line = line.child(
                div()
                    .debug_selector(|| "grpc status".into())
                    .text_color(theme.orange_text)
                    .child(error.clone()),
            );
        }
        let tabs = [(ResponseTab::Body, "Messages"), (ResponseTab::Headers, "Headers")].map(
            |(tab, words)| {
                div()
                    .id(words)
                    .px(px(8.0))
                    .py(px(2.0))
                    .rounded(px(5.0))
                    .when(self.response_tab == tab, |it| it.bg(theme.row_selected))
                    .when(self.response_tab != tab, |it| it.text_color(theme.text2))
                    .child(words)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.response_tab = tab;
                        cx.notify();
                    }))
            },
        );
        let body: Vec<AnyElement> = match self.response_tab {
            ResponseTab::Headers => {
                let outcome = call.outcome.clone().unwrap_or_default();
                let section = |title: &str, lines: Vec<String>| {
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(theme.text3)
                                .child(title.to_owned()),
                        )
                        .children(lines.into_iter().map(|it| div().child(it)))
                        .into_any_element()
                };
                vec![section("Headers", outcome.headers), section("Trailers", outcome.trailers)]
            }
            _ => {
                let none = (call.received.is_empty() && !call.running && call.error.is_none())
                    .then(|| div().text_color(theme.text3).child("No replies.").into_any_element());
                none.into_iter()
                    .chain(call.received.iter().map(|value| {
                        div()
                            .p(px(6.0))
                            .rounded(px(5.0))
                            .border_1()
                            .border_color(theme.border)
                            .child(value.pretty())
                            .into_any_element()
                    }))
                    .collect()
            }
        };
        let head = div()
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(4.0))
            .px(px(10.0))
            .py(px(6.0))
            .border_b_1()
            .border_color(theme.border)
            .child(line)
            .child(div().flex().items_center().gap(px(2.0)).children(tabs));
        Some(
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
                        .id("grpc replies")
                        .debug_selector(|| "grpc replies".into())
                        .flex_1()
                        .min_h_0()
                        .p(px(10.0))
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .overflow_y_scroll()
                        .children(body),
                )
                .into_any_element(),
        )
    }

    /// The open stream's transcript: each message sent and received as it
    /// went, newest at the bottom, the last `grpc_stream::LIMIT`.
    fn stream_half(&self, kind: &str, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let hub = self.hub.read(cx);
        let stream = hub.grpc_stream(&self.path);
        let streams_in = matches!(kind, "client-streaming" | "bidi-streaming");
        let (words, tone, counts) = match stream {
            None => ("Not called".to_owned(), theme.text3, String::new()),
            Some(stream) => {
                let tone = match &stream.state {
                    State::Open | State::Receiving => color(status::DONE),
                    State::Connecting => theme.accent_text,
                    State::Ended(_) if stream.status == Some(0) => color(status::DONE),
                    State::Idle | State::Ended(_) => theme.text3,
                };
                let counts = format!("{} sent · {} received", stream.sent, stream.received);
                (stream.status_line(), tone, counts)
            }
        };
        let dropped = stream.map_or(0, |it| it.dropped);
        let headers = stream.map(|it| (it.headers.clone(), it.trailers.clone()));
        let lines: Vec<AnyElement> = match self.response_tab {
            ResponseTab::Headers => {
                let (headers, trailers) = headers.unwrap_or_default();
                std::iter::once("# Headers".to_owned())
                    .chain(headers)
                    .chain(["".to_owned(), "# Trailers".to_owned()])
                    .chain(trailers)
                    .map(|it| div().child(it).into_any_element())
                    .collect()
            }
            _ => stream
                .map(|it| it.transcript.as_slice())
                .unwrap_or_default()
                .iter()
                .map(|entry| self.transcript_line(entry, &theme))
                .collect(),
        };
        let none = lines.is_empty().then(|| {
            let words = if streams_in {
                "Invoke opens the stream; then each message's Send sends it, and Finish Sending ends your side."
            } else {
                "Invoke calls; each reply is listed as it comes."
            };
            div().text_color(theme.text3).child(words)
        });
        let earlier = (dropped > 0)
            .then(|| div().text_color(theme.text3).child(Stream::dropped_note(dropped)));
        let tabs = [(ResponseTab::Body, "Messages"), (ResponseTab::Headers, "Headers")].map(
            |(tab, words)| {
                div()
                    .id(words)
                    .px(px(8.0))
                    .py(px(2.0))
                    .rounded(px(5.0))
                    .when(self.response_tab == tab, |it| it.bg(theme.row_selected))
                    .when(self.response_tab != tab, |it| it.text_color(theme.text2))
                    .child(words)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.response_tab = tab;
                        cx.notify();
                    }))
            },
        );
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
                    .debug_selector(|| "grpc stream status".into())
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
                    .debug_selector(|| "grpc clear".into())
                    .h(px(20.0))
                    .on_click(cx.listener(|this, _, _, cx| {
                        let path = this.path.clone();
                        this.hub.update(cx, |it, cx| it.clear_stream(&path, cx));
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
            .child(div().flex().flex_none().gap(px(2.0)).px(px(10.0)).pt(px(4.0)).children(tabs))
            .child(
                div()
                    .id("grpc transcript")
                    .debug_selector(|| "grpc transcript".into())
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
}
