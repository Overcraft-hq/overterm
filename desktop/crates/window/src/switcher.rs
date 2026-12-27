//! The islands and their tabs, to go to one by a few letters of its name.

use gpui::accesskit::Role;
use gpui::{
    BoxShadow, Context, DismissEvent, Div, Entity, EventEmitter, FocusHandle, Focusable,
    FontWeight, KeyDownEvent, Pixels, Render, ScrollHandle, Stateful, Subscription, WeakEntity,
    Window, black, deferred, div, prelude::*, px,
};
use overterm_field::{Field, FieldEvent, here};
use overterm_layout::{GroupId, Tab, TabId, Tabs};

use crate::icons::{Icon, icon};
use crate::island;
use crate::theme::{ChromeTheme, color};
use crate::tile;
use crate::workspace::Workspace;

const WIDE: Pixels = px(720.0);
const HIGH: Pixels = px(420.0);
const GROUPS: Pixels = px(340.0);

/// What was chosen in it.
pub(crate) enum Chosen {
    Group(GroupId),
    Tab(TabId),
    /// The tab in front goes to that island.
    MoveTo(GroupId),
}

pub(crate) struct Switcher {
    workspace: WeakEntity<Workspace>,
    theme: ChromeTheme,
    field: Entity<Field>,
    /// Where the keyboard is: at an island, or at one of its tabs.
    group: Option<GroupId>,
    tab: Option<TabId>,
    groups: ScrollHandle,
    tabs: ScrollHandle,
    _listening: [Subscription; 2],
}

impl EventEmitter<DismissEvent> for Switcher {}
impl EventEmitter<Chosen> for Switcher {}

impl Focusable for Switcher {
    fn focus_handle(&self, cx: &gpui::App) -> FocusHandle {
        self.field.focus_handle(cx)
    }
}

impl Switcher {
    fn new(
        workspace: &Entity<Workspace>,
        theme: ChromeTheme,
        field: Entity<Field>,
        here: Option<GroupId>,
        cx: &mut Context<Self>,
    ) -> Self {
        let listening = [
            cx.observe(workspace, |_, _, cx| cx.notify()),
            cx.subscribe(&field, |this, _, event, cx| {
                if matches!(event, FieldEvent::Changed) {
                    this.settle(cx);
                }
            }),
        ];
        let mut this = Self {
            workspace: workspace.downgrade(),
            theme,
            field,
            group: here,
            tab: None,
            groups: ScrollHandle::new(),
            tabs: ScrollHandle::new(),
            _listening: listening,
        };
        // Not through the window, which is making this.
        this.group = here;
        this
    }

    fn read<R>(&self, cx: &Context<Self>, read: impl FnOnce(&Tabs, &str) -> R) -> Option<R> {
        let workspace = self.workspace.upgrade()?;
        Some(read(&workspace.read(cx).tabs, self.field.read(cx).text()))
    }

    /// The island that is walked to is one of those found.
    fn settle(&mut self, cx: &mut Context<Self>) {
        let found = self.read(cx, Tabs::found_groups).unwrap_or_default();
        if !self.group.is_some_and(|it| found.contains(&it)) {
            self.group = found.first().copied();
        }
        self.tab = None;
        cx.notify();
    }

