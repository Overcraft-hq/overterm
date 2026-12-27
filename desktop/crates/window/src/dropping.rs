//! A tab dragged down out of the strip, over the panes of the tab in front. The
//! places it can be let go of are drawn: five in one pane are too many to
//! guess. The strip has the pointer all the while, and tells of it.

use gpui::{
    AnyElement, Bounds, BoxShadow, Context, FontWeight, IntoElement, Pixels, Point, Window,
    anchored, black, deferred, div, point, prelude::*, px,
};
use overterm_layout::{PaneId, Rect, TabId, Zone};

use crate::splits::{BAR, bounds, rect};
use crate::strip::Card;
use crate::theme::{color, status};
use crate::workspace::Workspace;

pub(crate) struct Dropping {
    /// The one that is dragged.
    tab: TabId,
    onto: PaneId,
    /// That pane, in the window.
    pane: Rect,
    zone: Zone,
    at: Point<Pixels>,
}

#[cfg(test)]
impl Dropping {
    pub fn zone(&self) -> Zone {
        self.zone
    }
}

impl Workspace {
    /// A tab is dragged, and the pointer is here. True where letting go of it
    /// drops it: over a pane of `target`, the tab that was in front as it was
    /// taken hold of. That one is in front meanwhile, else the dragged one.
    pub(crate) fn drag_over(
        &mut self,
        tab: TabId,
        target: Option<TabId>,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let found = self.dropping_at(tab, target, at);
        let front = match &found {
            Some(found) => self.tabs.of_pane(found.onto).map(|it| it.id),
            None => Some(tab),
        };
        if let Some(front) = front.filter(|it| self.tabs.selected_id() != Some(*it)) {
            self.go_to(front, window, cx);
        }
        if found.is_some() || self.dropping.is_some() {
            cx.notify();
        }
        self.dropping = found;
        self.dropping.is_some()
    }

    fn dropping_at(
        &self,
        tab: TabId,
        target: Option<TabId>,
        at: Point<Pixels>,
    ) -> Option<Dropping> {
        let target = self.tabs.get(target.filter(|it| *it != tab)?)?;
        let area = rect(self.area.get());
        // Nobody drags straight along the strip: as far down as a pane's bar it
        // is still the strip's.
        if self.dropping.is_none() && at.y < self.area.get().top() + BAR {
            return None;
        }
        let panes = match target.zoomed {
            Some(alone) => vec![(alone, area)],
            None => target.panes.layout(area).0,
        };
        let (x, y) = (at.x.into(), at.y.into());
        panes.into_iter().find_map(|(onto, pane)| {
            Some(Dropping { tab, onto, pane, zone: Zone::at(x, y, pane)?, at })
        })
    }

    /// Let go of there; false when it was let go of anywhere else.
    pub(crate) fn drop_dragged(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(Dropping { tab, onto, zone, .. }) = self.dropping.take() else { return false };
        let Some(dropped) = self.tabs.get(tab) else { return true };
        let (alone, name) = (!dropped.is_split(), dropped.custom_title.clone());
        let pane = dropped.focused;
        if self.tabs.drop_onto(tab, onto, zone.direction()) {
            // A name given by hand is the pane's from now on.
            if let Some(pane) = self.panes.get_mut(&pane).filter(|_| alone) {
                pane.name = pane.name.take().or(name);
            }
            self.settle(window, cx);
            self.go_to_pane(pane, window, cx);
        }
        cx.notify();
        true
    }

    /// Esc: the tab stays where it is in the strip.
    pub(crate) fn cancel_dropping(&mut self, cx: &mut Context<Self>) -> bool {
        if self.dropping.take().is_none() {
            return false;
        }
        self.strip.update(cx, |strip, cx| strip.let_go(cx));
        cx.notify();
        true
    }

    /// The places, the tab under the pointer, and how to be rid of it.
    pub(crate) fn dropping_shown(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let Dropping { tab, pane, zone: chosen, at, .. } = self.dropping.as_ref()?;
        let theme = self.theme;
        let works = color(status::WORKING);
        let whole = self.area.get();
        let within = |it: Bounds<Pixels>| Bounds { origin: it.origin - whole.origin, ..it };
        let place = |zone: Zone| -> AnyElement {
            let place = within(bounds(zone.frame(*pane))).dilate(px(-4.0));
            let is_it = zone == *chosen;
            div()
                .absolute()
                .left(place.left())
                .top(place.top())
                .w(place.size.width)
                .h(place.size.height)
                .flex()
                .items_center()
                .justify_center()
                .overflow_hidden()
                .rounded(px(8.0))
                .map(|it| match is_it {
                    true => it
                        .bg(works.opacity(0.22))
                        .border_2()
                        .border_color(works)
                        .font_weight(FontWeight::SEMIBOLD),
                    false => it
                        .border_1()
                        .border_dashed()
                        .border_color(theme.text.opacity(0.25))
                        .text_color(theme.text2),
                })
                .child(div().truncate().child(zone.name()))
                .into_any_element()
        };
        let shadow = BoxShadow::new(px(0.), px(6.), black().opacity(0.4)).blur_radius(px(12.));
        let tab = self.tabs.get(*tab)?;
        let pointer = *at - whole.origin + point(px(12.0), px(12.0));
        // One that isn't in front has no ground of its own.
        let likeness = Card::of(tab, self, cx).draw(None).bg(theme.menu).shadow(vec![shadow]);
        let hint = div().absolute().bottom(px(22.0)).w_full().flex().justify_center().child(
            div()
                .flex()
                .gap(px(5.0))
                .px(px(14.0))
                .py(px(7.0))
                .rounded(px(10.0))
                .bg(theme.menu)
                .border_1()
                .border_color(theme.menu_edge)
                .child("Esc")
                .child(div().text_color(theme.text3).child("cancel")),
        );
        let over = div()
            .relative()
            .w(whole.size.width)
            .h(whole.size.height)
            .text_color(theme.text)
            .children(Zone::ALL.map(place))
            .child(hint)
            .child(div().absolute().left(pointer.x).top(pointer.y).child(likeness));
        Some(deferred(anchored().position(whole.origin).child(over)).with_priority(1))
    }
}
