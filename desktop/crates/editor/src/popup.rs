//! What is shown at a place of the text: completions, what a server says of a
//! word, a call's parameters. It lies over everything, is never outside the
//! window, and never has the keyboard.

use gpui::{
    AnyElement, App, AvailableSpace, Bounds, Context, Element, ElementId, Entity, GlobalElementId,
    InspectorElementId, IntoElement, LayoutId, Pixels, Position, Size, Style, Styled, Window,
    deferred, point, px, size,
};

use crate::pane::EditorPane;

/// Between it and the line it is about.
const GAP: Pixels = px(3.);
/// Between it and the window's edge.
const EDGE: Pixels = px(4.);
/// Less than this beside it is no room for more.
const NARROW: Pixels = px(200.);

/// Made once it is known how large it may be.
pub(crate) type Child = Box<dyn FnOnce(Size<Pixels>) -> AnyElement>;

/// An element that is no larger than this, nor than there is room for.
pub(crate) fn child(
    element: impl Styled + IntoElement + 'static,
    (width, height): (f32, f32),
) -> Child {
    Box::new(move |most| {
        let element = element.max_w(most.width.min(px(width)));
        element.max_h(most.height.min(px(height))).into_any_element()
    })
}

pub(crate) struct Popup {
    /// The part of a line it is about, in the window.
    at: Bounds<Pixels>,
    above: bool,
    /// How far its left edge is before the place's.
    before: Pixels,
    child: Option<Child>,
    /// What goes beside it where there is room.
    beside: Option<Child>,
    /// What goes on the other side of the line where there is room.
    opposite: Option<Child>,
}

impl Popup {
    pub fn new(at: Bounds<Pixels>, child: Child) -> Self {
        let (before, child) = (px(0.), Some(child));
        Self { at, above: false, before, child, beside: None, opposite: None }
    }

    /// Over its line, if there is room.
    pub fn above(mut self) -> Self {
        self.above = true;
        self
    }

    pub fn before(mut self, before: Pixels) -> Self {
        self.before = before;
        self
    }

    pub fn beside(mut self, child: Option<Child>) -> Self {
        self.beside = child;
        self
    }

    pub fn opposite(mut self, child: Option<Child>) -> Self {
        self.opposite = child;
        self
    }

    pub fn shown(self) -> AnyElement {
        deferred(self).with_priority(1).into_any_element()
    }
}

fn measured(
    child: Child,
    most: Size<Pixels>,
    window: &mut Window,
    cx: &mut App,
) -> (AnyElement, Size<Pixels>) {
    let mut element = child(most);
    let room = size(AvailableSpace::MaxContent, AvailableSpace::MaxContent);
    let size = element.layout_as_root(room, window, cx);
    (element, size)
}

impl Element for Popup {
    type RequestLayoutState = ();
    type PrepaintState = Vec<AnyElement>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let style = Style { position: Position::Absolute, ..Default::default() };
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Vec<AnyElement> {
        let all = window.viewport_size();
        let over = self.at.top() - GAP - EDGE;
        let under = all.height - EDGE - self.at.bottom() - GAP;
        let width = all.width - EDGE * 2.;
        let height = over.max(under);
        let Some(child) = self.child.take().filter(|_| height > px(0.) && width > px(0.)) else {
            return Vec::new();
        };
        let (mut main, its) = measured(child, size(width, height), window, cx);
        let (first, second) = if self.above { (over, under) } else { (under, over) };
        let fits = its.height <= first || (its.height > second && first >= second);
        let is_above = fits == self.above;
        let top = if is_above { self.at.top() - GAP - its.height } else { self.at.bottom() + GAP };
        let left = (self.at.left() - self.before).min(all.width - EDGE - its.width).max(EDGE);
        main.prepaint_at(point(left, top), window, cx);
        let mut shown = vec![main];

        let after = all.width - EDGE - (left + its.width + GAP);
        let ahead = left - GAP - EDGE;
        let wide = if after >= NARROW || after >= ahead { after } else { ahead };
        if let Some(child) = self.beside.take().filter(|_| wide >= NARROW) {
            // It ends or begins where the other does.
            let high = if is_above { top + its.height - EDGE } else { all.height - EDGE - top };
            let (mut beside, size) = measured(child, size(wide, high), window, cx);
            let x = if wide == after { left + its.width + GAP } else { left - GAP - size.width };
            let y = if is_above { top + its.height - size.height } else { top };
            beside.prepaint_at(point(x, y), window, cx);
            shown.push(beside);
        }

        let room = if is_above { under } else { over };
        if let Some(child) = self.opposite.take().filter(|_| room > px(0.)) {
            let (mut other, its) = measured(child, size(width, height), window, cx);
            // Cut, it would say half of what it is.
            if its.height <= room {
                let left = self.at.left().min(all.width - EDGE - its.width).max(EDGE);
                let over = self.at.top() - GAP - its.height;
                let top = if is_above { self.at.bottom() + GAP } else { over };
                other.prepaint_at(point(left, top), window, cx);
                shown.push(other);
            }
        }
        shown
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        shown: &mut Vec<AnyElement>,
        window: &mut Window,
        cx: &mut App,
    ) {
        for one in shown {
            one.paint(window, cx);
        }
    }
}

impl EditorPane {
    /// Where a place is in the window, as wide as nothing and as high as its
    /// line; None when it isn't seen. As it was last drawn: what is shown
    /// there is drawn again if that wasn't so any more
    /// ([`mind_popups`](Self::mind_popups)).
    pub(crate) fn line_at(&self, place: usize, cx: &App) -> Option<Bounds<Pixels>> {
        let view = self.view.read(cx);
        let (area, height) = (view.text_bounds()?, view.line_height()?);
        let origin = view.range_to_bounds(&(place..place))?.origin;
        let gutter = view.text_origin_offset().unwrap_or_default();
        let is_seen = origin.y > area.top() - height / 2.
            && origin.y < area.bottom() - height / 2.
            && origin.x >= area.left() + gutter - px(1.)
            && origin.x <= area.right();
        is_seen.then(|| Bounds::new(origin, size(px(0.), height)))
    }

    /// After a frame: the text may have been scrolled in it.
    pub(crate) fn mind_popups(pane: &Entity<Self>, window: &mut Window, cx: &mut App) {
        let this = pane.read(cx);
        if this.popups.iter().any(|(place, at)| this.line_at(*place, cx) != *at) {
            let pane = pane.clone();
            window.defer(cx, move |_, cx| pane.update(cx, |_, cx| cx.notify()));
        }
    }

    /// All that is shown over the text; at each frame.
    pub(crate) fn popups(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        self.popups.clear();
        let list = self.completion_popup(cx);
        let hints = self.signature_box(cx);
        let main = match (list, hints) {
            (Some(list), hints) => Some(list.opposite(hints.map(|(_, hints)| hints))),
            (None, Some((caret, hints))) => {
                self.pin(caret, cx).map(|at| Popup::new(at, hints).above())
            }
            (None, None) => None,
        };
        let shown = [main, self.hover_popup(cx)].into_iter().flatten();
        shown.map(Popup::shown).collect()
    }

    /// The place's line, for something to be shown at it.
    pub(crate) fn pin(&mut self, place: usize, cx: &App) -> Option<Bounds<Pixels>> {
        let at = self.line_at(place, cx);
        self.popups.push((place, at));
        at
    }
}
