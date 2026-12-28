//! The page as a window has it.

use std::rc::Rc;

use gpui::{AnyView, App, Context, Entity, FocusHandle, Window, prelude::*};
use overterm_window::{About, ChromeTheme, Front, Icon, Panel, Stands, Workspace};

use crate::clusters::Clusters;
use crate::page::Page;

pub static KUBERNETES: About = About {
    id: "kubernetes",
    name: "Kubernetes",
    icon: Icon::KUBERNETES,
    key: Some(("alt-cmd-j", "ctrl-shift-x j")),
    stands: Stands::Over,
    commands: &[],
};

/// Types a line into a new terminal, for the person to run.
pub type Types = Rc<dyn Fn(&mut Workspace, String, &mut Window, &mut Context<Workspace>)>;

pub struct Kubernetes(pub(crate) Entity<Page>);

impl Kubernetes {
    pub fn new(
        clusters: Entity<Clusters>,
        types: Types,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Self {
        let workspace = cx.weak_entity();
        Self(cx.new(|cx| Page::new(clusters, workspace, types, window, cx)))
    }
}

impl Panel for Kubernetes {
    fn about(&self) -> &'static About {
        &KUBERNETES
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

    /// It is about a cluster, whatever tab is in front.
    fn look_at(&self, _: &Front, _: &mut Window, _: &mut App) {}

    fn apply(&self, theme: &ChromeTheme, cx: &mut App) {
        self.0.update(cx, |it, cx| it.apply(theme, cx));
    }
}
