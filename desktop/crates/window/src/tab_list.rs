//! The tabs down a list in the sidebar, beside the strip: the same order, and
//! room for what the strip has none for.

use gpui::accesskit::Role;
use gpui::{
    AnyElement, AnyView, App, Context, Div, Entity, FocusHandle, FontWeight, KeyDownEvent,
    MouseButton, MouseDownEvent, Render, ScrollHandle, SharedString, Stateful, Subscription,
    WeakEntity, Window, div, prelude::*, px,
};
use overterm_layout::{Section, Tab, TabId};

use crate::card::tip;
use crate::icons::{Icon, icon};
use crate::island;
use crate::pane::Pane;
use crate::panel::{About, Front, Panel, Stands};
use crate::sidebar::panel_header;
use crate::strip::Part;
use crate::theme::{ChromeTheme, color};
use crate::tile;
use crate::workspace::Workspace;

pub static TAB_LIST: About =
    About { id: "tabs", name: "Tabs", icon: Icon::LIST, key: None, stands: Stands::Beside };

/// The panel as a window has it.
pub struct TabList(Entity<List>);

impl TabList {
    pub fn new(cx: &mut Context<Workspace>) -> Self {
        let workspace = cx.weak_entity();
        Self(cx.new(|cx| List {
            workspace,
            theme: ChromeTheme::default(),
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            walked: None,
            shown: None,
            following: None,
        }))
    }
}

impl Panel for TabList {
    fn about(&self) -> &'static About {
        &TAB_LIST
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

    fn look_at(&self, _: &Front, _: &mut Window, _: &mut App) {}

    fn apply(&self, theme: &ChromeTheme, cx: &mut App) {
        self.0.update(cx, |it, cx| {
            it.theme = *theme;
            cx.notify();
        });
    }
}

struct List {
    workspace: WeakEntity<Workspace>,
    theme: ChromeTheme,
    focus: FocusHandle,
    scroll: ScrollHandle,
    /// The row the keyboard is at: the tab in front until it is walked away.
    walked: Option<TabId>,
    /// The tab last in front, to be scrolled to when it is another.
    shown: Option<TabId>,
    /// Only while it is on screen.
    following: Option<Subscription>,
}

impl List {
    fn set_shown(&mut self, shown: bool, cx: &mut Context<Self>) {
        let workspace = self.workspace.upgrade().filter(|_| shown);
        self.following = workspace.map(|it| cx.observe(&it, |_, _, cx| cx.notify()));
        (self.walked, self.shown) = (None, None);
        cx.notify();
    }

    /// Outside of the window's own work: a press or a key here is not in it.
    fn tell(
        &self,
        cx: &mut Context<Self>,
        tell: impl FnOnce(&mut Workspace, &mut Context<Workspace>),
    ) {
        let _ = self.workspace.update(cx, tell);
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(workspace) = self.workspace.upgrade() else { return };
        if event.keystroke.modifiers.modified() {
            return;
        }
        let tabs = &workspace.read(cx).tabs;
        let all: Vec<TabId> = tabs.sections().into_iter().flat_map(|it| it.tabs).collect();
        let now = self.walked.filter(|it| all.contains(it)).or(tabs.selected_id());
        let at = all.iter().position(|it| Some(*it) == now).unwrap_or_default();
        let last = all.len().saturating_sub(1);
        let to = match event.keystroke.key.as_str() {
            "up" => at.saturating_sub(1),
            "down" => (at + 1).min(last),
            "home" => 0,
            "end" => last,
            "enter" | "space" => {
                cx.stop_propagation();
                if let Some(now) = now {
                    self.walked = None;
                    self.tell(cx, |it, cx| {
                        it.go_to(now, window, cx);
                        it.focus_front(window, cx);
                    });
                }
                return;
            }
            _ => return,
        };
        cx.stop_propagation();
        self.walked = all.get(to).copied();
        self.scroll.scroll_to_item(self.row_of(self.walked, &workspace, cx));
        cx.notify();
    }

    /// Which child of the list a tab is: each island has a row for its name.
    fn row_of(&self, tab: Option<TabId>, it: &Entity<Workspace>, cx: &App) -> usize {
        let mut row = 0;
        for (index, section) in it.read(cx).tabs.sections().into_iter().enumerate() {
            row += usize::from(index > 0 || section.group.is_some());
            match section.tabs.iter().position(|it| Some(*it) == tab) {
                Some(at) => return row + at,
                None => row += section.tabs.len(),
            }
        }
        0
    }

    // Drawing.

