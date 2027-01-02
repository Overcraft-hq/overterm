//! A view of the app's over the whole window: something is filled in there, and nothing of
//! the window hears a key or a press until it has gone. It isn't in the window's own part of
//! the tree, so no key of a page or of a terminal has to be held back: none gets there.

use gpui::{
    AnyView, App, Context, FocusHandle, IntoElement, MouseButton, Window, deferred, div, point,
    prelude::*, px,
};

use std::rc::Rc;

use crate::Node;
use crate::workspace::Workspace;

pub(crate) struct Sheet {
    view: AnyView,
    /// Where the keyboard goes in it.
    first: FocusHandle,
    /// All of it.
    focus: FocusHandle,
    /// What had the keyboard before.
    before: Option<FocusHandle>,
    /// How it says itself to a scenario, under the `sheet` node.
    describe: Option<DescribeSheet>,
}

/// How a sheet says itself to a scenario.
type DescribeSheet = Rc<dyn Fn(&App) -> Vec<Node>>;

impl Workspace {
    /// Lays `view` over the window, in the place of one that is there. `first` has the
    /// keyboard, and again whenever something behind it took it.
    pub fn show_sheet(
        &mut self,
        view: impl Into<AnyView>,
        first: FocusHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let stood = self.sheet.take();
        let before = stood.map_or_else(|| window.focused(cx), |it| it.before);
        // A question that stands over it keeps the keyboard until it is answered.
        if self.confirming.is_none() {
            window.focus(&first, cx);
        }
        let focus = cx.focus_handle();
        self.sheet = Some(Sheet { view: view.into(), first, focus, before, describe: None });
        cx.notify();
    }

    /// How the sheet shown now says itself to a scenario ([`Workspace::describe`]): its
    /// fields, under the `sheet` node.
    pub fn describe_sheet(&mut self, describe: impl Fn(&App) -> Vec<Node> + 'static) {
        if let Some(sheet) = &mut self.sheet {
            sheet.describe = Some(Rc::new(describe));
        }
    }

    /// What the sheet shown says of itself.
    pub(crate) fn sheet_nodes(&self, cx: &App) -> Vec<Node> {
        let describe = self.sheet.as_ref().and_then(|it| it.describe.clone());
        describe.map(|it| it(cx)).unwrap_or_default()
    }

    /// It goes, and the keyboard is where it was.
    pub fn hide_sheet(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(stood) = self.sheet.take() else { return };
        match &stood.before {
            Some(before) => window.focus(before, cx),
            None => self.focus_front(window, cx),
        }
        cx.notify();
    }

    pub fn has_sheet(&self) -> bool {
        self.sheet.is_some()
    }

    pub(crate) fn sheet_shown(
        &self,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<impl IntoElement + use<>> {
        let Sheet { view, first, focus, .. } = self.sheet.as_ref()?;
        // Something behind it took the keyboard: a tab that opened, a program.
        let is_asked = self.confirming.is_some();
        if !is_asked && window.focused(cx).is_some() && !focus.contains_focused(window, cx) {
            let (first, focus) = (first.clone(), focus.clone());
            window.defer(cx, move |window, cx| {
                // As it is laid over the window it isn't drawn yet.
                if !focus.contains_focused(window, cx) && !first.is_focused(window) {
                    window.focus(&first, cx);
                }
            });
        }
        let size = window.viewport_size();
        let over = div()
            .occlude()
            .w(size.width)
            .h(size.height)
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::black().opacity(0.35))
            .track_focus(focus)
            // The keyboard stays where it is, whatever is pressed beside it.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .child(view.clone());
        let over = gpui::anchored().position(point(px(0.0), px(0.0))).child(over);
        Some(deferred(over).with_priority(4))
    }
}
