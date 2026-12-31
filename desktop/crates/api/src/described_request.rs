//! The request shown, as a scenario reads and presses it (`ApiPage::nodes`,
//! `overterm-e2e`): its kind, address and tabs, what is undefined, a
//! WebSocket's transcript, a gRPC call's replies or stream, a GraphQL
//! schema, the response's text — never a secret. A press does what a click
//! on it does.

use gpui::{Context, Focusable as _, Window};
use overterm_e2e::Node;

use crate::form::{Kind, Tab};
use crate::request::RequestView;
use crate::socket::{Entry, Kind as Line};

/// A transcript's line as it reads: its mark, then what it says.
fn line(entry: &Entry) -> String {
    let mark = match entry.kind {
        Line::Sent => "↑",
        Line::Received => "↓",
        Line::Event => "•",
        Line::Error => "!",
    };
    format!("{mark} {}", entry.shown())
}

impl RequestView {
    pub fn nodes(&self, cx: &gpui::App) -> Vec<Node> {
        let mut nodes = Vec::new();
        let kind = match self.kind {
            Kind::Request => self.file.request_type(),
            Kind::Folder => "folder".into(),
            Kind::Collection => "collection".into(),
            Kind::Environment => "environment".into(),
        };
        nodes.push(Node::new("said").id("api.kind").text(&kind));
        if self.kind == Kind::Request {
            nodes.push(Node::new("field").id("api.url").text(self.url.read(cx).text()));
        }
        for tab in Tab::of(self.kind, &self.file) {
            let mut node =
                Node::new("tab").id(&format!("api.tab.{}", tab.title())).text(tab.title());
            if self.tab == tab {
                node = node.state("selected");
            }
            nodes.push(node);
        }
        let words = if self.shows_source { "Form" } else { "Text" };
        nodes.push(Node::new("button").id("api.source").text(words));
        if !self.undefined.is_empty() {
            let names: Vec<String> =
                self.undefined.iter().map(|it| format!("{{{{{it}}}}}")).collect();
            let words = format!("Not defined: {}", names.join(", "));
            nodes.push(Node::new("said").id("api.undefined").text(&words));
        }
        if let Some(said) = &self.said {
            nodes.push(Node::new("said").id("api.request.said").text(said));
        }
        if self.is_websocket() {
            self.websocket_nodes(&mut nodes, cx);
        }
        if self.is_grpc() {
            self.grpc_nodes(&mut nodes, cx);
        }
        if let Some(schema) = self.schema.as_ref().filter(|_| self.tab == Tab::Schema) {
            nodes
                .push(Node::new("text").id("api.schema").text(&schema.read(cx).text().to_string()));
        }
        if let Some(response) = &self.response {
            nodes.push(
                Node::new("text").id("api.response").text(&response.read(cx).text().to_string()),
            );
        }
        nodes
    }

    fn websocket_nodes(&self, nodes: &mut Vec<Node>, cx: &gpui::App) {
        let hub = self.hub.read(cx);
        let session = hub.sockets.get(&self.path);
        let words = session.map_or_else(|| "Not connected".to_owned(), |it| it.status());
        nodes.push(Node::new("status").id("api.ws.state").text(&words));
        let messages = self.file.websocket_messages();
        if messages.len() > 1 {
            let at = crate::form::message_at(&self.file);
            let name = messages.get(at).map(|it| it.name.clone()).unwrap_or_default();
            nodes.push(Node::new("button").id("api.ws.message").text(&name));
        }
        for (at, entry) in
            session.map(|it| it.transcript.as_slice()).unwrap_or_default().iter().enumerate()
        {
            nodes.push(Node::new("row").id(&format!("api.ws.line.{at}")).text(&line(entry)));
        }
    }