    /// Up or down where the keyboard is, no further than its ends.
    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        fn stepped<T: PartialEq + Copy>(of: &[T], now: Option<T>, by: isize) -> Option<usize> {
            let now = of.iter().position(|it| Some(*it) == now).unwrap_or_default();
            let last = of.len().checked_sub(1)?;
            Some(now.saturating_add_signed(by).min(last))
        }
        if let (Some(tab), Some(group)) = (self.tab, self.group) {
            let found = self.read(cx, |tabs, query| tabs.found_in(group, query));
            let found = found.unwrap_or_default();
            if let Some(at) = stepped(&found, Some(tab), by) {
                self.tab = Some(found[at]);
                self.tabs.scroll_to_item(at);
            }
        } else {
            let found = self.read(cx, Tabs::found_groups).unwrap_or_default();
            if let Some(at) = stepped(&found, self.group, by) {
                self.group = Some(found[at]);
                self.groups.scroll_to_item(at);
            }
        }
        cx.notify();
    }

    /// Among the island's tabs: at the one in front, if it is one of them.
    fn enter(&mut self, cx: &mut Context<Self>) {
        let Some(group) = self.group.filter(|_| self.tab.is_none()) else { return };
        self.tab = self
            .read(cx, |tabs, query| {
                let found = tabs.found_in(group, query);
                tabs.selected_id().filter(|it| found.contains(it)).or(found.first().copied())
            })
            .flatten();
        cx.notify();
    }

    /// Before the field, whose arrows would walk in what is typed.
    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // An input method has its own list to walk.
        if self.field.read(cx).is_composing() {
            return;
        }
        let alt = event.keystroke.modifiers.alt;
        match event.keystroke.key.as_str() {
            "up" => self.step(-1, cx),
            "down" => self.step(1, cx),
            "pageup" => self.step(-8, cx),
            "pagedown" => self.step(8, cx),
            "right" | "tab" => self.enter(cx),
            "left" => {
                self.tab = None;
                cx.notify();
            }
            "enter" => {
                let chosen = match (self.group, self.tab) {
                    (Some(group), _) if alt => Chosen::MoveTo(group),
                    (_, Some(tab)) => Chosen::Tab(tab),
                    (Some(group), None) => Chosen::Group(group),
                    (None, None) => return,
                };
                cx.emit(chosen);
            }
            "escape" if !self.field.read(cx).text().is_empty() => {
                self.field.update(cx, |field, cx| field.set_text("", cx));
                self.settle(cx);
            }
            "escape" => cx.emit(DismissEvent),
            _ => return,
        }
        window.prevent_default();
        cx.stop_propagation();
    }

    // Drawing.

    fn row(&self, id: (&'static str, u64), high: Pixels, is_it: bool) -> Stateful<Div> {
        let theme = self.theme;
        div()
            .id(id)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.0))
            .h(high)
            .px(px(10.0))
            .rounded(px(6.0))
            .when(is_it, |it| it.bg(theme.row_selected))
    }

    fn group_row(&self, id: GroupId, it: &Workspace, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let theme = self.theme;
        let group = it.tabs.group(id)?;
        let is_it = self.group == Some(id);
        let shelf = group.is_stashed().then(|| {
            let shelf = div().flex_none().px(px(6.0)).rounded_full().bg(theme.icon);
            shelf.text_size(px(10.0)).text_color(theme.text2).child("stashed")
        });
        let words = it.tabs.group_words(id);
        let about = div().text_size(px(11.0)).text_color(theme.text3).truncate();
        let name = div().truncate().font_weight(FontWeight::SEMIBOLD).child(group.name.clone());
        let row = self.row(("group", id.number()), px(40.0), is_it);
        let says = format!("{}, {words}", group.name);
        Some(
            row.role(Role::ListBoxOption)
                .aria_label(says)
                .aria_selected(is_it)
                .child(icon(Icon::DISC, px(8.0), color(group.color.rgb())))
                .child(div().flex_1().min_w_0().child(name).child(about.child(words)))
                .children(shelf)
                .on_mouse_move(cx.listener(move |this, _, _, cx| {
                    if this.group != Some(id) || this.tab.is_some() {
                        (this.group, this.tab) = (Some(id), None);
                        cx.notify();
                    }
                }))
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(Chosen::Group(id)))),
        )
    }

    fn tab_row(&self, tab: &Tab, it: &Workspace, cx: &Context<Self>) -> Stateful<Div> {
        let (id, theme) = (tab.id, self.theme);
        let is_it = self.tab == Some(id);
        let state = tab.activity.state(None);
        let tone = island::tone(&tab.activity).map_or(theme.text3, |it| theme.legible(it));
        let row = self.row(("tab in it", id.number()), px(26.0), is_it);
        row.role(Role::ListBoxOption)
            .aria_label(format!("{}, {state}", tab.title()))
            .aria_selected(is_it)
            .child(tile::tiles(&it.tiles(tab), None, false, &theme))
            .child(div().flex_1().truncate().child(tab.title().to_owned()))
            .child(div().flex_none().text_size(px(11.0)).text_color(tone).child(state))
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(Chosen::Tab(id))))
    }
}

