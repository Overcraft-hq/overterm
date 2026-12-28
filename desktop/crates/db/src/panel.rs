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

    /// It is about the saved connections, whatever tab is in front.
    fn look_at(&self, _: &Front, _: &mut Window, _: &mut App) {}

    fn apply(&self, theme: &ChromeTheme, cx: &mut App) {
        self.0.update(cx, |it, cx| it.apply(theme, cx));
    }
}
