//! The page as a window has it.

use std::path::PathBuf;
use std::rc::Rc;

use gpui::{AnyView, App, Context, Entity, FocusHandle, Window, prelude::*};
use overterm_terminal::TerminalPane;
use overterm_window::{About, ChromeTheme, Front, Icon, Panel, Stands, Workspace};

use crate::hub::Docker;
use crate::page::DockerPage;

pub static DOCKER: About = About {
    id: "docker",
    name: "Docker",
    icon: Icon::DOCKER,
    key: Some(("alt-cmd-p", "ctrl-shift-x p")),
    stands: Stands::Over,
    commands: &[],
};

/// A line for the person to run, in a new terminal tab where `folder` says
/// (else at home). Never run here: typed, for Return.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Typed {
    pub line: String,
    pub folder: Option<PathBuf>,
}

/// Opens a tab and types there.
pub type Types = Rc<dyn Fn(&mut Workspace, Typed, &mut Window, &mut Context<Workspace>)>;

/// Opens a terminal of the window's in no tab and runs the line in it once its
/// shell waits: a container's shell in the detail, which the person asked for
/// (`Workspace::loose_terminal`).
pub type Shells = Rc<
    dyn Fn(
        &mut Workspace,
        Typed,
        &mut Window,
        &mut Context<Workspace>,
    ) -> Result<Entity<TerminalPane>, String>,
>;

pub struct DockerPanel(pub(crate) Entity<DockerPage>);

impl DockerPanel {
    pub fn new(
        hub: Entity<Docker>,
        types: Types,
        shells: Shells,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Self {
        let workspace = cx.weak_entity();
        Self(cx.new(|cx| DockerPage::new(hub, workspace, types, shells, window, cx)))
    }
}

impl Panel for DockerPanel {
    fn about(&self) -> &'static About {
        &DOCKER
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

    /// It is about the engine; the tab in front's checkout says which stack
    /// it shows before it runs.
    fn look_at(&self, front: &Front, _: &mut Window, cx: &mut App) {
        let directory = front.directory.clone();
        self.0.update(cx, |it, cx| it.look_at_folder(directory, cx));
    }

    fn apply(&self, theme: &ChromeTheme, cx: &mut App) {
        self.0.update(cx, |it, cx| it.apply(theme, cx));
    }
}
