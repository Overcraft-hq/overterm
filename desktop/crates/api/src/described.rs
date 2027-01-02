//! The page as a scenario reads and presses it (`Panel::nodes`,
//! `Panel::press`; `overterm-e2e`): the tree's lines, the request shown and
//! what came back, the mock's strip, the MCP servers and the one inspected —
//! never a secret. A press does what a click on it does.

use std::path::Path;

use gpui::{Context, Window};
use overterm_e2e::Node;
use overterm_resource_list::Lists as _;

use gpui::Focusable as _;
use overterm_api_script::mcp_forms::ArgumentForm;
use overterm_api_script::mcp_inspect::Kind;
use serde_json::Value;

use crate::mcp::{State, Status, Tab};
use crate::mcp_view::McpView;
use crate::page::ApiPage;
use crate::tree::Node as Line;

/// A line's id: its path under the checkout (or under its collection's
/// folder, for My Requests).
fn row_id(top: Option<&Path>, line: &Line) -> String {
    let path = line.path();
    let base = top.or_else(|| path.parent()).unwrap_or(path);
    let relative = path.strip_prefix(base).unwrap_or(path);
    format!("api.row.{}", relative.to_string_lossy().replace('\\', "/"))
}

impl ApiPage {
    pub fn nodes(&self, cx: &gpui::App) -> Vec<Node> {
        let mut nodes = Vec::new();
        let top = self.top.as_deref();
        for line in &self.lines {
            let mut node = Node::new("row").id(&row_id(top, &line.node)).text(&line.words);
            if self.listing.chosen.contains(&line.node) {
                node = node.state("selected");
            }
            if line.is_open == Some(false) {
                node = node.state("folded");
            }
            nodes.push(node);
        }
        if let Some(said) = &self.said {
            nodes.push(Node::new("said").id("api.said").text(said));
        }
        if let Some(collection) = self.collection() {
            let words = crate::marks::chip_words(&self.hub, collection, cx);
            nodes.push(Node::new("button").id("api.environments").text(&words));
        }
        for (at, request) in self.requests.iter().enumerate() {
            let request = request.read(cx);
            let mut node = Node::new("tab").id(&format!("api.open.{at}")).text(&request.name());
            if self.request == Some(at) {
                node = node.state("selected");
            }
            if request.is_unsaved(cx) {
                node = node.state("unsaved");
            }
            nodes.push(node);
        }
        let hub = self.hub.read(cx);
        let shown = self
            .request
            .and_then(|at| self.requests.get(at))
            .filter(|_| !self.shows_run && !self.shows_mcp);
        if let Some(request) = shown {
            let request = request.read(cx);
            let mut node = Node::new("request").id("api.request").text(&request.name());
            if request.is_unsaved(cx) {
                node = node.state("unsaved");
            }
            nodes.push(node);
            if let Some(result) = hub.results.get(&request.path) {
                let words = match (&result.response, &result.error) {
                    (Some(response), _) => format!(
                        "{} {}",
                        response.status,
                        overterm_api::response::status_text(response.status)
                    ),
                    (None, Some(error)) => error.clone(),
                    (None, None) => "No response".into(),
                };
                nodes.push(Node::new("status").id("api.status").text(&words));
                let passed = result.passed();
                let tests = result.tests.len();
                if tests > 0 {
                    nodes.push(
                        Node::new("tests")
                            .id("api.tests")
                            .text(&format!("{passed}/{tests} passed")),
                    );
                }
            }
            if hub.is_sending(&request.path) {
                nodes.push(Node::new("status").id("api.sending").text("Sending"));
            }
            nodes.extend(request.nodes(cx));
        }
        if let Some(collection) = self.collection()
            && let Some(mock) = hub.mock(&collection.root)
        {
            nodes.push(Node::new("strip").id("api.mock").text(&mock.title()));
            nodes.push(Node::new("said").id("api.mock.summary").text(&mock.summary()));
            nodes.push(
                Node::new("button").id("api.mock.log").text(&format!("Log ({})", mock.log.len())),
            );
        }
        for (at, server) in hub.mcp.servers.iter().enumerate() {
            let state = hub.mcp.state(&server.id());
            let text = format!("{} · {} · {}", server.name, server.source.title(), state.word());
            nodes.push(Node::new("row").id(&format!("api.mcp.server.{at}")).text(&text));
        }
        if self.shows_mcp
            && let Some(server) = hub.mcp.picked()
        {
            let state = hub.mcp.state(&server.id());
            let words = match &state {
                State::Failed(why) | State::SignIn(why) => format!("{}: {why}", state.word()),
                other => other.word().to_owned(),
            };
            nodes.push(Node::new("status").id("api.mcp.state").text(&words));
            let shown = &hub.mcp.shown;
            for (at, tool) in shown.tools.iter().enumerate() {
                let mut node = Node::new("row").id(&format!("api.mcp.tool.{at}")).text(&tool.name);
                if shown.picked_tool.as_deref() == Some(tool.name.as_str()) {
                    node = node.state("selected");
                }
                nodes.push(node);
            }
            if !shown.problems.is_empty() {
                nodes.push(
                    Node::new("problem").id("api.mcp.problems").text(&shown.problems.join(" ")),
                );
            }
            if let Some(outcome) = &shown.outcome {
                let parts: Vec<String> = overterm_api_script::mcp_inspect::parts(&outcome.value)
                    .into_iter()
                    .map(|it| match it {
                        overterm_api_script::mcp_inspect::Part::Text(text) => text,
                        overterm_api_script::mcp_inspect::Part::Image { mime_type, .. } => {
                            format!("an image, {mime_type}")
                        }
                        overterm_api_script::mcp_inspect::Part::Json(value) => {
                            overterm_api_script::mcp_inspect::pretty(&value)
                        }
                    })
                    .collect();
                nodes.push(Node::new("result").id("api.mcp.outcome").text(&parts.join("\n")));
            }
            let log = hub.mcp.logs.get(&server.id()).map_or(0, Vec::len);
            nodes.push(Node::new("said").id("api.mcp.log").text(&format!("{log} messages")));
            if matches!(state, State::SignIn(_)) {
                let signing = hub.mcp.signing_in.is_some();
                let words = if signing { "Signing In…" } else { "Sign In" };
                nodes.push(Node::new("button").id("api.mcp.signin").text(words));
            }
            if let Some(said) = hub.mcp.auth_summary.get(&server.id()) {
                nodes.push(Node::new("said").id("api.mcp.signed").text(said));
                nodes.push(Node::new("button").id("api.mcp.signout").text("Sign Out"));
            }
            if let Some(view) = &self.mcp_view {
                self.mcp_nodes(view.read(cx), &mut nodes, cx);
            }
        }
        nodes
    }

