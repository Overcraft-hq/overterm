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
//! section as its line in the side.

use gpui::{App, Context, Window};
use overterm_e2e::Node;

use crate::page::DockerPage;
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
        nodes
    }

    /// A row or a section pressed; None when none has that id.
    pub fn press_node(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Result<(), String>> {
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
