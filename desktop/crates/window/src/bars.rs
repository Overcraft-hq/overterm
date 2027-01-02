//! The two bars an island puts at the foot of what is in front: one line typed
//! into all of its tabs, and the strip narrowed to it. They are bars and not
//! questions, for one works on in them.

use ghostty_vt::{Key, Modifiers};
use gpui::{
    AnyElement, Context, Entity, Focusable as _, FontWeight, IntoElement, Pixels, SharedString,
    Subscription, Window, div, prelude::*, px,
};
use overterm_field::{Field, FieldEvent, here};
use overterm_layout::{Group, GroupId, Mark, Tab};

use crate::card::tip;
use crate::commands::FocusGroup;
use crate::icons::{Icon, icon};
use crate::pane::Pane;
use crate::theme::{color, status};
use crate::workspace::Workspace;

pub(crate) struct Broadcast {
    group: GroupId,
    pub field: Entity<Field>,
    _listening: Subscription,
}

/// Which of an island's tabs a line goes to, and why not to the others.
pub(crate) struct Reach<'a> {
    to: Vec<&'a Tab>,
    pub held: Vec<(&'a Tab, &'static str)>,
}

impl Reach<'_> {
    fn words(&self, group: &Group) -> String {
        let count = self.to.len();
        let tabs = if count == 1 { "tab" } else { "tabs" };
        let mut said = format!("Broadcasting to {count} {tabs} in {}", group.name);
        for (index, (tab, why)) in self.held.iter().enumerate() {
            let before = if index == 0 { ", but not to " } else { ", " };
            said += &format!("{before}“{}” ({why})", tab.title());
        }
        said
    }
}

