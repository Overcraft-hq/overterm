//! The page as a window has it.

use std::path::PathBuf;
use std::rc::Rc;

use gpui::{AnyView, App, Context, Entity, FocusHandle, Window, prelude::*};
use overterm_terminal::TerminalPane;
use overterm_window::{About, ChromeTheme, Front, Icon, Panel, PanelCommand, Stands, Workspace};

use crate::hub::Docker;
use crate::page::DockerPage;

pub static DOCKER: About = About {
    id: "docker",
    name: "Docker",
    icon: Icon::DOCKER,
    key: Some(("alt-cmd-p", "ctrl-shift-x p")),
    stands: Stands::Over,
    commands: &[
        PanelCommand {
            id: SWITCH,
            title: "Docker Switcher",
            key: Some(("ctrl-cmd-p", "ctrl-shift-g p")),
        },
        PanelCommand { id: CHECK, title: "Check Images for Updates", key: None },
        PanelCommand { id: CLEAN, title: "Clean Up…", key: None },
        PanelCommand { id: EXPORT, title: "Export Docker List as CSV…", key: None },
    ],
};

const SWITCH: &str = "docker.switch";
const CHECK: &str = "docker.checkUpdates";
const CLEAN: &str = "docker.cleanUp";
const EXPORT: &str = "docker.exportCSV";

/// The page shown, then `does` on it.
pub(crate) fn on_page(
    window: &mut Window,
    cx: &mut App,
    does: impl FnOnce(&mut DockerPage, &mut Window, &mut Context<DockerPage>) + 'static,
) {
    window.defer(cx, move |window, cx| {
        let Some(workspace) = window.root::<Workspace>().flatten() else { return };
        let view = workspace.update(cx, |it, cx| it.show_page(DOCKER.id, window, cx));
        if let Some(page) = view.and_then(|it| it.downcast::<DockerPage>().ok()) {
            page.update(cx, |page, cx| does(page, window, cx));
        }
    });
}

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

/// The page, the rail's panel and the right slot's container, for a window:
/// the rail reads through the slot's page and opens its containers there.
pub fn panels(
    hub: Entity<Docker>,
    types: Types,
    shells: Shells,
    database: Option<crate::database::OpensDatabase>,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> (DockerPanel, crate::rail::DockerRail, crate::slot::DockerSlot) {
    let page = DockerPanel::new(hub.clone(), types.clone(), shells.clone(), window, cx);
    page.0.update(cx, |it, _| it.opens_database = database.clone());
    let workspace = cx.weak_entity();
    let slot = cx.new(|cx| {
        let mut it = DockerPage::new(hub.clone(), workspace.clone(), types, shells, window, cx);
        (it.alone, it.opens_database) = (true, database);
        it
    });
    let rail = cx.new(|cx| crate::rail::Rail::new(slot.clone(), hub, workspace, cx));
    (page, crate::rail::DockerRail(rail), crate::slot::DockerSlot(slot))
}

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

    fn run(&self, command: &'static str, window: &mut Window, cx: &mut App) {
        match command {
            // Every image's tags, from Images.
            CHECK => on_page(window, cx, |page, window, cx| {
                page.go(crate::rows::Section::Images, window, cx);
                let images = page.hub.read(cx).snapshot.images.clone();
                if images.is_empty() {
                    return page.refuse(
                        "Images are being read: Check for Updates again once they are listed.",
                        cx,
                    );
                }
                page.check_images(&images, cx);
            }),
            SWITCH => self.0.update(cx, |it, cx| it.switch(window, cx)),
            CLEAN => on_page(window, cx, |page, window, cx| page.clean_up(false, window, cx)),
            EXPORT => on_page(window, cx, |page, _, cx| page.export_list(cx)),
            _ => {}
        }
    }

    fn nodes(&self, cx: &App) -> Vec<overterm_e2e::Node> {
        self.0.read(cx).nodes(cx)
    }

    fn press(&self, id: &str, window: &mut Window, cx: &mut App) -> Option<Result<(), String>> {
        self.0.update(cx, |it, cx| it.press_node(id, window, cx))
    }
}
