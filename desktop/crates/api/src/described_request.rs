//! The request shown, as a scenario reads and presses it (`ApiPage::nodes`,
//! `overterm-e2e`): its kind, address and tabs, what is undefined, a
//! WebSocket's transcript, a gRPC call's replies or stream, a GraphQL
//! schema, a text part's completions, the response's text — never a secret. A press does what a click
//! on it does.

use gpui::{Context, Focusable as _, Window};
use overterm_e2e::Node;

use overterm_api::response::BodyKind;

use crate::form::{Kind, Tab};
use crate::request::{RequestView, Shown};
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
        self.form_nodes(&mut nodes, cx);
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
        let kind = self.body_kind(cx);
        if let Some(kind) = kind {
            let words = match kind {
                BodyKind::Text => "text",
                BodyKind::Image => "image",
                BodyKind::Pdf => "pdf",
                BodyKind::Binary => "binary",
            };
            nodes.push(Node::new("said").id("api.response.kind").text(words));
            if let Some(name) = self.body_file_name(cx) {
                nodes.push(Node::new("said").id("api.response.name").text(&name));
            }
        }
        match (kind, self.latest_response(cx), &self.response) {
            (Some(BodyKind::Image | BodyKind::Pdf | BodyKind::Binary), Some(response), _) => {
                let words = crate::response::body_words(response);
                nodes.push(Node::new("said").id("api.response.said").text(&words));
                if self.picture.is_some() {
                    nodes.push(Node::new("picture").id("api.response.picture"));
                }
            }
            (_, _, Some(editor)) => {
                let text = editor.read(cx).text().to_string();
                nodes.push(Node::new("text").id("api.response").text(&text));
            }
            _ => {}
        }
        nodes
    }

    /// The environment chip, where the last response went, the tab's mode
    /// and its rows — each by its name alone, a value may be a credential —,
    /// an environment's secrets by name, the secret offer, the Settings tab.
    fn form_nodes(&self, nodes: &mut Vec<Node>, cx: &gpui::App) {
        if let Some(collection) = &self.collection {
            let words = crate::marks::chip_words(&self.hub, collection, cx);
            nodes.push(Node::new("button").id("api.request.environment").text(&words));
        }
        let hub = self.hub.read(cx);
        if let Some(result) = hub.results.get(&self.path)
            && let Some(plan) = &result.plan
        {
            let words = match &result.environment_name {
                Some(name) => format!("{} {} · {name}", plan.method, plan.url),
                None => format!("{} {}", plan.method, plan.url),
            };
            nodes.push(Node::new("said").id("api.went").text(&words));
        }
        let mode = match self.tab {
            Tab::Body => Some(self.file.body_mode().title()),
            Tab::Auth => Some(crate::form::auth_mode(&self.file, self.kind).title()),
            _ => None,
        };
        if let Some(mode) = mode {
            nodes.push(Node::new("button").id("api.mode").text(mode));
        }
        if self.tab == Tab::Auth
            && let Some(offer) = self.secret_offer(cx)
        {
            let words = match offer.environment {
                Some(environment) => format!("Move to a Secret of “{environment}”"),
                None => "Pick an environment to keep it in the secret store instead.".into(),
            };
            nodes.push(Node::new("said").id("api.secret.offer").text(&words));
        }
        for shown in &self.shown {
            match shown {
                Shown::Rows { block, rows } => {
                    for (at, row) in rows.iter().enumerate() {
                        let mut node = Node::new("row")
                            .id(&format!("api.rows.{block}.{at}"))
                            .text(row.key.read(cx).text());
                        if !row.enabled {
                            node = node.state("disabled");
                        }
                        nodes.push(node);
                    }
                }
                Shown::Secrets { names } => {
                    for name in names {
                        let node = Node::new("row").id(&format!("api.secret.{name}"));
                        nodes.push(node.text("•••• in the keychain"));
                    }
                }
                Shown::Text { block, editor } => {
                    // By its block alone: a body may hold a credential.
                    let mut node = Node::new("editor").id(&format!("api.text.{block}"));
                    let offered = editor.read(cx).shown_completions();
                    if !offered.is_empty() {
                        let list = Node::new("list").id(&format!("api.text.{block}.completions"));
                        node = node.child(list.text(&offered.join("\n")));
                    }
                    nodes.push(node);
                }
            }
        }
        if self.tab == Tab::Settings {
            let tick = |on: bool| if on { "☑" } else { "☐" };
            let encode = format!("{} Encode the URL", tick(self.file.encodes_url()));
            nodes.push(Node::new("button").id("api.settings.encode").text(&encode));
            nodes.push(
                Node::new("field").id("api.settings.timeout").text(self.timeout.read(cx).text()),
            );
            let redirects = match self.file.follows_redirects() {
                None => "App's",
                Some(true) => "Follow",
                Some(false) => "Don't follow",
            };
            nodes.push(Node::new("button").id("api.settings.redirects").text(redirects));
            if let Some(host) = self.secure_host(cx).filter(|_| self.collection.is_some()) {
                let root = self.collection.as_ref().map(|it| it.root.clone()).unwrap_or_default();
                let excepted = hub.tls().is_relaxed(&host, &root);
                let words = format!("{} Don't check {host}'s TLS certificate", tick(excepted));
                nodes.push(Node::new("button").id("api.settings.tls").text(&words));
            }
        }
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
        if let Some(block) = id.strip_prefix("api.text.") {
            let editor = self.shown.iter().find_map(|shown| match shown {
                Shown::Text { block: it, editor } if it == block => Some(editor.clone()),
                _ => None,
            })?;
            let handle = editor.read(cx).focus_handle(cx);
            window.focus(&handle, cx);
            return Some(Ok(()));
        }
        if let Some(rest) = id.strip_prefix("api.rows.") {
            return self.press_row(rest, window, cx);
        }
        if let Some(name) = id.strip_prefix("api.secret.").and_then(|it| it.strip_suffix(".plain"))
        {
            let name = name.to_owned();
            self.make_plain(&name, window, cx);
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
            "api.response.open" => {
                // It opens a tab, in the window busy with the press now.
                let view = cx.weak_entity();
                window.defer(cx, move |window, cx| {
                    let _ = view.update(cx, |it, cx| it.open_body(window, cx));
                });
            }
            "api.response.save" => self.save_body(cx),
            "api.request.environment" => {
                let entries = self.environment_entries(cx);
                self.open_menu_here(entries, window, cx);
            }
            "api.mode" => {
                let entries = match self.tab {
                    Tab::Body => self.body_entries(cx),
                    Tab::Auth => self.auth_entries(cx),
                    _ => return None,
                };
                self.open_menu_here(entries, window, cx);
            }
            "api.secret.move" => self.move_to_secret(window, cx),
            "api.settings.encode" => {
                let encodes = self.file.encodes_url();
                self.edit(|file| file.set_encodes_url(!encodes), window, cx);
            }
            "api.settings.timeout" => {
                let handle = self.timeout.read(cx).focus_handle(cx);
                window.focus(&handle, cx);
            }
            "api.settings.redirects" => {
                let entries = self.redirect_entries(cx);
                self.open_menu_here(entries, window, cx);
            }
            "api.settings.tls" => {
                let host = self.secure_host(cx)?;
                let root = self.collection.as_ref()?.root.clone();
                let excepted = self.hub.read(cx).tls().is_relaxed(&host, &root);
                self.set_host_excepted(!excepted, cx);
            }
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
                self.ask_methods(gpui::Point::default(), window, cx);
            }
            "api.grpc.finish" => {
                let path = self.path.clone();
                self.hub.update(cx, |it, cx| it.finish_stream(&path, cx));
            }
            _ => return None,
        }
        Some(Ok(()))
    }

    /// A row's press: `<block>.add`, or `<block>.<n>.key`, `.value`,
    /// `.tick`, `.secret` (an environment's variable made a secret).
    fn press_row(
        &mut self,
        rest: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Result<(), String>> {
        let blocks: Vec<String> = self.shown.iter().map(|it| it.block().to_owned()).collect();
        // A block's name may hold dots; the longest that starts `rest`.
        let (at, block) = blocks
            .iter()
            .enumerate()
            .filter(|(_, block)| rest.starts_with(&format!("{block}.")))
            .max_by_key(|(_, block)| block.len())?;
        let rest = &rest[block.len() + 1..];
        if rest == "add" {
            self.add_row(at, window, cx);
            return Some(Ok(()));
        }
        let (row, what) = rest.split_once('.')?;
        let row: usize = row.parse().ok()?;
        let Some(Shown::Rows { rows, .. }) = self.shown.get(at) else { return None };
        let found = rows.get(row)?;
        let (key, value) = (found.key.clone(), found.value.clone());
        match what {
            "key" => window.focus(&key.read(cx).focus_handle(cx), cx),
            "value" => window.focus(&value.read(cx).focus_handle(cx), cx),
            "tick" => self.toggle_row(at, row, window, cx),
            "secret" => {
                let name = key.read(cx).text().to_owned();
                self.make_secret(&name, window, cx);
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
