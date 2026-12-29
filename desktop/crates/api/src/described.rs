//! The page as a scenario reads and presses it (`Panel::nodes`,
//! `Panel::press`; `overterm-e2e`): the tree's lines, the request shown and
//! what came back, the mock's strip, the MCP servers and the one inspected —
//! never a secret. A press does what a click on it does.

use std::path::Path;

use gpui::{Context, Window};
use overterm_e2e::Node;
use overterm_resource_list::Lists as _;

use crate::mcp::State;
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
        }
        nodes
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
        match id {
            "api.send" => {
                let request = shown?;
                request.update(cx, |it, cx| it.send(window, cx));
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
