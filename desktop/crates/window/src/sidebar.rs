//! The left of the window: the rail with an icon for each panel, the panel
//! beside it, and the pages that lie over the tabs.

use std::rc::Rc;

use gpui::{
    AnyView, CursorStyle, Div, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, SharedString, Stateful, StyleRefinement, Window, accesskit, div,
    prelude::*, px,
};
use overterm_layout::Sidebar;

use crate::card::{GAP, card, tip, with_key};
use crate::commands::{ToggleSidebar, command};
use crate::icons::{Icon, icon};
use crate::keys;
use crate::panel::{About, Front, Panel, Stands};
use crate::slots::Place;
use crate::theme::ChromeTheme;
use crate::workspace::Workspace;

const RAIL: Pixels = px(44.0);
/// One icon of the rail, and what is between two.
const SIDE: Pixels = px(32.0);
const APART: Pixels = px(2.0);

/// Which edge is held, and where: the pointer's place less the width that it has
/// from there.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Edge {
    Sidebar(f32),
    /// Its width is to the other side, so with that.
    Aside(f32),
}

impl Workspace {
    fn beside(&self) -> Vec<&'static str> {
        self.abouts(Stands::Beside).map(|it| it.id).collect()
    }

    pub(crate) fn panel(&self, id: &str) -> Option<&Rc<dyn Panel>> {
        self.panels.iter().find(|it| it.about().id == id)
    }

    /// The view of a panel or a page of this window, shown or not.
    pub fn view_of(&self, id: &str) -> Option<AnyView> {
        self.panel(id).map(|it| it.view())
    }

    /// The panel on screen beside the rail.
    pub fn shown_panel(&self) -> Option<&Rc<dyn Panel>> {
        self.panel(self.sidebar.shown(&self.beside())?)
    }

    pub fn shown_page(&self) -> Option<&Rc<dyn Panel>> {
        self.panel(self.page?)
    }

    /// Whether there is a sidebar to show or hide, and whether it is there.
    pub(crate) fn has_sidebar(&self) -> (bool, bool) {
        (!self.panels.is_empty(), self.sidebar.is_open)
    }

    pub(crate) fn in_front(&self, cx: &gpui::App) -> Front {
        Front {
            directory: self.directory().map(ToOwned::to_owned),
            file: self.front_item().map(|it| it.file(cx)),
        }
    }

    /// Those that came on screen, went from it, or have something else in
    /// front of the person now are told so.
    pub(crate) fn tell_panels(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let front = self.in_front(cx);
        let shown = [self.shown_panel(), self.shown_aside(), self.shown_page()];
        let shown = shown.map(|it| it.map(|it| it.about().id));
        for panel in self.panels.clone() {
            let id = panel.about().id;
            if !shown.contains(&Some(id)) {
                if self.told.remove(id).is_some() {
                    panel.set_shown(false, window, cx);
                }
                continue;
            }
            let before = self.told.insert(id, front.clone());
            if before.as_ref() != Some(&front) {
                panel.look_at(&front, window, cx);
            }
            if before.is_none() {
                panel.set_shown(true, window, cx);
            }
        }
    }

    pub(crate) fn has_keyboard(
        &self,
        panel: Option<&Rc<dyn Panel>>,
        window: &Window,
        cx: &gpui::App,
    ) -> bool {
        panel.is_some_and(|it| it.focus_handle(cx).contains_focused(window, cx))
    }

    /// Something about the sidebar is another. A panel that goes gives the
    /// keyboard back.
    fn change_sidebar(
        &mut self,
        change: impl FnOnce(&mut Sidebar, &[&str]),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let had = self.has_keyboard(self.shown_panel(), window, cx);
        let before = self.sidebar.clone();
        let panels = self.beside();
        change(&mut self.sidebar, &panels);
        if self.sidebar == before {
            return;
        }
        if before.shown(&panels).is_none() && self.shown_panel().is_some() {
            self.put_view_away(window, cx);
        }
        self.tell_panels(window, cx);
        if had {
            match self.shown_panel().map(|it| it.focus_handle(cx)) {
                Some(focus) => window.focus(&focus, cx),
                None => self.focus_front(window, cx),
            }
        }
        self.host.clone().keep_sidebar(&self.sidebar, cx);
        cx.notify();
    }

    /// A view at the right came and needs its room. The rail stays.
    pub(crate) fn put_panel_away(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.change_sidebar(|sidebar, panels| sidebar.put_away(panels), window, cx);
    }

    pub fn toggle_sidebar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.panels.is_empty() {
            self.change_sidebar(|sidebar, _| sidebar.toggle(), window, cx);
        }
    }

    /// The icon of a panel or a page was pressed.
    pub(crate) fn press_icon(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        match self.panel(id).map(|it| it.about()) {
            Some(About { stands: Stands::Beside, id, .. }) => {
                self.change_sidebar(|sidebar, panels| sidebar.press(id, panels), window, cx);
            }
            Some(About { stands: Stands::Right, id, .. }) => {
                self.change_aside(|aside, views| aside.press(id, views), window, cx);
            }
            Some(About { id, .. }) => {
                let shown = self.page == Some(*id);
                self.set_page((!shown).then_some(*id), window, cx);
            }
            None => {}
        }
    }

    /// The key of one was: it comes with the keyboard, and goes when it has it.
    pub fn show_panel(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(panel) = self.panel(id).cloned() else { return };
        let about = panel.about();
        let had = self.has_keyboard(Some(&panel), window, cx);
        match about.stands {
            Stands::Over => {
                let shown = self.page == Some(about.id);
                return self.set_page((!shown).then_some(about.id), window, cx);
            }
            Stands::Right => {
                self.change_aside(|aside, views| aside.key(about.id, had, views), window, cx);
            }
            Stands::Beside => {
                let key = |sidebar: &mut Sidebar, panels: &[&str]| {
                    sidebar.key(about.id, had, panels);
                };
                self.change_sidebar(key, window, cx);
            }
        }
        if !had {
            window.focus(&panel.focus_handle(cx), cx);
        }
    }

    /// A page over the tabs, which stays if it is there. Its view, for whoever leads
    /// the person to something on it.
    pub fn show_page(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyView> {
        let panel = self.panel(id).filter(|it| it.about().stands == Stands::Over)?.clone();
        self.set_page(Some(panel.about().id), window, cx);
        window.focus(&panel.focus_handle(cx), cx);
        Some(panel.view())
    }

    /// The page over the tabs, or none.
    pub(crate) fn set_page(
        &mut self,
        page: Option<&'static str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.page != page {
            self.page = page;
            // A page that came takes its room; one that goes gives it to the
            // view that sent it away.
            if page.is_some() {
                self.put_view_away(window, cx);
            }
            self.settle(window, cx);
            self.focus_front(window, cx);
        }
    }

    /// The keyboard to the column so many on: the sidebar, what is in front, the
    /// view at the right, and round again.
    pub(crate) fn step_column(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        let [left, right] =
            [self.shown_panel(), self.shown_aside()].map(|it| it.map(|it| it.focus_handle(cx)));
        let columns: Vec<_> =
            left.map(Some).into_iter().chain([None]).chain(right.map(Some)).collect();
        let has = |it: &Option<gpui::FocusHandle>| {
            it.as_ref().is_some_and(|it| it.contains_focused(window, cx))
        };
        let front = columns.iter().position(Option::is_none).unwrap_or_default();
        let at = columns.iter().position(has).unwrap_or(front) as isize;
        match &columns[(at + by).rem_euclid(columns.len() as isize) as usize] {
            Some(focus) => window.focus(focus, cx),
            None => self.focus_front(window, cx),
        }
    }

    pub(crate) fn has_columns(&self) -> bool {
        self.shown_panel().is_some() || self.shown_aside().is_some()
    }

    pub(crate) fn focus_sidebar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let panels = self.beside();
        let last = self.sidebar.panel.clone().filter(|it| panels.contains(&it.as_str()));
        let Some(id) = last.or_else(|| panels.first().map(|it| (*it).to_owned())) else { return };
        self.change_sidebar(|sidebar, _| sidebar.show(&id), window, cx);
        match self.shown_panel().map(|it| it.focus_handle(cx)) {
            Some(focus) if !focus.contains_focused(window, cx) => window.focus(&focus, cx),
            _ => self.focus_front(window, cx),
        }
    }

    // Drawing.

    fn rail_button(
        &self,
        name: &'static str,
        picture: Icon,
        says: SharedString,
        shown: bool,
    ) -> Stateful<Div> {
        let theme = &self.theme;
        let hovered = theme.row_hovered;
        let mark = div().absolute().left(px(-4.0)).top(px(7.0)).w(px(2.0)).h(px(18.0));
        div()
            .id(name)
            .role(accesskit::Role::Button)
            .aria_label(name)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(SIDE)
            .rounded(px(7.0))
            .map(|it| match shown {
                true => {
                    it.bg(theme.row_selected).child(mark.rounded(px(1.0)).bg(theme.accent_text))
                }
                false => it.hover(move |style| style.bg(hovered)),
            })
            .child(icon(picture, px(17.0), if shown { theme.text } else { theme.text2 }))
            .tooltip(tip(says, theme))
    }

    fn rail(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let shown = [self.shown_panel(), self.shown_page()].map(|it| it.map(|it| it.about().id));
        let buttons = |stands| {
            let which = self.panels.iter().map(|it| it.about()).filter(|it| it.stands == stands);
            let which: Vec<&'static About> = which.collect();
            let button = |about: &'static About| {
                let says = with_key(about.name, keys::words_of_panel(about, cx));
                let shown = shown.contains(&Some(about.id));
                let press = cx.listener(|this, _, window, cx| {
                    this.press_icon(about.id, window, cx);
                });
                self.rail_button(about.name, about.icon, says, shown).on_click(press)
            };
            which.into_iter().map(button).collect::<Vec<_>>()
        };
        let (beside, over) = (buttons(Stands::Beside), buttons(Stands::Over));
        let says = self.says::<ToggleSidebar>(true, cx);
        let hide = self
            .rail_button(command::<ToggleSidebar>().when(true), Icon::SIDEBAR, says, false)
            .on_click(cx.listener(|this, _, window, cx| this.toggle_sidebar(window, cx)));
        div()
            .flex()
            .flex_col()
            .flex_none()
            .items_center()
            .gap(APART)
            .w(RAIL)
            .h_full()
            .py(px(8.0))
            .bg(self.theme.win)
            .border_r_1()
            .border_color(self.theme.border)
            .children(beside)
            .child(div().flex_1())
            .children(over)
            .child(hide)
    }

    /// How much of the window a panel shares with what is beside it.
    fn room(window: &Window) -> f32 {
        f32::from(window.viewport_size().width - RAIL - GAP * 3.0)
    }

    /// How wide the rail and its panel are together.
    pub(crate) fn column_width(&self, window: &Window) -> f32 {
        if self.panels.is_empty() || !self.sidebar.is_open {
            return -f32::from(GAP);
        }
        let panel = self.shown_panel().map(|_| self.sidebar.width(Self::room(window)));
        f32::from(RAIL) + panel.unwrap_or_default()
    }

    /// The rail and its panel, a card of their own.
    pub(crate) fn column(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        if self.panels.is_empty() || !self.sidebar.is_open {
            return None;
        }
        let theme = self.theme;
        // What the app lays under the panel: Getting Started.
        let foot = self.shown_panel().and_then(|_| self.slot_drawn(Place::SidebarFoot, window, cx));
        let panel = self.shown_panel().map(|it| {
            let whole = StyleRefinement::default().size_full();
            let width = px(self.sidebar.width(Self::room(window)));
            let view = div().flex_1().min_h_0().child(it.view().cached(whole));
            div().w(width).h_full().flex().flex_col().child(view).children(foot)
        });
        let is_wide = panel.is_some();
        let column = div().flex().h_full().child(self.rail(cx)).children(panel);
        let card = card(&theme, theme.card, column).h_full();
        // The gap beside it is what widens it.
        let handle = div()
            .id("sidebar's edge")
            .absolute()
            .top_0()
            .right(-GAP)
            .w(GAP)
            .h_full()
            .cursor(CursorStyle::ResizeLeftRight)
            .on_mouse_down(MouseButton::Left, cx.listener(Self::take_edge));
        Some(div().relative().flex_none().h_full().child(card).when(is_wide, |it| it.child(handle)))
    }

    fn take_edge(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        if event.click_count == 2 {
            self.resizing = None;
            return self.change_sidebar(|sidebar, _| sidebar.reset_width(), window, cx);
        }
        let width = self.sidebar.width(Self::room(window));
        self.resizing = Some(Edge::Sidebar(f32::from(event.position.x) - width));
        cx.notify();
    }

    fn drag_edge(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(held) = self.resizing else { return };
        if event.pressed_button != Some(MouseButton::Left) {
            return self.leave_edge(cx);
        }
        let x = f32::from(event.position.x);
        match held {
            Edge::Sidebar(left) => self.sidebar.drag(x - left, Self::room(window)),
            Edge::Aside(right) => self.drag_aside(right, x, window, cx),
        }
        cx.notify();
    }

    fn leave_edge(&mut self, cx: &mut Context<Self>) {
        match self.resizing.take() {
            Some(Edge::Sidebar(_)) => self.host.clone().keep_sidebar(&self.sidebar, cx),
            Some(Edge::Aside(_)) => self.host.clone().keep_aside(&self.aside, cx),
            None => return,
        }
        cx.notify();
    }

    /// Over the whole window while the edge is held, so that nothing else
    /// hears of the pointer.
    pub(crate) fn edge_held(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        self.resizing?;
        let up = |this: &mut Self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>| {
            this.leave_edge(cx);
        };
        let over = div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .cursor(CursorStyle::ResizeLeftRight)
            .on_mouse_move(cx.listener(Self::drag_edge))
            .on_mouse_up(MouseButton::Left, cx.listener(up));
        Some(gpui::deferred(over).with_priority(1))
    }
}

/// The row over a panel's own: what it is about, and what can be done to it.
pub fn panel_header(
    title: impl Into<SharedString>,
    says: impl Into<SharedString>,
    theme: &ChromeTheme,
) -> Div {
    let title: SharedString = title.into().to_uppercase().into();
    let name = div()
        .id("title")
        .flex_1()
        .min_w_0()
        .text_ellipsis_middle()
        .whitespace_nowrap()
        .text_size(px(11.0))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(theme.text2)
        .child(title)
        .tooltip(tip(says, theme));
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(2.0))
        .h(px(34.0))
        .pl(px(12.0))
        .pr(px(8.0))
        .child(name)
}