    fn grpc_nodes(&self, nodes: &mut Vec<Node>, cx: &gpui::App) {
        let method = self.file.grpc_method();
        let name = method.rsplit('/').next().filter(|it| !it.is_empty()).unwrap_or("Method");
        let words = format!("{name} · {}", self.file.grpc_method_type());
        nodes.push(Node::new("button").id("api.grpc.method").text(&words));
        let hub = self.hub.read(cx);
        if let Some(call) = hub.grpc_call(&self.path) {
            let words = if call.running {
                "Calling…".to_owned()
            } else if let Some(outcome) = &call.outcome {
                let name = outcome.status_name();
                if outcome.status_message.is_empty() {
                    name
                } else {
                    format!("{name} {}", outcome.status_message)
                }
            } else {
                call.error.clone().unwrap_or_default()
            };
            nodes.push(Node::new("status").id("api.grpc.status").text(&words));
            for (at, value) in call.received.iter().enumerate() {
                nodes.push(
                    Node::new("row").id(&format!("api.grpc.reply.{at}")).text(&value.pretty()),
                );
            }
        }
        if let Some(stream) = hub.grpc_stream(&self.path) {
            nodes.push(Node::new("status").id("api.grpc.stream").text(&stream.status_line()));
            let counts = format!("{} sent · {} received", stream.sent, stream.received);
            nodes.push(Node::new("said").id("api.grpc.counts").text(&counts));
            for (at, entry) in stream.transcript.iter().enumerate() {
                nodes.push(Node::new("row").id(&format!("api.grpc.line.{at}")).text(&line(entry)));
            }
            if stream.can_send() {
                nodes.push(Node::new("button").id("api.grpc.finish").text("Finish Sending"));
            }
        }
    }

    /// A node pressed; None when none of the request's has that id.
    pub fn press_node(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Result<(), String>> {
        if let Some(title) = id.strip_prefix("api.tab.") {
            let tab = Tab::of(self.kind, &self.file).into_iter().find(|it| it.title() == title)?;
            self.show_tab(tab, window, cx);
            return Some(Ok(()));
        }
        if let Some(at) = id.strip_prefix("api.grpc.send.") {
            let at: usize = at.parse().ok()?;
            if !self.grpc_can_send(cx) {
                return Some(Err("no stream takes a message now".into()));
            }
            self.send_grpc_message(at, cx);
            return Some(Ok(()));
        }
        match id {
            "api.url" => {
                let handle = self.url.read(cx).focus_handle(cx);
                window.focus(&handle, cx);
            }
            "api.source" => self.toggle_source(window, cx),
            "api.request.more" => {
                let entries = self.more_entries(cx);
                self.open_menu_here(entries, window, cx);
            }
            "api.ws.connect" => self.websocket_connect_button(window, cx),
            "api.ws.send" => self.send_message(cx),
            "api.ws.message" if self.is_websocket() => {
                let entries = self.message_entries(cx);
                self.open_menu_here(entries, window, cx);
            }
            "api.grpc.method" if self.is_grpc() => {
                self.read_grpc_schema(false, cx);
                let entries = self.grpc_method_entries(cx);
                self.open_menu_here(entries, window, cx);
            }
            "api.grpc.finish" => {
                let path = self.path.clone();
                self.hub.update(cx, |it, cx| it.finish_stream(&path, cx));
            }
            _ => return None,
        }
        Some(Ok(()))
    }

    /// A menu of the request's, opened once the press is done: the window
    /// is busy with it now.
    fn open_menu_here(
        &mut self,
        entries: Vec<overterm_window::Entry>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let workspace = self.window.clone();
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| {
                it.open_menu(entries, gpui::Point::default(), window, cx);
            });
        });
    }

    /// What the Connect button does now: Disconnect while it is connecting
    /// or open, else Connect.
    fn websocket_connect_button(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let active = self.hub.read(cx).sockets.get(&self.path).is_some_and(|it| it.is_active());
        if active { self.disconnect(cx) } else { self.connect(window, cx) }
    }
}
