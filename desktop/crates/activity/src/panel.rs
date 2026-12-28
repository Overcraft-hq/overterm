//! The page as a window has it.

use std::rc::Rc;

use gpui::{AnyView, App, Context, Entity, FocusHandle, Task, Window, prelude::*};
use overterm_activity::page::Section;
use overterm_window::{
    About, ChromeTheme, Front, Icon, Panel, PanelCommand, Row, Stands, Workspace,
};

use crate::links;
use crate::listening;
use crate::page::{ActivityPage, Wishes};
use crate::reads::Reads;
use crate::watching::WaitsFor;

pub static ACTIVITY: About = About {
    id: "activity",
    name: "Activity",
    icon: Icon::ACTIVITY,
    key: Some(("alt-cmd-a", "ctrl-shift-x a")),
    stands: Stands::Over,
    commands: &[
        PanelCommand {
            id: SWITCH,
            title: "Activity Switcher",
            key: Some(("ctrl-cmd-a", "ctrl-shift-g a")),
        },
        PanelCommand { id: LISTENING, title: "Activity: Listening", key: None },
        PanelCommand { id: FREE, title: "Free a Port…", key: None },
        PanelCommand { id: LISTENS, title: "Tell Me When a Port Listens…", key: None },
        PanelCommand { id: OPENS, title: "Open a Port When It Listens…", key: None },
        PanelCommand { id: FREES, title: "Tell Me When a Port Is Free…", key: None },
    ],
};

const SWITCH: &str = "activity.switch";
const FREE: &str = "activity.freePort";
const LISTENING: &str = "activity.listening";
const LISTENS: &str = "activity.watchListens";
const OPENS: &str = "activity.watchOpens";
const FREES: &str = "activity.watchFrees";

pub struct Activity(pub(crate) Entity<ActivityPage>);

impl Activity {
    /// `wishes` is asked whenever the page comes on screen.
    pub fn new(
        reads: Reads,
        wishes: impl Fn(&App) -> Wishes + 'static,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Self {
        let workspace = cx.weak_entity();
        Self(cx.new(|cx| ActivityPage::new(reads, workspace, Rc::new(wishes), window, cx)))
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

    fn rows(&self, _: &Front, cx: &mut App) -> Option<Task<Vec<Row>>> {
        let page = self.0.read(cx);
        let (reads, wishes) = (page.reads.clone(), (page.wishes)(cx));
        wishes.is_on.then(|| listening::ports(&reads, wishes.others, cx))
    }

    fn run(&self, command: &'static str, window: &mut Window, cx: &mut App) {
        match command {
            LISTENING => links::on_page(window, cx, |page, cx| page.go(Section::Listening, cx)),
            SWITCH | FREE => self.0.update(cx, |it, cx| it.switch(command == FREE, window, cx)),
            _ => {
                let what = match command {
                    LISTENS => WaitsFor::Listens,
                    OPENS => WaitsFor::Opens,
                    FREES => WaitsFor::Frees,
                    _ => return,
                };
                self.0.update(cx, |it, cx| it.wait_for_a_port(what, window, cx));
            }
        }
    }
}
