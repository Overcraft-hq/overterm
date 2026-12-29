//! The page as a window has it.

use gpui::{AnyView, App, Context, Entity, FocusHandle, Window, prelude::*};
use overterm_window::{About, ChromeTheme, Front, Icon, Panel, Stands, Workspace};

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

    fn nodes(&self, cx: &App) -> Vec<overterm_e2e::Node> {
        self.0.read(cx).nodes(cx)
    }

    fn press(&self, id: &str, window: &mut Window, cx: &mut App) -> Option<Result<(), String>> {
        self.0.update(cx, |it, cx| it.press_node(id, window, cx))
    }
}
