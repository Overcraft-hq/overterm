//! The page as a window has it.

use std::path::PathBuf;
use std::rc::Rc;

use gpui::{AnyView, App, Context, Entity, FocusHandle, Task, Window, prelude::*};
use overterm_database::guess::Guess;
use overterm_kube::tab::Command;
use overterm_kube_detail::snippet::Filled;
use overterm_kube_detail::tree::Tree;
use overterm_layout::SavedPin;
use overterm_window::{
    About, ChromeTheme, Front, Icon, Panel, PanelCommand, Row, Stands, Workspace,
};

use crate::clusters::Clusters;
use crate::page::Page;
use crate::switcher::on_page;

pub static KUBERNETES: About = About {
    id: "kubernetes",
    name: "Kubernetes",
    icon: Icon::KUBERNETES,
    key: Some(("alt-cmd-j", "ctrl-shift-x j")),
    stands: Stands::Over,
    commands: &[
        PanelCommand {
            id: SWITCH,
            title: "Kubernetes Switcher",
            key: Some(("ctrl-cmd-j", "ctrl-shift-g j")),
        },
        PanelCommand { id: TERMINAL, title: "Terminal in Kubernetes Context…", key: None },
        PanelCommand { id: EXPORT, title: "Export List as CSV…", key: None },
    ],
};

const SWITCH: &str = "kubernetes.switch";
const TERMINAL: &str = "kubernetes.terminal";
const EXPORT: &str = "kubernetes.exportCSV";

/// What a new terminal is opened for.
#[derive(Clone, Debug, PartialEq)]
pub enum Typed {
    /// A line, for the person to run.
    Line(String),
    /// A program and its words, for the person to run.
    Program { program: &'static str, words: Vec<String> },
    /// Nothing: this address is shown in the browser beside the terminal.
    Address(String),
    /// Nothing: the Database page's form is filled in with it.
    Database(Box<Guess>),
    /// Nothing: the API client's page asks whether this goes into the environment that the
    /// checkout's collection is sent with.
    Variable { checkout: PathBuf, name: String, value: String },
    /// Nothing: this trace is read in the console of the saved Tempo connection of that id.
    Trace { connection: String, trace: String },
    /// Nothing: Docker's page shows this image.
    Image { name: String, digest: Option<String> },
    /// A plain `kubectl` in it goes where this `KUBECONFIG` says. It is set there in the
    /// words of its shell, once that has read the person's own files: they may set one too.
    Kubeconfig {
        value: String,
        /// Where it opens, if not at home.
        folder: Option<PathBuf>,
        /// Where that is, for the terminal's bar and for the next time: [`Clusters::pins`].
        pin: Box<SavedPin>,
        /// What runs there at once. It goes on being pinned after that.
        does: Option<Does>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Does {
    /// `kubectl` with these words, each as it is.
    Kubectl(Vec<String>),
    /// `argocd`, `flux` or `helm`, as a person said yes to it.
    Program(Box<Command>),
    /// A command of the person's, filled in as the shell there writes its words.
    Line(Filled),
}

/// Opens it and types there.
pub type Types = Rc<dyn Fn(&mut Workspace, Typed, &mut Window, &mut Context<Workspace>)>;

/// A context there is, for who looks for the one of a cluster it knows otherwise.
pub struct Known {
    pub name: String,
    /// The cluster's own name, and its address where a file has it.
    pub cluster: String,
    pub server: Option<String>,
}

/// Which of them is the one, by its name.
pub type Finds = Box<dyn Fn(&[Known]) -> Option<String>>;

/// Shows the page on the context that is found, once the contexts are read. Where none is,
/// `missing` is said, and one that is added goes on being looked for until the person picks
/// another or leaves the page.
pub fn show_cluster(
    workspace: &mut Workspace,
    finds: Finds,
    missing: String,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let view = workspace.show_page(KUBERNETES.id, window, cx);
    if let Some(page) = view.and_then(|it| it.downcast::<Page>().ok()) {
        page.update(cx, |it, cx| it.seek(finds, missing, cx));
    }
}

/// Shows the page with the port forwards.
pub fn show_forwards(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
    let view = workspace.show_page(KUBERNETES.id, window, cx);
    if let Some(page) = view.and_then(|it| it.downcast::<Page>().ok()) {
        page.update(cx, |it, cx| it.show_section(crate::catalog::Section::Forwards, cx));
    }
}

#[derive(Clone)]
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

    /// The tree of the object that is open on the page, as far as it was read: nothing is
    /// asked of the cluster for it.
    pub fn shown_tree(&self, cx: &App) -> Option<Tree> {
        let page = self.0.read(cx);
        let opened = page.opened_detail().filter(|_| page.is_shown)?;
        opened.kept.read(|it| it.tree().cloned())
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

    fn rows(&self, _: &Front, cx: &mut App) -> Option<Task<Vec<Row>>> {
        let forwards = crate::forwards_said::rows(&self.0, cx);
        let templates = crate::template::rows(&self.0, cx);
        let page = self.0.read(cx);
        let rows = page.verbs_at_hand(cx).into_iter().chain(page.filters_at_hand(cx));
        let rows = rows.chain(page.places_at_hand(cx));
        let rows: Vec<_> = rows.chain(forwards).chain(templates).collect();
        (!rows.is_empty()).then(|| Task::ready(rows))
    }

    fn run(&self, command: &'static str, window: &mut Window, cx: &mut App) {
        match command {
            SWITCH | TERMINAL => {
                self.0.update(cx, |it, cx| it.switch(command == TERMINAL, window, cx));
            }
            EXPORT => on_page(window, cx, |page, _, cx| page.export(cx)),
            _ => {}
        }
    }
}
