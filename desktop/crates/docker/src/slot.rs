//! The container or compose project the rail's panel picked, in the window's
//! one place at the right: the page's detail alone — a container's Overview,
//! Logs, Terminal, Files, Inspect, Events; a project's merged Logs, Services,
//! Events — over a page of its own that lists nothing. The right of the
//! window is one slot: this takes it from the browser, the changes, the pull
//! request or the use, and gives it back when it goes
//! ([`overterm_window::Workspace::close_aside`]).

use gpui::accesskit::Role;
use gpui::{
    AnyElement, AnyView, App, Context, Entity, FocusHandle, KeyDownEvent, Window, div, prelude::*,
    px,
};
use overterm_resource_list::typed;
use overterm_window::{About, ChromeTheme, Front, Icon, Panel, Stands};

use crate::page::{DockerPage, Tab};
use crate::rows::Name;

pub static SLOT: About = About {
    id: "docker-container",
    name: "Docker Container",
    icon: Icon::DOCKER,
    key: None,
    stands: Stands::Right,
    commands: &[],
};

/// The slot as a window has it.
pub struct DockerSlot(pub(crate) Entity<DockerPage>);

impl Panel for DockerSlot {
    fn about(&self) -> &'static About {
        &SLOT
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

    /// What it shows is the rail's pick, whatever tab is in front.
    fn look_at(&self, _: &Front, _: &mut Window, _: &mut App) {}

    fn apply(&self, theme: &ChromeTheme, cx: &mut App) {
        self.0.update(cx, |it, cx| it.apply(theme, cx));
    }

    /// What it shows, as the page's detail is said, under `docker.slot.`.
    fn nodes(&self, cx: &App) -> Vec<overterm_e2e::Node> {
        let page = self.0.read(cx);
        let mut nodes = Vec::new();
        if let Some(opened) = &page.opened {
            let id = crate::described::row_id(opened);
            nodes.push(overterm_e2e::Node::new("detail").id("docker.slot.detail").text(&id));
        }
        nodes.extend(page.detail_nodes("docker.slot", cx));
        nodes
    }

    fn press(&self, id: &str, window: &mut Window, cx: &mut App) -> Option<Result<(), String>> {
        self.0.update(cx, |it, cx| it.press_detail(id, "docker.slot", window, cx))
    }
}

impl DockerPage {
    /// A container or a project in the slot, on the tab it was on where it
    /// has that tab.
    pub(crate) fn pick(&mut self, name: Name, cx: &mut Context<Self>) {
        self.open_detail(name, cx);
    }

    /// What the slot shows: a container by its id, a project by its
    /// heading's (`project:<name>`, `planned:<name>`).
    pub(crate) fn picked(&self) -> Option<&str> {
        match &self.opened {
            Some(Name::Container(id) | Name::Group(id)) => Some(id),
            _ => None,
        }
    }

    /// The slot gives the place back: its × or Esc.
    pub(crate) fn shut_slot(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let workspace = self.window.clone();
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| it.close_aside(SLOT.id, window, cx));
        });
    }

    /// Its keys: the detail's tabs, a container's verbs, Esc. The list's own
    /// keys mean nothing here: there is no list.
    pub(crate) fn alone_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.focus.is_focused(window) {
            return;
        }
        let keystroke = &event.keystroke;
        if keystroke.key == "escape" && !keystroke.modifiers.modified() {
            if self.said.take().is_some() || self.problem.take().is_some() {
                cx.notify();
            } else {
                self.shut_slot(window, cx);
            }
            return cx.stop_propagation();
        }
        if self.opened.is_none() {
            return;
        }
        let tab = match typed(event) {
            Some("i") => Some(Tab::Overview),
            Some("l") => Some(Tab::Logs),
            Some("f") => Some(Tab::Files),
            Some("y") => Some(Tab::Inspect),
            _ => None,
        };
        if let Some(tab) = tab {
            self.said = None;
            self.set_tab(tab, cx);
            return cx.stop_propagation();
        }
        let said = self.said.take();
        if self.verb_key(event, window, cx) {
            cx.stop_propagation();
            return cx.notify();
        }
        self.said = said;
    }

    /// The slot drawn: the detail, or what to do for one.
    pub(crate) fn render_alone(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme;
        if std::mem::take(&mut self.wants_focus) {
            window.focus(&self.focus, cx);
        }
        let shown = self.detail(cx).unwrap_or_else(|| {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .p(px(24.0))
                .text_color(theme.text3)
                .child("Pick a container or a project in the Docker panel.")
                .into_any_element()
        });
        let said = self.said.clone().or_else(|| self.problem.clone()).map(|it| {
            div()
                .flex_none()
                .px(px(12.0))
                .py(px(6.0))
                .border_t_1()
                .border_color(theme.border)
                .text_color(theme.text2)
                .child(it)
        });
        div()
            .id("docker slot")
            .role(Role::Group)
            .aria_label("Docker container")
            .track_focus(&self.focus)
            .key_context("DockerSlot")
            .on_key_down(cx.listener(Self::alone_key))
            .on_action(cx.listener(Self::copy))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.term)
            .text_color(theme.text)
            .text_size(px(12.0))
            .child(div().flex_1().min_h_0().child(shown))
            .children(said)
            .children(self.asked.as_ref().map(|it| it.sheet.clone()))
            .into_any_element()
    }
}
