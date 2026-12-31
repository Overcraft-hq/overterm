//! The page as a scenario reads it and presses it (issue-tracker#188): the
//! engine's line, the sections, the rows of the one shown, what was said.
//!
//! ```text
//! page #page.docker [focused] "Docker"
//!   status #docker.engine "Docker Desktop · API 1.44"
//!   button #docker.section.containers [selected] "Containers"
//!   row #docker.group.shop "shop, 2 of 3 running"
//!   row #docker.container.r1 [selected] "cache, container, running, Up 2 minutes, redis:7"
//! ```
//!
//! A row is pressed as a click on it chooses it, the keyboard on the list; a
//! section as its line in the side. `<row>.add` is a ⌘-click adding it,
//! `<row>.menu` its right-click menu, `<group>.fold` its chevron. The
//! detail's tabs are `docker.tab.<word>`; a project's services
//! `docker.service.<name>`, each verb on its header `….<word>`; its graph's
//! edges `docker.graph`, each node `docker.graph.<service>`; its log
//! `docker.logs`, its events `docker.events`, its inspect `docker.inspect`.
//! The right slot's detail is the same under `docker.slot.`. What the page
//! asks in a sheet of its own (New Volume…, Rename…) is `docker.ask`, its
//! fields `docker.ask.field.<n>`, its button `docker.ask.done`.

use gpui::{App, Context, Window};
use overterm_e2e::Node;

use crate::page::{DockerPage, Tab};
use crate::rows::{Name, Section};

/// A row's id: its kind and what the engine calls it.
pub fn row_id(name: &Name) -> String {
    let (kind, id) = match name {
        Name::Group(id) => ("group", id),
        Name::Container(id) => ("container", id),
        Name::Image(id) => ("image", id),
        Name::Volume(id) => ("volume", id),
        Name::Network(id) => ("network", id),
        Name::Build(id) => ("build", id),
        Name::Model(id) => ("model", id),
        Name::Apple(id) => ("apple", id),
    };
    format!("docker.{kind}.{id}")
}

fn section_id(section: Section) -> String {
    let word = section.title().to_lowercase().replace(' ', "-");
    format!("docker.section.{word}")
}

impl DockerPage {
    fn sections_shown(&self, cx: &App) -> Vec<Section> {
        let has_apple = self.apple_tool(cx).is_some() || self.section == Section::Apple;
        Section::ALL.into_iter().filter(|it| *it != Section::Apple || has_apple).collect()
    }

    /// What it shows now, as text.
    pub fn nodes(&self, cx: &App) -> Vec<Node> {
        let mut nodes =
            vec![Node::new("status").id("docker.engine").text(&self.engine_words(cx).0)];
        for section in self.sections_shown(cx) {
            let node = Node::new("button").id(&section_id(section)).text(section.title());
            nodes.push(if section == self.section { node.state("selected") } else { node });
        }
        let made = self.made(cx);
        let chosen = &self.part().listing.chosen;
        for row in self.rows() {
            let name = row.name();
            let mut node = Node::new("row").id(&row_id(&name)).text(&row.spoken(&made));
            if chosen.contains(&name) {
                node = node.state("selected");
            }
            if self.busy.contains(&name) {
                node = node.state("busy");
            }
            nodes.push(node);
        }
        if let Some(problem) = &self.problem {
            nodes.push(Node::new("problem").id("docker.problem").text(problem));
        }
        if let Some(said) = &self.said {
            nodes.push(Node::new("said").id("docker.said").text(said));
        }
        if let Some(opened) = &self.opened {
            nodes.push(Node::new("detail").id("docker.detail").text(&row_id(opened)));
        }
        if let Some(asked) = &self.asked {
            let sheet = asked.sheet.read(cx);
            let words: Vec<&str> = [Some(sheet.title.as_ref()), sheet.problem.as_deref()]
                .into_iter()
                .flatten()
                .collect();
            let mut node = Node::new("dialog").id("docker.ask").text(&words.join("\n"));
            for at in 0..sheet.fields.len() {
                let field = Node::new("field").id(&format!("docker.ask.field.{at}"));
                node = node.child(field.text(&sheet.text(at, cx)));
            }
            let done = Node::new("button").id("docker.ask.done").text(&sheet.button);
            node = node.child(if sheet.problem.is_some() { done.state("disabled") } else { done });
            nodes.push(node);
        }
        nodes.extend(self.detail_nodes("docker", cx));
        nodes
    }

