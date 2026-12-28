//! The page as a window has it.

use gpui::{AnyView, App, Context, Entity, FocusHandle, Window, prelude::*};
use overterm_window::{About, ChromeTheme, Front, Icon, Panel, Stands, Workspace};

use crate::hub::Apis;
use crate::page::ApiPage;

pub static API: About = About {
    id: "api",
    name: "API Client",
    icon: Icon::API,
    key: Some(("alt-cmd-r", "ctrl-shift-x r")),
    stands: Stands::Over,
    commands: &[],
};

pub struct ApiPanel(pub(crate) Entity<ApiPage>);

impl ApiPanel {
    pub fn new(hub: Entity<Apis>, window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let workspace = cx.weak_entity();
        Self(cx.new(|cx| ApiPage::new(hub, workspace, window, cx)))
    }
}

impl Panel for ApiPanel {
    fn about(&self) -> &'static About {
        &API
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

    /// The collections are the checkout's of the tab in front.
    fn look_at(&self, front: &Front, _: &mut Window, cx: &mut App) {
        self.0.update(cx, |it, cx| it.look_at(front, cx));
    }

    fn apply(&self, theme: &ChromeTheme, cx: &mut App) {
        self.0.update(cx, |it, cx| it.apply(theme, cx));
    }
}