impl Workspace {
    /// Asked anew at every line: tabs come and go, and an agent begins to ask.
    pub(crate) fn reach(&self, group: GroupId) -> Reach<'_> {
        let mut reach = Reach { to: Vec::new(), held: Vec::new() };
        for tab in self.tabs.in_group(group) {
            let pane = self.panes.get(&tab.focused);
            if pane.and_then(Pane::terminal).is_none() {
                reach.held.push((tab, "a file"));
            } else if pane.is_some_and(Pane::is_suspended) {
                reach.held.push((tab, "it is suspended"));
            } else if tab.activity.mark() == Mark::Waiting {
                // Return would take the answer that is marked.
                reach.held.push((tab, "it asks something"));
            } else {
                reach.to.push(tab);
            }
        }
        reach
    }

    pub(crate) fn begin_broadcast(
        &mut self,
        group: GroupId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_page(None, window, cx);
        let field = cx.new(|cx| Field::new("Type a line for every tab in the group", cx));
        self.color_field(&field, cx);
        let listening =
            here::subscribe(&field, window, cx, |this, field, event, window, cx| match event {
                FieldEvent::Entered(_) => this.send_line(cx),
                FieldEvent::Escaped => this.end_broadcast(window, cx),
                event => this.field_said(field, event, cx),
            });
        window.focus(&field.focus_handle(cx), cx);
        self.broadcast = Some(Broadcast { group, field, _listening: listening });
        cx.notify();
    }

    /// The bar stays for the next one.
    fn send_line(&mut self, cx: &mut Context<Self>) {
        let Some(Broadcast { group, field, .. }) = &self.broadcast else { return };
        let (group, field) = (*group, field.clone());
        let line = field.read(cx).text().to_owned();
        if line.trim().is_empty() {
            return;
        }
        let to = self.reach(group).to;
        let panes = to.iter().filter_map(|it| self.panes.get(&it.focused)?.terminal());
        for terminal in panes.cloned().collect::<Vec<_>>() {
            terminal.update(cx, |terminal, cx| {
                terminal.paste_text(&line, cx);
                terminal.press(Key::Enter, Modifiers::NONE, cx);
            });
        }
        field.update(cx, |field, cx| field.set_text("", cx));
        cx.notify();
    }

    fn end_broadcast(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Broadcast { field, .. }) = self.broadcast.take() else { return };
        if field.focus_handle(cx).is_focused(window) {
            self.focus_front(window, cx);
        }
        cx.notify();
    }

    /// Its island is gone, or is out of sight.
    pub(crate) fn settle_broadcast(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(group) = self.broadcast.as_ref().map(|it| it.group) else { return };
        if self.tabs.group(group).is_none_or(Group::is_stashed) {
            self.end_broadcast(window, cx);
        }
    }

    // Drawing.

    pub(crate) fn broadcast_bar(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let broadcast = self.broadcast.as_ref()?;
        let group = self.tabs.group(broadcast.group)?;
        let theme = &self.theme;
        let reach = self.reach(group.id);
        let agents = reach.to.iter().any(|tab| {
            tab.panes.leaves().iter().any(|it| self.panes.get(it).and_then(Pane::agent).is_some())
        });
        let mut words = reach.words(group);
        if agents {
            words += ". An agent gets the text only once you press ↩";
        }
        let line = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(icon(Icon::BROADCAST, px(14.0), color(status::SIGNAL)))
            .child(div().flex_1().min_w_0().child(broadcast.field.clone()))
            .child(self.way_out("stop", "Stop", "Esc", cx, Self::end_broadcast));
        let words = div().text_size(px(11.0)).text_color(theme.text2).child(words);
        let bar = div().flex().flex_col().gap(px(6.0)).px(px(12.0)).py(px(9.0));
        let edge = color(status::SIGNAL).opacity(0.5);
        Some(bar.bg(theme.card).border_t_1().border_color(edge).child(line).child(words))
    }

    pub(crate) fn focus_bar(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let group = self.tabs.focused_group()?;
        let (id, theme) = (group.id, self.theme);
        let held: Vec<&Tab> = self.tabs.iter().filter(|it| self.tabs.is_held(it)).collect();
        let quiet = |words: SharedString| div().truncate().text_color(theme.text2).child(words);
        let count = (!held.is_empty()).then(|| {
            let named = held.iter().map(|tab| {
                let note = tab.activity.notice().unwrap_or_else(|| tab.activity.words().into());
                format!("{}: {note}", tab.title())
            });
            div()
                .id("held")
                .flex_none()
                .px(px(6.0))
                .rounded_full()
                .bg(theme.icon)
                .text_color(theme.text2)
                .font_weight(FontWeight::MEDIUM)
                .child(format!("{} held", held.len()))
                .tooltip(tip(named.collect::<Vec<_>>().join("\n"), &theme))
        });
        let says = if held.is_empty() {
            "Other groups' news is held. What waits for you always comes through."
        } else {
            "Held until you leave focus. What waits for you always comes through."
        };
        let key = self.key_of::<FocusGroup>(cx).unwrap_or_default();
        let leave = self.way_out("leave focus", "Leave", key, cx, move |it, window, cx| {
            it.toggle_focus(id, window, cx);
        });
        let named = div().flex_none().font_weight(FontWeight::MEDIUM);
        Some(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(8.0))
                .h(HEIGHT)
                .px(px(12.0))
                .bg(theme.card)
                .border_t_1()
                .border_color(theme.border)
                .text_size(px(11.0))
                .child(icon(Icon::FOCUS, px(13.0), color(group.color.rgb())))
                .child(named.child(format!("Focusing on {}", group.name)))
                .children(count)
                .child(quiet(says.into()).flex_1())
                .child(leave),
        )
    }

    /// What ends the mode a bar is of, and the key that does too.
    fn way_out(
        &self,
        id: &'static str,
        name: &'static str,
        key: impl Into<SharedString>,
        cx: &Context<Self>,
        does: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> AnyElement {
        let (theme, key): (_, SharedString) = (self.theme, key.into());
        div()
            .id(id)
            .role(gpui::accesskit::Role::Button)
            .aria_label(name)
            .flex()
            .flex_none()
            .gap(px(6.0))
            .px(px(6.0))
            .rounded(px(4.0))
            .hover(move |style| style.bg(theme.row_hovered))
            .text_size(px(11.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme.text2)
            .child(name)
            .child(div().font_weight(FontWeight::NORMAL).text_color(theme.text3).child(key))
            .on_click(cx.listener(move |this, _, window, cx| does(this, window, cx)))
            .into_any_element()
    }
}

const HEIGHT: Pixels = px(28.0);
