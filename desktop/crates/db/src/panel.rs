//! The page as a window has it.

use gpui::{AnyView, App, Context, Entity, FocusHandle, Task, Window, prelude::*};
use overterm_window::{About, ChromeTheme, Front, Icon, Panel, Row, RowKind, Stands, Workspace};

use crate::hub::Databases;
use crate::page::DatabasePage;

pub static DATABASE: About = About {
    id: "database",
    name: "Databases",
    icon: Icon::DATABASE,
    key: Some(("alt-cmd-b", "ctrl-shift-x b")),
    stands: Stands::Over,
    commands: &[],
};

pub struct DatabasePanel(pub(crate) Entity<DatabasePage>);

/// A connection found elsewhere — a database container's — on the page: the
/// saved one that is the same, connected, else the form filled in, for Save.
pub fn open_found(found: overterm_database::guess::Guess, window: &mut Window, cx: &mut App) {
    window.defer(cx, move |window, cx| {
        let Some(workspace) = window.root::<Workspace>().flatten() else { return };
        let view = workspace.update(cx, |it, cx| it.show_page(DATABASE.id, window, cx));
        if let Some(page) = view.and_then(|it| it.downcast::<DatabasePage>().ok()) {
            page.update(cx, |page, cx| page.open_found(found, window, cx));
        }
    });
}

/// The connection the page's keyboard is on in `workspace` — a connection, or a part of
/// one —: what a checkout's working set keeps of the databases.
pub fn chosen_connection(workspace: &Workspace, cx: &App) -> Option<String> {
    let page = workspace.view_of(DATABASE.id)?.downcast::<DatabasePage>().ok()?;
    page.read(cx).chosen()?.connection().map(str::to_owned)
}

/// The page shown, the saved connection of this id chosen on it — neither connected nor
/// run.
pub fn show_connection(id: String, window: &mut Window, cx: &mut App) {
    on_page(window, cx, move |page, _, cx| {
        if page.connection(&id, cx).is_some() {
            page.listing.chosen.one(crate::tree::Node::Connection(id));
            page.make(cx);
        }
    });
}

/// A trace read in the console of the saved Tempo connection of this id.
pub fn open_trace(connection: String, trace: String, window: &mut Window, cx: &mut App) {
    on_page(window, cx, move |page, window, cx| {
        if let Some(connection) = page.connection(&connection, cx) {
            page.console_of(&connection, Some(trace), window, cx);
        }
    });
}

/// The page shown in the window, then `then` done on it.
fn on_page(
    window: &mut Window,
    cx: &mut App,
    then: impl FnOnce(&mut DatabasePage, &mut Window, &mut Context<DatabasePage>) + 'static,
) {
    window.defer(cx, move |window, cx| {
        let Some(workspace) = window.root::<Workspace>().flatten() else { return };
        let view = workspace.update(cx, |it, cx| it.show_page(DATABASE.id, window, cx));
        if let Some(page) = view.and_then(|it| it.downcast::<DatabasePage>().ok()) {
            page.update(cx, |page, cx| then(page, window, cx));
        }
    });
}

impl DatabasePanel {
    pub fn new(hub: Entity<Databases>, window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let workspace = cx.weak_entity();
        Self(cx.new(|cx| DatabasePage::new(hub, workspace, window, cx)))
    }
}

impl Panel for DatabasePanel {
    fn about(&self) -> &'static About {
        &DATABASE
    }

    fn view(&self) -> AnyView {
        self.0.clone().into()
    }

    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.0.read(cx).focus.clone()
    }

    fn set_shown(&self, shown: bool, _: &mut Window, cx: &mut App) {
        self.0.update(cx, |it, cx| it.set_shown(shown, cx));
    }

    /// It is about the saved connections; the tab in front's checkout puts
    /// its own stacks' databases first in Found Here.
    fn look_at(&self, front: &Front, _: &mut Window, cx: &mut App) {
        let directory = front.directory.clone();
        self.0.update(cx, |it, cx| it.look_at_folder(directory, cx));
    }

    fn apply(&self, theme: &ChromeTheme, cx: &mut App) {
        self.0.update(cx, |it, cx| it.apply(theme, cx));
    }

    /// A console on each connection, and each saved query — put in its
    /// connection's console, not run —, to go to from ⌘K.
    fn rows(&self, _: &Front, cx: &mut App) -> Option<Task<Vec<Row>>> {
        let hub = self.0.read(cx).hub.read(cx);
        let connections = hub.connections();
        let saved = hub.kept.saved.clone();
        let mut rows = Vec::new();
        for connection in &connections {
            let id = connection.id.clone();
            let title = format!("New Console on {}", connection.name);
            rows.push(
                Row::new(
                    RowKind::Command,
                    format!("database.console.{id}"),
                    title,
                    move |window, cx| {
                        let id = id.clone();
                        on_page(window, cx, move |page, window, cx| {
                            if let Some(connection) = page.connection(&id, cx) {
                                page.console_of(&connection, None, window, cx);
                            }
                        });
                    },
                )
                .detail(connection.kind.title()),
            );
        }
        for query in saved {
            let Some(connection) = connections.iter().find(|it| it.id == query.connection) else {
                continue;
            };
            let node = crate::tree::Node::Query(connection.id.clone(), query.id.clone());
            let row = Row::new(
                RowKind::Command,
                format!("database.query.{}", query.id),
                query.name.clone(),
                move |window, cx| {
                    let node = node.clone();
                    on_page(window, cx, move |page, window, cx| {
                        page.use_query(&node, false, window, cx);
                    });
                },
            );
            rows.push(row.detail(format!("Saved query · {}", connection.name)));
        }
        Some(Task::ready(rows))
    }

    fn nodes(&self, cx: &App) -> Vec<overterm_e2e::Node> {
        self.0.read(cx).nodes(cx)
    }

    fn press(&self, id: &str, window: &mut Window, cx: &mut App) -> Option<Result<(), String>> {
        self.0.update(cx, |it, cx| it.press_node(id, window, cx))
    }
}