    /// An island's name, or a line where loose tabs follow one.
    fn heading(&self, section: &Section, it: &Workspace, cx: &Context<Self>) -> AnyElement {
        let theme = self.theme;
        let Some(group) = section.group.and_then(|id| it.tabs.group(id)) else {
            let line = div().mx(px(12.0)).my(px(6.0)).h(px(1.0)).bg(theme.border);
            return line.into_any_element();
        };
        let id = group.id;
        let square = div().flex_none().size(px(7.0)).rounded(px(2.0));
        let folded = group.is_collapsed().then(|| icon(Icon::MORE, px(8.0), theme.text3));
        div()
            .id(("island", id.number()))
            .role(Role::Heading)
            .aria_label(format!("{}, {}", group.name, it.tabs.group_words(id)))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.0))
            .px(px(12.0))
            .pt(px(8.0))
            .pb(px(3.0))
            .text_size(px(11.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(theme.text2)
            .child(square.bg(color(group.color.rgb())))
            .child(div().min_w_0().truncate().child(group.name.clone()))
            .children(folded)
            .on_mouse_down(MouseButton::Right, self.menu(Part::Group(id), cx))
            .into_any_element()
    }

    fn menu(
        &self,
        part: Part,
        cx: &Context<Self>,
    ) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
            cx.stop_propagation();
            this.tell(cx, |it, cx| it.part_menu(part, event.position, window, cx));
        })
    }

    fn row(
        &self,
        tab: &Tab,
        it: &Workspace,
        has_keyboard: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let (id, theme) = (tab.id, self.theme);
        let selected = it.tabs.selected_id() == Some(id);
        let walked = has_keyboard && self.walked.map_or(selected, |it| it == id);
        let ground = if selected { theme.row_selected } else { gpui::transparent_black() };
        let agent = it.panes.get(&tab.focused).and_then(Pane::agent);
        let state = tab.activity.state(agent);
        let idle = !tab.activity.is_working() && !tab.activity.needs_attention();
        let tone = island::tone(&tab.activity).map_or(theme.text3, |it| theme.legible(it));
        let title: SharedString = tab.title().to_owned().into();
        let question = tab.activity.question();
        let notice = tab.activity.notice().filter(|it| question.is_none() && **it != *state);
        let tint = tab.color.map(|it| color(it.rgb()));
        let icon_of = tile::tiles(&it.tiles(tab), tint, selected, &theme).relative();
        let under = || {
            let under = div().flex().gap(px(6.0)).pl(px(28.0)).text_size(px(10.0));
            under.text_color(theme.text3)
        };
        let name = div().flex_1().min_w_0();
        let name = name.when(selected, |it| it.font_weight(FontWeight::SEMIBOLD));
        let name = match &question {
            Some(asked) => {
                let asked = name.line_clamp(2).text_ellipsis().child(asked.clone());
                asked.text_color(theme.orange_text)
            }
            None => name.truncate().text_color(theme.text).child(title.clone()),
        };
        let folder = tab.directory.as_deref().map(|folder| it.tilde(folder));
        let mut lines = vec![title.to_string(), state.clone()];
        lines.extend(question.iter().cloned());
        lines.extend(notice.iter().cloned());
        lines.extend(folder);
        // A tab with nothing to say leaves the room to its name.
        let state = (!idle || agent.is_some()).then(|| {
            let state = div().flex_none().text_size(px(10.0)).text_color(tone);
            state.font_weight(FontWeight::MEDIUM).child(state_words(&lines[1], agent.is_some()))
        });
        // With what it asks in the name's place, that and the state go below.
        let (beside, below) = if question.is_some() { (None, state) } else { (state, None) };
        let muted = tab.muted.then(|| icon(Icon::MUTED, px(10.0), theme.text3));
        let first = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(icon_of.children(tile::badge(&tab.activity, theme.card)))
            .child(name)
            .children(muted)
            .children(beside);
        let line = |words: SharedString| div().flex_1().min_w_0().truncate().child(words);
        div()
            .id(("row", id.number()))
            .debug_selector(move || format!("row {}", id.number()))
            .role(Role::ListItem)
            .aria_label(lines[..].join(", "))
            .aria_selected(selected)
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(2.0))
            .mx(px(6.0))
            .px(px(6.0))
            .py(px(5.0))
            .rounded(px(5.0))
            .bg(ground)
            .when(!selected, |it| it.hover(move |style| style.bg(theme.row_hovered)))
            .border_1()
            .border_color(if walked { theme.accent } else { gpui::transparent_black() })
            .child(first)
            .children(question.map(|_| under().child(line(title)).children(below)))
            .children(notice.map(|it| under().child(line(it.to_owned().into()))))
            .tooltip(tip(lines.join("\n"), &theme))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.walked = None;
                this.tell(cx, |it, cx| {
                    it.go_to(id, window, cx);
                    it.focus_front(window, cx);
                });
            }))
            .on_mouse_down(MouseButton::Right, self.menu(Part::Tab(id), cx))
    }
}

/// Beside a row's name there is no room for the agent's, whose picture it has.
fn state_words(state: &str, has_agent: bool) -> SharedString {
    let short = state.split_once(" · ").filter(|_| has_agent).map(|it| it.1);
    short.unwrap_or(state).to_owned().into()
}

impl Render for List {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(workspace) = self.workspace.upgrade() else { return div().into_any_element() };
        let theme = self.theme;
        let selected = workspace.read(cx).tabs.selected_id();
        if std::mem::replace(&mut self.shown, selected) != selected {
            self.walked = None;
            self.scroll.scroll_to_item(self.row_of(selected, &workspace, cx));
        }
        let has_keyboard = self.focus.is_focused(window);
        let cx: &Context<Self> = cx;
        let it = workspace.read(cx);
        let mut rows: Vec<AnyElement> = Vec::new();
        for (index, section) in it.tabs.sections().iter().enumerate() {
            if index > 0 || section.group.is_some() {
                rows.push(self.heading(section, it, cx));
            }
            let tabs = section.tabs.iter().filter_map(|id| it.tabs.get(*id));
            rows.extend(tabs.map(|tab| self.row(tab, it, has_keyboard, cx).into_any_element()));
        }
        let count = it.tabs.len();
        let title = format!("Tabs  {count}");
        div()
            .size_full()
            .flex()
            .flex_col()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .text_size(px(12.0))
            .child(panel_header(title, format!("{count} open"), &theme))
            .child(
                div()
                    .id("list")
                    .role(Role::List)
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .pb(px(8.0))
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .children(rows),
            )
            .into_any_element()
    }
}
