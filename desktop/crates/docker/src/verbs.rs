//! What can be done to the rows that are chosen: one list, for the right-click
//! menu and the detail's buttons.

use gpui::{App, Context, KeyDownEvent, Window};
use overterm_docker::commands;
use overterm_docker::models::{ContainerState, ContainerSummary};
use overterm_resource_list::typed;
use overterm_window::{Entry, MenuItem};

use crate::page::DockerPage;
use crate::panel::Typed;
use crate::rows::{Name, Row};

/// The selection's keys, for the sheet.
pub const KEYS_OF_THE_ROW: &[(&str, &str)] =
    &[("e", "A shell in it, in a terminal tab"), ("t", "Follow its logs in a terminal tab")];

/// What is typed into a new tab for a container, for Return.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    Shell,
    FollowLogs,
}

impl DockerPage {
    /// A verb's key: whether it was one.
    pub(crate) fn verb_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let line = match typed(event) {
            Some("e") => Line::Shell,
            Some("t") => Line::FollowLogs,
            _ => return false,
        };
        self.type_for(line, window, cx);
        true
    }

    /// The container that leads the selection, or the detail's.
    pub(crate) fn lead_container(&self, cx: &App) -> Option<ContainerSummary> {
        let lead = self.part().listing.chosen.lead().cloned().or_else(|| self.opened.clone());
        let Some(Name::Container(id)) = lead else { return None };
        self.hub.read(cx).snapshot.containers.iter().find(|it| it.id == id).cloned()
    }

    /// A shell in the container, or its log followed, typed into a new tab for
    /// the person to run: the page runs no `docker` itself.
    pub(crate) fn type_for(&mut self, line: Line, window: &mut Window, cx: &mut Context<Self>) {
        let Some(container) = self.lead_container(cx) else {
            let sign = if line == Line::Shell { "e" } else { "t" };
            return self.refuse(format!("{sign} is a container's: select one"), cx);
        };
        if line == Line::Shell && container.container_state() != ContainerState::Running {
            return self.refuse(
                format!("{} isn't running: a shell needs it running", container.name()),
                cx,
            );
        }
        let endpoint = self.hub.read(cx).snapshot.endpoint.clone();
        let words = match line {
            Line::Shell => commands::shell(&container, endpoint.as_ref()),
            Line::FollowLogs => commands::follow_logs(&container, endpoint.as_ref()),
        };
        let folder = container.compose_working_dir().map(std::path::PathBuf::from);
        let typed = Typed { line: words, folder };
        let types = self.types.clone();
        let _ = self.window.update(cx, |it, cx| types(it, typed, window, cx));
    }

    /// The menu of the chosen rows, in their order.
    pub(crate) fn verbs_menu(&self, chosen: &[Name], cx: &Context<Self>) -> Vec<Entry> {
        let rows: Vec<&Row> = chosen
            .iter()
            .filter_map(|name| self.rows().iter().find(|it| it.name() == *name))
            .collect();
        let made = self.made(cx);
        let names: Vec<String> =
            rows.iter().map(|it| it.text(crate::rows::Col::Name, &made)).collect();
        let ids: Vec<String> = rows.iter().filter_map(|it| id_of(it)).collect();
        let mut entries = Vec::new();
        let page = cx.weak_entity();
        if !names.is_empty() {
            let (page, text) = (page.clone(), names.join("\n"));
            let title = if names.len() == 1 { "Copy Name" } else { "Copy Names" };
            entries.push(MenuItem::new(title, move |_, cx| copy(&page, text.clone(), cx)).into());
        }
        if !ids.is_empty() {
            let text = ids.join("\n");
            let title = if ids.len() == 1 { "Copy ID" } else { "Copy IDs" };
            entries.push(MenuItem::new(title, move |_, cx| copy(&page, text.clone(), cx)).into());
        }
        entries
    }

    /// Copy, as ⌘C has it: the chosen rows' names.
    pub(crate) fn copy_chosen(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let made = self.made(cx);
        let names: Vec<String> = overterm_resource_list::chosen_names(self)
            .iter()
            .filter_map(|name| self.rows().iter().find(|it| it.name() == *name))
            .map(|it| it.text(crate::rows::Col::Name, &made))
            .collect();
        if !names.is_empty() {
            let _ = self.window.update(cx, |it, cx| it.copy(names.join("\n"), cx));
        }
    }
}

fn id_of(row: &Row) -> Option<String> {
    match row {
        Row::Group(_) => None,
        Row::Container { container, .. } => Some(container.id.clone()),
        Row::Image { image, .. } => Some(image.id.clone()),
        Row::Volume { volume, .. } => Some(volume.name.clone()),
        Row::Network { network, .. } => Some(network.id.clone()),
    }
}

fn copy(page: &gpui::WeakEntity<DockerPage>, text: String, cx: &mut App) {
    let Some(page) = page.upgrade() else { return };
    let window = page.read(cx).window.clone();
    let _ = window.update(cx, |it, cx| it.copy(text, cx));
}
