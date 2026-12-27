//! The page as a window has it.

use std::rc::Rc;

use gpui::{AnyView, App, Context, Entity, FocusHandle, Window, prelude::*};
use overterm_info::Readings;
use overterm_window::{About, ChromeTheme, Front, Icon, Panel, Stands, Workspace};

use crate::page::{ActivityPage, Wishes};

pub static ACTIVITY: About = About {
    id: "activity",
    name: "Activity",
    icon: Icon::ACTIVITY,
    key: Some(("alt-cmd-a", "ctrl-shift-x a")),
    stands: Stands::Over,
};

pub struct Activity(pub(crate) Entity<ActivityPage>);

impl Activity {
    /// `wishes` is asked whenever the page comes on screen.
    pub fn new(
        readings: Entity<Readings>,
        wishes: impl Fn(&App) -> Wishes + 'static,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Self {
        let workspace = cx.weak_entity();
        Self(cx.new(|cx| ActivityPage::new(readings, workspace, Rc::new(wishes), window, cx)))
    }
}

impl Panel for Activity {
    fn about(&self) -> &'static About {
        &ACTIVITY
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

    /// The page is about the computer, whatever is in front.
    fn look_at(&self, _: &Front, _: &mut Window, _: &mut App) {}

    fn apply(&self, theme: &ChromeTheme, cx: &mut App) {
        self.0.update(cx, |it, cx| it.apply(theme, cx));
    }
}
