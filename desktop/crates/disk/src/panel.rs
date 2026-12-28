//! The page as a window has it.

use std::rc::Rc;

use gpui::{AnyView, App, Context, Entity, FocusHandle, Window, prelude::*};
use overterm_window::{About, ChromeTheme, Front, Icon, Panel, Stands, Workspace};

use crate::hands::Hands;
use crate::page::{DiskPage, Wishes};
use crate::reads::Reads;

pub static DISK: About = About {
    id: "disk",
    name: "Disk",
    icon: Icon::DISK,
    key: Some(("alt-cmd-v", "ctrl-shift-x v")),
    stands: Stands::Over,
    commands: &[],
};

pub struct Disk(pub(crate) Entity<DiskPage>);

impl Disk {
    /// `wishes` is asked whenever the page comes on screen.
    pub fn new(
        reads: Reads,
        hands: impl Hands,
        wishes: impl Fn(&App) -> Wishes + 'static,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Self {
        let workspace = cx.weak_entity();
        Self(
            cx.new(|cx| {
                DiskPage::new(reads, Rc::new(hands), workspace, Rc::new(wishes), window, cx)
            }),
        )
    }
}

impl Panel for Disk {
    fn about(&self) -> &'static About {
        &DISK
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

    /// Another tab is in front: the Tab rung is about its checkout.
    fn look_at(&self, _: &Front, _: &mut Window, cx: &mut App) {
        self.0.update(cx, |it, cx| it.gather(cx));
    }

    fn apply(&self, theme: &ChromeTheme, cx: &mut App) {
        self.0.update(cx, |it, cx| it.apply(theme, cx));
    }

    fn run(&self, _: &'static str, _: &mut Window, _: &mut App) {}
}
