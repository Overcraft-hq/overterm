//! What is asked under an island's chip: its settings, and whether a new tab
//! is one of its own. And under a pinned tab, which is an icon: its name.

use std::path::Path;

use gpui::accesskit::{Role, Toggled};
use gpui::{
    AnyElement, BoxShadow, Context, Div, Entity, FontWeight, IntoElement as _, KeyDownEvent,
    MouseDownEvent, Pixels, SharedString, Stateful, Window, anchored, black, deferred, div,
    prelude::*, px, relative,
};
use overterm_field::Field;
use overterm_layout::{Group, GroupId, TabColor};

use crate::groups::Under;
use crate::icons::{Icon, icon};
use crate::strip::Strip;
use crate::theme::{ChromeTheme, color};
use crate::workspace::Workspace;

const WIDE: Pixels = px(320.0);

impl Strip {
    /// Under this island's chip, when something is.
    pub(crate) fn popover(
        &self,
        id: GroupId,
        it: &Workspace,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let under = it.under.as_ref().filter(|it| it.group() == id)?;
        let (group, theme) = (it.tabs.group(id)?, it.theme);
        let content = match under {
            Under::Settings { folder, .. } => {
                self.settings(group, folder.as_deref(), it, cx).into_any_element()
            }
            Under::Belongs { .. } => self.belongs(group, theme, cx).into_any_element(),
        };
        let is_question = matches!(under, Under::Belongs { .. });
        let focus = match under {
            Under::Settings { focus, .. } => Some(focus),
            Under::Belongs { .. } => None,
        };
        let places = self.places.clone();
        let says = if is_question { "Where does this tab belong?" } else { "Group Settings" };
        let panel = panel("under a chip", says, &theme)
            .when_some(focus, |it, focus| it.track_focus(focus))
            .w(WIDE)
            .p(px(14.0))
            .child(content)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                this.walk(event, window, cx);
            }))
            .on_mouse_down_out(cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                // The name on the chip is part of it.
                if !places.get(id).is_some_and(|it| it.contains(&event.position)) {
                    this.tell(cx, |it, cx| it.end_under(window, cx));
                }
            }));
        Some(below(panel))
    }

    /// Under a pinned tab, which has no room for its name.
    pub(crate) fn naming(
        &self,
        field: &Entity<Field>,
        theme: &ChromeTheme,
        cx: &Context<Self>,
    ) -> AnyElement {
        let small = |words: &'static str| div().text_size(px(11.0)).child(words);
        let line = div()
            .flex()
            .items_center()
            .h(px(26.0))
            .px(px(7.0))
            .rounded(px(6.0))
            .bg(theme.card)
            .border_1()
            .border_color(theme.accent)
            .child(div().flex_1().min_w_0().child(field.clone()));
        let title = small("Rename Tab").font_weight(FontWeight::SEMIBOLD);
        let panel = panel("under a tab", "Rename Tab", theme)
            .w(px(224.0))
            .p(px(12.0))
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(title.text_color(theme.text2))
            .child(line)
            .child(small("Empty follows the program's title").text_color(theme.text3))
            // As a press elsewhere does for a name in its place.
            .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                this.tell(cx, |it, cx| it.end_rename(true, window, cx));
            }));
        below(panel)
    }

    fn walk(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "tab" if event.keystroke.modifiers.shift => window.focus_prev(cx),
            "tab" => window.focus_next(cx),
            "escape" => self.tell(cx, |it, cx| {
                it.end_under(window, cx);
                it.focus_front(window, cx);
            }),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn settings(
        &self,
        group: &Group,
        folder: Option<&Path>,
        it: &Workspace,
        cx: &Context<Self>,
    ) -> Div {
        let (id, theme) = (group.id, it.theme);
        let change = |change: fn(&mut Group, bool), now: bool| {
            cx.listener(move |this, _, window, cx| {
                this.tell(cx, |it, cx| {
                    if let Some(group) = it.tabs.group_mut(id) {
                        change(group, !now);
                    }
                    it.settle(window, cx);
                });
            })
        };
        let dots = TabColor::ALL.into_iter().map(|one| {
            let is_it = group.color == one;
            let ring = div().absolute().top(px(-3.0)).left(px(-3.0)).size(px(24.0)).rounded_full();
            let ring = ring.border_2().border_color(theme.text);
            let pick = cx.listener(move |this, _, window, cx| {
                this.tell(cx, |it, cx| {
                    if let Some(group) = it.tabs.group_mut(id) {
                        group.color = one;
                    }
                    it.settle(window, cx);
                });
            });
            stop(one.name(), one.name(), &theme)
                .role(Role::RadioButton)
                .aria_toggled(if is_it { Toggled::True } else { Toggled::False })
                .relative()
                .size(px(18.0))
                .rounded_full()
                .bg(color(one.rgb()))
                .when(is_it, |it| it.child(ring))
                .tooltip(crate::card::tip(one.name(), &theme))
                .on_click(pick)
        });
        // One that is bound says to what, wherever its tabs are now.
        let folder = group.folder.as_deref().or(folder);
        let bound = folder.map(|folder| {
            let is_on = group.folder.is_some();
            let folder = folder.to_owned();
            let named: SharedString = it.tilde(&folder).into();
            let bind = cx.listener(move |this, _, window, cx| {
                this.tell(cx, |it, cx| {
                    if let Some(group) = it.tabs.group_mut(id) {
                        group.folder = (!is_on).then(|| folder.clone());
                    }
                    it.settle(window, cx);
                });
            });
            let words = "Opening this folder opens a tab in the group";
            tick("folder", words, Some(named), is_on, &theme).on_click(bind)
        });
        let takes = group.takes_new_tabs == Some(true);
        // Either way it is an answer: it isn't asked any more.
        let takes = tick("takes", "New tabs opened from this group join it", None, takes, &theme)
            .on_click(change(|group, on| group.takes_new_tabs = Some(on), takes));
        let restores = group.restores;
        let words = "Restore the group's tabs and splits on launch";
        let restores = tick("restores", words, None, restores, &theme)
            .on_click(change(|group, on| group.restores = on, restores));
        let line = || div().h(px(1.0)).bg(theme.border);
        let done = push("Done", true, &theme).on_click(cx.listener(|this, _, window, cx| {
            this.tell(cx, |it, cx| {
                it.end_under(window, cx);
                it.focus_front(window, cx);
            });
        }));
        let hint = it.name_of(id).map(|_| "↩ to confirm the name");
        let hint = div().flex_1().text_size(px(11.0)).text_color(theme.text3).children(hint);
        let title = div().text_size(px(11.0)).font_weight(FontWeight::SEMIBOLD);
        div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(title.text_color(theme.text2).child("Color"))
            .child(div().flex().gap(px(10.0)).px(px(3.0)).children(dots))
            .child(line())
            .children(bound)
            .child(takes)
            .child(restores)
            .child(line())
            .child(div().flex().items_center().child(hint).child(done))
    }

    /// It takes no keys: what is typed is the new tab's.
    fn belongs(&self, group: &Group, theme: ChromeTheme, cx: &Context<Self>) -> Div {
        let answer = |joins: bool| {
            cx.listener(move |this, _, window, cx| {
                this.tell(cx, |it, cx| it.belongs(joins, window, cx));
            })
        };
        let title = div().text_size(px(13.0)).font_weight(FontWeight::SEMIBOLD);
        let name = div().font_weight(FontWeight::SEMIBOLD).truncate().child(group.name.clone());
        let about = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(icon(Icon::DISC, px(9.0), color(group.color.rgb())))
            .child(name)
            .child(
                div().flex_none().text_color(theme.text2).child("holds every tab you have open."),
            );
        let add = format!("Add to {}", group.name);
        let buttons = div()
            .flex()
            .gap(px(8.0))
            .child(push("Keep It Out", false, &theme).on_click(answer(false)))
            .child(push(add, true, &theme).min_w_0().on_click(answer(true)));
        let note = "Asked once per group. Group Settings can change it later.";
        div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(title.child("Where does this tab belong?"))
            .child(about)
            .child(buttons)
            .child(div().text_size(px(11.0)).text_color(theme.text3).child(note))
    }
}

