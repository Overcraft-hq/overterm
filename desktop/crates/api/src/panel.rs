//! The page as a window has it.

use std::path::PathBuf;

use gpui::{AnyView, App, Context, Entity, FocusHandle, Task, Window, prelude::*};
use overterm_window::{About, ChromeTheme, Front, Icon, Panel, Row, RowKind, Stands, Workspace};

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

/// The window's page, with a new request to what listens at `url` (`http://localhost:3000`):
/// a draft, as any new request.
pub fn request_to(url: String, window: &mut Window, cx: &mut App) {
    window.defer(cx, move |window, cx| {
        let Some(workspace) = window.root::<Workspace>().flatten() else { return };
        let view = workspace.update(cx, |it, cx| it.show_page(API.id, window, cx));
        if let Some(page) = view.and_then(|it| it.downcast::<ApiPage>().ok()) {
            page.update(cx, |page, cx| page.request_to(url, window, cx));
        }
    });
}

/// The window's page, which asks whether `name` with `value` goes into the environment of
/// `checkout`'s collection: the one that is picked, or its first.
pub fn add_variable(
    checkout: PathBuf,
    name: String,
    value: String,
    window: &mut Window,
    cx: &mut App,
) {
    on_page(window, cx, move |page, window, cx| {
        page.add_variable(checkout, name, value, window, cx);
    });
}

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

    fn nodes(&self, cx: &App) -> Vec<overterm_e2e::Node> {
        self.0.read(cx).nodes(cx)
    }

    fn press(&self, id: &str, window: &mut Window, cx: &mut App) -> Option<Result<(), String>> {
        self.0.update(cx, |it, cx| it.press_node(id, window, cx))
    }

    /// ⌘K's rows (Swift's `apiPaletteItems`): the requests of the
    /// collection already read — nothing is read for it —, and its
    /// environments to switch to.
    fn rows(&self, _: &Front, cx: &mut App) -> Option<Task<Vec<Row>>> {
        let page = self.0.read(cx);
        if !page.hub.read(cx).wishes.is_on {
            return None;
        }
        let collection = page.collection()?.clone();
        let current = page.hub.read(cx).environment(&collection);
        let mut rows = Vec::new();
        for item in collection.tree.all_requests() {
            if item.is_folder() {
                continue;
            }
            let folder = item
                .path
                .parent()
                .and_then(|it| it.strip_prefix(&collection.root).ok())
                .map(|it| it.to_string_lossy().into_owned())
                .filter(|it| !it.is_empty());
            let detail = std::iter::once(collection.name.clone()).chain(folder).collect::<Vec<_>>();
            let method = item.method.clone().unwrap_or_default();
            let title = format!("{method} {}", item.name).trim().to_owned();
            let path = item.path.clone();
            let id = format!("api.request.{}", item.path.display());
            let row = Row::new(RowKind::Command, id, title, move |window, cx| {
                let path = path.clone();
                on_page(window, cx, move |page, window, cx| {
                    page.open(&path, window, cx);
                });
            });
            rows.push(row.detail(detail.join(" / ")));
        }
        let names: Vec<Option<String>> = collection
            .environments
            .iter()
            .map(|it| Some(it.name.clone()))
            .chain(current.is_some().then_some(None))
            .filter(|it| *it != current)
            .collect();
        for name in names {
            let title = format!("Switch Environment to {}", name.as_deref().unwrap_or("None"));
            let id = format!("api.environment.{}", name.as_deref().unwrap_or("none"));
            let (hub, root) = (page.hub.clone(), collection.root.clone());
            let row = Row::new(RowKind::Command, id, title, move |_, cx| {
                let name = name.clone();
                hub.update(cx, |it, cx| it.pick(&root, name, cx));
            });
            rows.push(row.detail(format!("API client — {}", collection.name)));
        }
        Some(Task::ready(rows))
    }
}

/// The page shown, then `does` on it.
fn on_page(
    window: &mut Window,
    cx: &mut App,
    does: impl FnOnce(&mut ApiPage, &mut Window, &mut Context<ApiPage>) + 'static,
) {
    window.defer(cx, move |window, cx| {
        let Some(workspace) = window.root::<Workspace>().flatten() else { return };
        let view = workspace.update(cx, |it, cx| it.show_page(API.id, window, cx));
        if let Some(page) = view.and_then(|it| it.downcast::<ApiPage>().ok()) {
            page.update(cx, |page, cx| does(page, window, cx));
        }
    });
}