    /// The inspector's forms, its requests and roots.
    fn mcp_nodes(&self, view: &McpView, nodes: &mut Vec<Node>, cx: &gpui::App) {
        let hub = self.hub.read(cx);
        let tab = match hub.mcp.tab {
            Tab::Tools => "tools",
            Tab::Resources => "resources",
            Tab::Prompts => "prompts",
            Tab::Server => "server",
            Tab::Log => "log",
        };
        nodes.push(Node::new("tab").id("api.mcp.tab").text(tab));
        if let Some(form) = view.form.as_ref().filter(|_| hub.mcp.tab == Tab::Tools) {
            let values = ArgumentForm::values(&view.arguments.read(cx).text().to_string());
            for (field, _) in &form.fields {
                let mut node = Node::new("field")
                    .id(&format!("api.mcp.form.{}", field.name))
                    .text(&ArgumentForm::display(values.get(&field.name)));
                if field.required {
                    node = node.state("required");
                }
                if view.shows_json {
                    node = node.state("hidden");
                }
                nodes.push(node);
            }
            let words = if view.shows_json { "Form" } else { "JSON" };
            nodes.push(Node::new("button").id("api.mcp.json").text(words));
        }
        if hub.mcp.tab != Tab::Server {
            return;
        }
        let roots = hub.mcp.picked_roots();
        let uris: Vec<&str> = roots.iter().map(|it| it.uri.as_str()).collect();
        nodes.push(Node::new("list").id("api.mcp.roots").text(&uris.join(" ")));
        for (at, request) in hub.mcp.server_requests().iter().enumerate() {
            let status = match &request.status {
                Status::Waiting => "waiting".to_owned(),
                Status::Answered(_) => "answered".to_owned(),
                Status::Ended(why) => why.clone(),
            };
            let mut node = Node::new("row")
                .id(&format!("api.mcp.request.{at}"))
                .text(&format!("{} · {status}", request.method));
            if hub.mcp.picked_request == Some(at) {
                node = node.state("selected");
            }
            nodes.push(node);
        }
        for (method, params) in hub
            .mcp
            .notices
            .get(hub.mcp.selected.as_deref().unwrap_or_default())
            .into_iter()
            .flatten()
        {
            let said =
                params["data"].as_str().map(str::to_owned).unwrap_or_else(|| params.to_string());
            nodes.push(Node::new("said").id("api.mcp.notice").text(&format!("{method} {said}")));
        }
        if let Some(elicit) = &view.elicit {
            nodes.push(Node::new("form").id("api.mcp.elicit").text(&elicit.form.message));
            let values = view.elicitation_values(cx);
            for field in &elicit.form.fields {
                let mut node = Node::new("field")
                    .id(&format!("api.mcp.elicit.field.{}", field.name))
                    .text(&match values.get(&field.name) {
                        Some(Value::String(text)) => text.clone(),
                        Some(Value::Null) | None => String::new(),
                        Some(other) => other.to_string(),
                    });
                if field.required {
                    node = node.state("required");
                }
                nodes.push(node);
            }
            if !hub.mcp.elicitation_problems.is_empty() {
                let said = hub.mcp.elicitation_problems.join(" ");
                nodes.push(Node::new("problem").id("api.mcp.elicit.problems").text(&said));
            }
        }
        if let Some(sampling) = &view.sampling {
            let said: Vec<String> = sampling
                .request
                .messages
                .iter()
                .map(|(role, text)| format!("{role}: {text}"))
                .collect();
            nodes.push(Node::new("form").id("api.mcp.sampling").text(&said.join("\n")));
            let model = sampling.model.read(cx).text();
            nodes.push(Node::new("field").id("api.mcp.sampling.model").text(model));
            let reply = sampling.text.read(cx).text();
            nodes.push(Node::new("field").id("api.mcp.sampling.text").text(reply));
        }
    }