    /// The detail's tabs, and what its tab shows that a scenario asks of.
    pub(crate) fn detail_nodes(&self, prefix: &str, cx: &App) -> Vec<Node> {
        let Some(opened) = &self.opened else { return Vec::new() };
        let mut nodes = Vec::new();
        for (word, tab) in TABS {
            if tab.is_of(opened) {
                let node = Node::new("button").id(&format!("{prefix}.tab.{word}")).text(word);
                nodes.push(if self.tab == tab { node.state("selected") } else { node });
            }
        }
        if self.tab == Tab::Logs {
            let pane = self.logs.pane.read(cx);
            let lines = pane.feed().lines().len();
            let source = pane.source().map(|it| format!(", {it}")).unwrap_or_default();
            let state = format!("{:?}", pane.following()).to_lowercase();
            let text = format!("{lines} lines, {state}{source}");
            nodes.push(Node::new("log").id(&format!("{prefix}.logs")).text(&text));
        }
        if self.tab == Tab::Inspect {
            let said = match &self.inspect.read {
                Some(Ok(_)) => {
                    let lines: Vec<String> =
                        self.inspect.visible(cx).into_iter().map(|it| it.text).collect();
                    lines.join("\n")
                }
                Some(Err(why)) => why.clone(),
                None => String::new(),
            };
            nodes.push(Node::new("text").id(&format!("{prefix}.inspect")).text(&said));
        }
        let project = self.opened_project(cx);
        if self.tab == Tab::Events {
            let events = &self.hub.read(cx).events;
            let entries = match (&project, opened) {
                (Some(project), _) => events.of_project(&project.name),
                (None, Name::Container(id)) => events.of_container(id),
                _ => Vec::new(),
            };
            let said: Vec<String> = entries.iter().map(|it| it.summary.clone()).collect();
            nodes.push(Node::new("list").id(&format!("{prefix}.events")).text(&said.join("\n")));
        }
        if let Some(project) = project.as_ref().filter(|_| self.tab == Tab::Graph) {
            let graph = self.graph_of(project, cx);
            let edges: Vec<String> =
                graph.edges.iter().map(|it| format!("{} → {}", it.from, it.to)).collect();
            nodes.push(Node::new("group").id(&format!("{prefix}.graph")).text(&edges.join("\n")));
            for it in &graph.nodes {
                let said = if it.ports.is_empty() {
                    format!("{}, {}, column {}", it.name, it.word, it.layer)
                } else {
                    format!(
                        "{}, {}, column {}, {}",
                        it.name,
                        it.word,
                        it.layer,
                        it.ports.join(", ")
                    )
                };
                nodes.push(
                    Node::new("button").id(&format!("{prefix}.graph.{}", it.name)).text(&said),
                );
            }
        }
        if let Some(project) = project.filter(|_| self.tab == Tab::Services) {
            for service in &project.services {
                let id = format!("{prefix}.service.{}", service.name);
                let mut node = Node::new("row").id(&id).text(&service.name);
                if !project.planned {
                    for verb in self.service_verbs(&project, service, cx) {
                        let Some(word) = service_word(&verb.title) else { continue };
                        let button =
                            Node::new("button").id(&format!("{id}.{word}")).text(&verb.title);
                        let button =
                            if verb.refused.is_some() { button.state("disabled") } else { button };
                        node = node.child(button);
                    }
                }
                nodes.push(node);
            }
        }
        nodes
    }