pub(crate) fn panel(id: &'static str, says: &'static str, theme: &ChromeTheme) -> Stateful<Div> {
    let shadow = BoxShadow::new(px(0.), px(6.), black().opacity(0.28)).blur_radius(px(18.));
    div()
        .id(id)
        .role(Role::Dialog)
        .aria_label(says)
        .occlude()
        .tab_group()
        .rounded(px(10.0))
        .bg(theme.menu)
        .border_1()
        .border_color(theme.menu_edge)
        .shadow(vec![shadow])
        .text_color(theme.text)
        .font_weight(FontWeight::NORMAL)
}

/// Under what it is a child of, over all else, and inside the window.
pub(crate) fn below(panel: Stateful<Div>) -> AnyElement {
    let place = anchored().snap_to_window_with_margin(px(8.0)).child(panel);
    let place = deferred(place).with_priority(1);
    div().absolute().left_0().top(relative(1.0)).pt(px(8.0)).child(place).into_any_element()
}

/// Something the keyboard stops at.
fn stop(id: &'static str, says: impl Into<SharedString>, theme: &ChromeTheme) -> Stateful<Div> {
    let ring = theme.accent;
    div()
        .id(id)
        .aria_label(says.into())
        .flex_none()
        .tab_index(0)
        .focus_visible(move |style| style.shadow(vec![around(ring)]))
}

