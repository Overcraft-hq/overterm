//! What is laid over a window to type in and go somewhere from: the ground under
//! it, its card, the line that is typed in and the one that says the keys. The
//! switcher of groups is one, and a panel can lay another over the window
//! ([`Workspace::lay_over`]).

use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::{
    AnyView, App, BoxShadow, Context, DismissEvent, Div, Entity, EventEmitter, Focusable, Pixels,
    Render, SharedString, Stateful, Subscription, Window, black, div, prelude::*, px,
};
use overterm_e2e::Node;
use overterm_field::{Field, here};

use crate::icons::{Icon, icon};
use crate::theme::ChromeTheme;
use crate::workspace::Workspace;

/// The card, as large as this or as the window has room for.
pub fn over_card(
    says: &'static str,
    (wide, high): (Pixels, Pixels),
    window: &Window,
    theme: &ChromeTheme,
) -> Stateful<Div> {
    let shadow = BoxShadow::new(px(0.), px(10.), black().opacity(0.35)).blur_radius(px(30.));
    let room = window.viewport_size();
    div()
        .id(says)
        .role(Role::Dialog)
        .aria_label(says)
        .occlude()
        .flex()
        .flex_col()
        .w(wide.min(room.width - px(40.0)))
        .h(high.min(room.height - px(80.0)))
        .rounded(px(14.0))
        .overflow_hidden()
        .bg(theme.menu)
        .border_1()
        .border_color(theme.menu_edge)
        .shadow(vec![shadow])
        .text_color(theme.text)
        .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
}

/// The window behind it, darker. A press there reaches nothing in the window:
/// whoever draws this ends with it.
pub fn over_ground(card: impl IntoElement) -> Div {
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .occlude()
        .flex()
        .items_center()
        .justify_center()
        .bg(black().opacity(0.35))
        .child(card)
}

/// The line at the top, that is typed in.
pub fn over_field(field: &Entity<Field>, theme: &ChromeTheme) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(8.0))
        .h(px(40.0))
        .px(px(12.0))
        .border_b_1()
        .border_color(theme.border)
        .child(icon(Icon::SEARCH, px(14.0), theme.text3))
        .child(div().flex_1().min_w_0().child(field.clone()))
}

/// The line at the foot: each key with what it does.
pub fn over_keys(
    keys: impl IntoIterator<Item = (&'static str, SharedString)>,
    theme: &ChromeTheme,
) -> Div {
    let ink = theme.text;
    let keys = keys.into_iter().map(|(key, does)| {
        let key = div().flex_none().text_color(ink).child(key);
        div().flex().min_w_0().gap(px(5.0)).child(key).child(div().truncate().child(does))
    });
    div()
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
        .children(keys)
}

/// One that a panel laid over the window.
pub(crate) struct Over {
    pub view: AnyView,
    /// What it says of itself to a scenario, where it says anything.
    pub describe: Option<Describe>,
    /// What a scenario's press on one of its nodes does, where it has any.
    pub press: Option<Press>,
    _ending: Subscription,
}

/// What is laid over the window, as a scenario reads it.
pub(crate) type Describe = Rc<dyn Fn(&Window, &App) -> Node>;

/// A press on a node of what is laid over the window: None where it isn't its.
pub(crate) type Press = Rc<dyn Fn(&str, &mut Window, &mut App) -> Option<Result<(), String>>>;

impl Workspace {
    /// Lays it over the window with the keyboard in it, until it says that it is
    /// done, a tab is gone to, or another is laid there.
    pub fn lay_over<V: Render + Focusable + EventEmitter<DismissEvent>>(
        &mut self,
        view: &Entity<V>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.end_rename(true, window, cx);
        (self.under, self.switcher) = (None, None);
        let ending = here::subscribe(view, window, cx, |this, _, _: &DismissEvent, window, cx| {
            this.end_over(window, cx);
        });
        window.focus(&view.focus_handle(cx), cx);
        self.over =
            Some(Over { view: view.clone().into(), describe: None, press: None, _ending: ending });
        cx.notify();
    }

    /// How what is laid over it now says itself to a scenario
    /// ([`Workspace::describe`]).
    pub fn describe_over(&mut self, describe: impl Fn(&Window, &App) -> Node + 'static) {
        if let Some(over) = &mut self.over {
            over.describe = Some(Rc::new(describe));
        }
    }

    /// What a scenario's press on a node of what is laid over it now does.
    pub fn press_over(
        &mut self,
        press: impl Fn(&str, &mut Window, &mut App) -> Option<Result<(), String>> + 'static,
    ) {
        if let Some(over) = &mut self.over {
            over.press = Some(Rc::new(press));
        }
    }

    /// What a panel laid over it.
    pub fn laid_over(&self) -> Option<&AnyView> {
        self.over.as_ref().map(|it| &it.view)
    }

    pub fn end_over(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.over.take().is_some() {
            self.focus_front(window, cx);
            cx.notify();
        }
    }
}