    /// A row or a section pressed; None when none has that id.
    pub fn press_node(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Result<(), String>> {
        if id == "docker.ask.done" {
            let Some(asked) = &self.asked else { return Some(Err("nothing is asked".into())) };
            if let Some(problem) = asked.sheet.read(cx).problem.clone() {
                return Some(Err(problem));
            }
            self.sheet_done(cx);
            return Some(Ok(()));
        }
        if let Some(done) = self.press_detail(id, "docker", window, cx) {
            return Some(done);
        }
        if let Some((row, how)) = id.rsplit_once('.')
            && matches!(how, "add" | "menu" | "fold")
            && let Some(name) =
                self.rows().iter().map(crate::rows::Row::name).find(|it| row_id(it) == row)
        {
            match how {
                "add" => self.part_mut().listing.chosen.toggle(name),
                "fold" => {
                    let Name::Group(group) = &name else { return Some(Err("no group".into())) };
                    let is_open = self.folded.contains(group);
                    self.fold(&group.clone(), is_open, cx);
                }
                _ => {
                    if !self.part().listing.chosen.contains(&name) {
                        self.part_mut().listing.chosen.one(name);
                    }
                    let chosen = overterm_resource_list::chosen_names(self);
                    let entries = self.verbs_menu(&chosen, cx);
                    if entries.is_empty() {
                        return Some(Err("nothing to do to it".into()));
                    }
                    // Pressed from the window's own update: the menu once it is done.
                    let workspace = self.window.clone();
                    window.defer(cx, move |window, cx| {
                        let at = gpui::Point::default();
                        let _ =
                            workspace.update(cx, |it, cx| it.open_menu(entries, at, window, cx));
                    });
                }
            }
            window.focus(&self.focus, cx);
            cx.notify();
            return Some(Ok(()));
        }
        if let Some(section) = self.sections_shown(cx).into_iter().find(|it| section_id(*it) == id)
        {
            self.go(section, window, cx);
            return Some(Ok(()));
        }
        let name = self.rows().iter().map(crate::rows::Row::name).find(|it| row_id(it) == id)?;
        self.part_mut().listing.chosen.one(name);
        window.focus(&self.focus, cx);
        cx.notify();
        Some(Ok(()))
    }
}

/// The detail's tabs, by the word a scenario names them with.
const TABS: [(&str, Tab); 9] = [
    ("overview", Tab::Overview),
    ("logs", Tab::Logs),
    ("services", Tab::Services),
    ("graph", Tab::Graph),
    ("terminal", Tab::Terminal),
    ("files", Tab::Files),
    ("inspect", Tab::Inspect),
    ("events", Tab::Events),
    ("vulnerabilities", Tab::Vulnerabilities),
];

/// A service's verb, by the word its button is pressed with.
fn service_word(title: &str) -> Option<&'static str> {
    Some(match title {
        "Rebuild and Start in a Tab" => "rebuild",
        "Restart" => "restart",
        "Show Its Logs" => "logs",
        "Follow Logs in a Tab" => "follow",
        "Pull in a Tab" => "pull",
        "Run a One-Off in a Tab" => "one-off",
        _ => return None,
    })
}

impl DockerPage {
    /// One of the detail's tabs or a service's verb pressed, under `prefix`.
    pub(crate) fn press_detail(
        &mut self,
        id: &str,
        prefix: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Result<(), String>> {
        let rest = id.strip_prefix(prefix)?.strip_prefix('.')?;
        if let Some(word) = rest.strip_prefix("tab.") {
            let (_, tab) = TABS.into_iter().find(|(it, _)| *it == word)?;
            let opened = self.opened.as_ref()?;
            if !tab.is_of(opened) {
                return Some(Err(format!("{word} isn't a tab of what is open")));
            }
            self.set_tab(tab, cx);
            return Some(Ok(()));
        }
        if let Some(service) = rest.strip_prefix("graph.") {
            let project = self.opened_project(cx)?;
            let found = project.services.iter().find(|it| it.name == service)?;
            let Some(container) = found.containers.iter().find(|it| !it.is_one_off()) else {
                return Some(Err(format!("{service} has no container")));
            };
            self.open_detail(Name::Container(container.id.clone()), cx);
            return Some(Ok(()));
        }
        let (service, word) = rest.strip_prefix("service.")?.rsplit_once('.')?;
        let project = self.opened_project(cx)?;
        let found = project.services.iter().find(|it| it.name == service)?;
        let verbs = self.service_verbs(&project, found, cx);
        let verb = verbs.into_iter().find(|it| service_word(&it.title) == Some(word))?;
        if let Some(why) = verb.refused {
            return Some(Err(why));
        }
        self.run(verb.does, window, cx);
        Some(Ok(()))
    }
}