    /// The inspector's own presses; None when none of them has that id.
    fn press_mcp(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Result<(), String>> {
        let rest = id.strip_prefix("api.mcp.")?;
        let view = self.mcp_view.clone()?;
        let focus = |field: &gpui::Entity<overterm_field::Field>,
                     window: &mut Window,
                     cx: &mut Context<Self>| {
            let handle = field.read(cx).focus_handle(cx);
            window.focus(&handle, cx);
        };
        if let Some(tab) = rest.strip_prefix("tab.") {
            let tab = match tab {
                "tools" => Tab::Tools,
                "resources" => Tab::Resources,
                "prompts" => Tab::Prompts,
                "server" => Tab::Server,
                "log" => Tab::Log,
                _ => return None,
            };
            self.hub.update(cx, |it, cx| {
                it.mcp.tab = tab;
                cx.notify();
            });
            return Some(Ok(()));
        }
        if let Some(name) = rest.strip_prefix("form.") {
            let field =
                view.read(cx).form.as_ref()?.fields.iter().find(|it| it.0.name == name).cloned()?;
            match (&field.0.kind, field.1) {
                (_, Some(entity)) => focus(&entity, window, cx),
                (Kind::Boolean, None) => {
                    let text = view.read(cx).arguments.read(cx).text().to_string();
                    let is_on = ArgumentForm::values(&text).get(name) == Some(&Value::Bool(true));
                    let typed = if is_on { "false" } else { "true" };
                    view.update(cx, |it, cx| it.set_argument(&field.0, typed, window, cx));
                }
                _ => return Some(Err("a choice is pressed by its value".into())),
            }
            return Some(Ok(()));
        }
        if let Some(at) = rest.strip_prefix("request.") {
            let at: usize = at.parse().ok()?;
            self.hub.update(cx, |it, cx| {
                it.mcp.picked_request = Some(at);
                it.mcp.elicitation_problems.clear();
                cx.notify();
            });
            return Some(Ok(()));
        }
        if let Some(name) = rest.strip_prefix("elicit.field.") {
            let entity = view.read(cx).elicit.as_ref()?.fields.get(name).cloned()?;
            focus(&entity, window, cx);
            return Some(Ok(()));
        }
        match rest {
            "json" => view.update(cx, |it, cx| it.toggle_json(cx)),
            "signin" => view.update(cx, |it, cx| it.sign_in(cx)),
            "signout" => {
                let server = self.hub.read(cx).mcp.selected.clone()?;
                self.hub.update(cx, |it, cx| it.sign_out_mcp(&server, cx));
            }
            "elicit.accept" => view.update(cx, |it, cx| it.accept_elicitation(cx)),
            "elicit.decline" => {
                let at = view.read(cx).elicit.as_ref()?.at;
                self.hub.update(cx, |it, cx| it.decline_mcp(at, cx));
            }
            "sampling.model" => {
                let entity = view.read(cx).sampling.as_ref()?.model.clone();
                focus(&entity, window, cx);
            }
            "sampling.text" => {
                let entity = view.read(cx).sampling.as_ref()?.text.clone();
                focus(&entity, window, cx);
            }
            "sampling.reply" => view.update(cx, |it, cx| it.reply_sampling(cx)),
            "sampling.decline" => {
                let at = view.read(cx).sampling.as_ref()?.at;
                self.hub.update(cx, |it, cx| it.decline_mcp(at, cx));
            }
            "roots.checkout" => {
                let checkout = self.hub.read(cx).mcp.checkout()?.to_owned();
                let root = overterm_api_script::mcp::Root::folder(&checkout);
                self.hub.update(cx, |it, cx| it.add_mcp_root(root, cx));
            }
            _ => return None,
        }
        Some(Ok(()))
    }

    /// A node pressed; None when none of the page's has that id.
    pub fn press_node(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Result<(), String>> {
        let top = self.top.clone();
        if let Some(line) = self
            .lines
            .iter()
            .find(|it| row_id(top.as_deref(), &it.node) == id)
            .map(|it| it.node.clone())
        {
            self.listing.chosen.one(line.clone());
            match &line {
                Line::Request(path) => {
                    let path = path.clone();
                    self.open(&path, window, cx);
                }
                other => self.toggle(other, cx),
            }
            return Some(Ok(()));
        }
        if id == "api.environments" {
            let collection = self.collection()?.clone();
            let entries = self.environment_entries(&collection, cx);
            let page = cx.weak_entity();
            window.defer(cx, move |window, cx| {
                let _ = page.update(cx, |it, cx| {
                    it.open_menu(entries, gpui::Point::default(), window, cx);
                });
            });
            return Some(Ok(()));
        }
        if let Some(rest) = id.strip_prefix("api.menu.") {
            let wanted = format!("api.row.{rest}");
            let line = self.lines.iter().find(|it| row_id(top.as_deref(), &it.node) == wanted)?;
            let node = line.node.clone();
            self.listing.chosen.one(node.clone());
            let entries = self.verbs(&node, cx);
            // The window is busy with the press: the menu once it is done.
            let page = cx.weak_entity();
            window.defer(cx, move |window, cx| {
                let _ = page.update(cx, |it, cx| {
                    it.open_menu(entries, gpui::Point::default(), window, cx);
                });
            });
            return Some(Ok(()));
        }
        let shown = self.request.and_then(|at| self.requests.get(at)).cloned();
        if let Some(request) = shown.clone().filter(|_| !self.shows_run && !self.shows_mcp)
            && let Some(pressed) = request.update(cx, |it, cx| it.press_node(id, window, cx))
        {
            return Some(pressed);
        }
        match id {
            "api.send" => {
                let request = shown?;
                // A send may ask first, over the window that is busy with
                // the press now.
                window.defer(cx, move |window, cx| {
                    request.update(cx, |it, cx| it.send(window, cx));
                });
                return Some(Ok(()));
            }
            "api.save" => {
                let request = shown?;
                request.update(cx, |it, cx| it.save(window, cx));
                return Some(Ok(()));
            }
            "api.mock.use" => {
                let root = self.collection()?.root.clone();
                let variable = self.hub.read(cx).mock(&root)?.variable.clone();
                self.hub.update(cx, |it, cx| it.use_mock(&root, &variable, None, cx));
                return Some(Ok(()));
            }
            "api.mock.stop" => {
                let root = self.collection()?.root.clone();
                self.hub.update(cx, |it, cx| it.stop_mock(&root, cx));
                return Some(Ok(()));
            }
            "api.mcp.call" => {
                let view = self.mcp_view.clone()?;
                view.update(cx, |it, cx| it.call_tool(cx));
                return Some(Ok(()));
            }
            _ => {}
        }
        if let Some(at) = id.strip_prefix("api.open.") {
            let (at, close) = match at.strip_suffix(".close") {
                Some(at) => (at, true),
                None => (at, false),
            };
            let at: usize = at.parse().ok()?;
            let path = self.requests.get(at)?.read(cx).path.clone();
            if close {
                // Closing may ask first, over the window busy with the press.
                let page = cx.weak_entity();
                window.defer(cx, move |window, cx| {
                    let _ = page.update(cx, |it, cx| it.close_request(at, window, cx));
                });
            } else {
                self.open(&path, window, cx);
            }
            return Some(Ok(()));
        }
        if let Some(name) = id.strip_prefix("api.environment.") {
            let collection = self.collection()?;
            let root = collection.root.clone();
            let name = (name != "none").then(|| name.to_owned());
            if name
                .as_ref()
                .is_some_and(|name| !collection.environments.iter().any(|it| it.name == *name))
            {
                return None;
            }
            self.hub.update(cx, |it, cx| it.pick(&root, name, cx));
            return Some(Ok(()));
        }
        if let Some(pressed) = self.press_mcp(id, window, cx) {
            return Some(pressed);
        }
        if let Some(at) = id.strip_prefix("api.mcp.server.") {
            let at: usize = at.parse().ok()?;
            let server = self.hub.read(cx).mcp.servers.get(at)?.id();
            self.open_mcp(&server, window, cx);
            return Some(Ok(()));
        }
        if let Some(at) = id.strip_prefix("api.mcp.tool.") {
            let at: usize = at.parse().ok()?;
            let name = self.hub.read(cx).mcp.shown.tools.get(at)?.name.clone();
            let view = self.mcp_view.clone()?;
            view.update(cx, |it, cx| it.pick_tool(&name, window, cx));
            return Some(Ok(()));
        }
        None
    }
}