impl Render for Switcher {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let Some(workspace) = self.workspace.upgrade() else { return div().into_any_element() };
        let it = workspace.read(cx);
        let query = self.field.read(cx).text();
        let groups = it.tabs.found_groups(query);
        let nothing = groups.is_empty().then(|| {
            let away = if cfg!(target_os = "macos") { "⌫ or esc" } else { "Backspace or Esc" };
            let words = format!("No group or tab matches “{query}”: {away}");
            div().p(px(12.0)).text_color(theme.text3).child(words)
        });
        let tabs = self.group.map(|it_is| it.tabs.found_in(it_is, query)).unwrap_or_default();
        let cx: &Context<Self> = cx;
        let tabs = tabs.into_iter().filter_map(|id| Some(self.tab_row(it.tabs.get(id)?, it, cx)));
        let tabs: Vec<_> = tabs.collect();
        let groups = groups.into_iter().filter_map(|id| self.group_row(id, it, cx));
        let groups: Vec<_> = groups.collect();
        let heading = |words: &'static str| {
            let heading = div().flex_none().px(px(10.0)).py(px(6.0)).text_size(px(11.0));
            heading.font_weight(FontWeight::SEMIBOLD).text_color(theme.text2).child(words)
        };
        let list = |id: &'static str, scroll: &ScrollHandle| {
            let list = div().id(id).role(Role::ListBox).flex().flex_col().flex_1().min_h_0();
            list.overflow_y_scroll().track_scroll(scroll)
        };
        let field = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.0))
            .h(px(40.0))
            .px(px(12.0))
            .border_b_1()
            .border_color(theme.border)
            .child(icon(Icon::SEARCH, px(14.0), theme.text3))
            .child(div().flex_1().min_w_0().child(self.field.clone()));
        let left = div()
            .flex()
            .flex_col()
            .flex_none()
            .w(GROUPS)
            .p(px(6.0))
            .border_r_1()
            .border_color(theme.border)
            .child(heading("Groups"))
            .child(list("groups", &self.groups).children(groups).children(nothing));
        let right = div().flex().flex_col().flex_1().min_w_0().p(px(6.0));
        let right =
            right.child(heading("Tabs")).child(list("tabs in it", &self.tabs).children(tabs));
        let keys = match cfg!(target_os = "macos") {
            true => [("↩", "Switch"), ("→", "Tabs"), ("⌥↩", "Move the tab here"), ("esc", "Close")],
            false => [
                ("Enter", "Switch"),
                ("→", "Tabs"),
                ("Alt+Enter", "Move the tab here"),
                ("Esc", "Close"),
            ],
        };
        let keys = keys.map(|(key, does)| {
            let key = div().text_color(theme.text).child(key.to_owned());
            div().flex().gap(px(5.0)).child(key).child(does)
        });
        let foot = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(16.0))
            .h(px(30.0))
            .px(px(12.0))
            .border_t_1()
            .border_color(theme.border)
            .text_size(px(11.0))
            .text_color(theme.text3)
            .children(keys);
        let shadow = BoxShadow::new(px(0.), px(10.), black().opacity(0.35)).blur_radius(px(30.));
        let room = window.viewport_size();
        let card = div()
            .id("switcher")
            .role(Role::Dialog)
            .aria_label("Groups")
            .occlude()
            .flex()
            .flex_col()
            .w(WIDE.min(room.width - px(40.0)))
            .h(HIGH.min(room.height - px(80.0)))
            .rounded(px(14.0))
            .overflow_hidden()
            .bg(theme.menu)
            .border_1()
            .border_color(theme.menu_edge)
            .shadow(vec![shadow])
            .text_color(theme.text)
            .child(field)
            .child(div().flex().flex_1().min_h_0().child(left).child(right))
            .child(foot);
        let behind = div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(black().opacity(0.35))
            .capture_key_down(cx.listener(Self::key))
            .on_any_mouse_down(cx.listener(|_, event: &gpui::MouseDownEvent, window, cx| {
                cx.stop_propagation();
                let _ = (event, window);
                cx.emit(DismissEvent);
            }))
            .child(card.on_any_mouse_down(|_, _, cx| cx.stop_propagation()));
        deferred(behind).with_priority(1).into_any_element()
    }
}

impl Workspace {
    fn switches_from(&self) -> Option<GroupId> {
        self.here().or_else(|| self.tabs.found_groups("").first().copied())
    }

    pub(crate) fn can_switch(&self) -> bool {
        self.switcher.is_some() || self.switches_from().is_some()
    }

    /// The key for it shows it, and puts it away again. Without an island
    /// there is nowhere to go.
    pub(crate) fn toggle_switcher(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.switcher.is_some() {
            return self.end_switcher(window, cx);
        }
        let here = self.switches_from();
        if here.is_none() {
            return;
        }
        self.end_rename(true, window, cx);
        self.under = None;
        let field = cx.new(|cx| Field::new("Type to filter", cx));
        self.color_field(&field, cx);
        let (this, theme) = (cx.entity(), self.theme);
        let switcher = cx.new(|cx| Switcher::new(&this, theme, field.clone(), here, cx));
        here::subscribe(&switcher, window, cx, |this, _, _: &DismissEvent, window, cx| {
            this.end_switcher(window, cx);
        })
        .detach();
        here::subscribe(&field, window, cx, |this, field, event, _, cx| {
            this.field_said(field, event, cx);
        })
        .detach();
        let chosen = here::subscribe(&switcher, window, cx, |this, _, chosen, window, cx| {
            this.chose(chosen, window, cx);
        });
        window.focus(&switcher.focus_handle(cx), cx);
        self.switcher = Some((switcher, chosen));
        cx.notify();
    }

    fn end_switcher(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.switcher.take().is_some() {
            self.focus_front(window, cx);
            cx.notify();
        }
    }

    fn chose(&mut self, chosen: &Chosen, window: &mut Window, cx: &mut Context<Self>) {
        self.end_switcher(window, cx);
        match *chosen {
            Chosen::Tab(tab) => self.go_to(tab, window, cx),
            // Where you are already, you stay.
            Chosen::Group(group) if self.here() == Some(group) => {
                self.set_page(None, window, cx);
            }
            Chosen::Group(group) => {
                let first = self.tabs.in_group(group).next().map(|it| it.id);
                if let Some(first) = first {
                    self.go_to(first, window, cx);
                }
            }
            Chosen::MoveTo(group) => {
                if let Some(tab) = self.tabs.selected_id() {
                    self.tabs.add_to_group(&[tab], group);
                    self.go_to(tab, window, cx);
                }
            }
        }
    }
}