/// A ring just outside of an element, which leaves its size as it is.
fn around(color: gpui::Hsla) -> BoxShadow {
    BoxShadow::new(px(0.), px(0.), color).spread_radius(px(2.0))
}

/// A box to tick, with its words.
pub fn tick(
    id: &'static str,
    words: impl Into<SharedString>,
    more: Option<SharedString>,
    is_on: bool,
    theme: &ChromeTheme,
) -> Stateful<Div> {
    let (words, side): (SharedString, _) = (words.into(), px(14.0));
    let square = div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .mt(px(1.0))
        .size(side)
        .rounded(px(3.5))
        .map(|it| match is_on {
            true => it.bg(theme.accent).child(icon(Icon::CHECK, px(10.0), gpui::white())),
            false => it.bg(theme.icon).border_1().border_color(theme.menu_edge),
        });
    let more = more.map(|it| {
        let more = div().text_size(px(11.0)).text_color(theme.text3).whitespace_nowrap();
        more.overflow_hidden().text_ellipsis_middle().child(it)
    });
    stop(id, words.clone(), theme)
        .role(Role::CheckBox)
        .aria_toggled(if is_on { Toggled::True } else { Toggled::False })
        .rounded(px(4.0))
        .flex()
        .gap(px(8.0))
        .child(square)
        .child(div().flex_1().min_w_0().child(words).children(more))
}

/// A button with words; `first` is what most would press.
pub fn push(words: impl Into<SharedString>, first: bool, theme: &ChromeTheme) -> Stateful<Div> {
    let (words, theme): (SharedString, _) = (words.into(), *theme);
    let ring = theme.accent;
    div()
        .id(words.clone())
        .role(Role::Button)
        .aria_label(words.clone())
        .tab_index(0)
        .focus_visible(move |style| style.shadow(vec![around(ring)]))
        .flex()
        .items_center()
        .h(px(24.0))
        .px(px(10.0))
        .rounded(px(6.0))
        .map(|it| match first {
            true => it.bg(theme.accent).text_color(gpui::white()),
            false => it.bg(theme.icon).hover(move |style| style.bg(theme.row_selected)),
        })
        .child(div().truncate().child(words))
}
