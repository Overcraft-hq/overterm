//! What somebody lays over a pane to ask something about it: an agent in it
//! would do something, and the person says yes or no there. It is the pane's,
//! so it goes wherever that goes and ends with it. It leaves the keyboard where
//! it is, and what the pane shows is seen around it.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnyElement, AnyView, Bounds, Context, FocusHandle, Pixels, Window, canvas, div, prelude::*, px,
};
use overterm_layout::PaneId;

use crate::corner::deaf;
use crate::splits::BAR;
use crate::workspace::Workspace;

/// Free between it and the pane's edges, at least.
const MARGIN: Pixels = px(12.0);

pub(crate) struct Over {
    view: AnyView,
    /// Has the keyboard when something in it has.
    focus: FocusHandle,
    /// Away from where the pane is typed into.
    is_low: bool,
    /// Where it was drawn last, in the window.
    place: Rc<Cell<Option<Bounds<Pixels>>>>,
}

impl Workspace {
    /// Lays `view` over a pane, in the place of one that is there. It is as
    /// large as it asks to be, up to the pane, so it scrolls itself. False: the
    /// pane isn't in this window (`window_of` says which).
    pub fn show_over(
        &mut self,
        pane: PaneId,
        view: AnyView,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(it) = self.panes.get_mut(&pane) else { return false };
        let is_low = it.terminal().is_some_and(|it| it.read(cx).types_high());
        it.over = Some(Over { view, focus: cx.focus_handle(), is_low, place: Rc::default() });
        cx.notify();
        true
    }

    pub fn hide_over(&mut self, pane: PaneId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(over) = self.panes.get_mut(&pane).and_then(|it| it.over.take()) else { return };
        // The person was in it: back to the pane.
        if over.focus.contains_focused(window, cx) {
            self.focus_front(window, cx);
        }
        cx.notify();
    }

    /// Where it lies, of the panes that are drawn: a notice keeps clear of it.
    pub(crate) fn over_place(&self, pane: PaneId) -> Option<Bounds<Pixels>> {
        self.panes.get(&pane)?.over.as_ref()?.place.get()
    }

    /// Under the pane's bar, over all else of it.
    pub(crate) fn over(&self, pane: PaneId) -> Option<AnyElement> {
        let Over { view, focus, is_low, place } = self.panes.get(&pane)?.over.as_ref()?;
        let place = place.clone();
        let measured = canvas(move |bounds, _, _| place.set(Some(bounds)), |_, (), _, _| ());
        let card = div()
            .id("over the pane")
            .track_focus(focus)
            .occlude()
            .relative()
            .max_w_full()
            .max_h_full()
            .overflow_hidden()
            .map(deaf)
            .child(view.clone())
            .child(measured.absolute().inset_0());
        let over = div()
            .absolute()
            .top(BAR)
            .left_0()
            .right_0()
            .bottom_0()
            .p(MARGIN)
            .flex()
            .justify_center()
            .map(|it| if *is_low { it.items_end() } else { it.items_start() })
            .child(card);
        Some(over.into_any_element())
    }
}
