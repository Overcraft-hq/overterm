//! The place at the right of the window, for one view at a time. A view is a
//! [`Panel`] that [`Stands::Right`]: with that it has its button at the strip's
//! end, its key and its place, and nothing here knows of it. Which one shows, and
//! how wide, are `overterm-layout`'s ([`Aside`]).

use std::rc::Rc;

use gpui::{
    App, BoxShadow, Context, CursorStyle, Div, IntoElement, MouseButton, MouseDownEvent, Stateful,
    StyleRefinement, Window, black, div, prelude::*, px,
};
use overterm_layout::{Aside, Front, Lies};

use crate::card::{GAP, RADIUS, card};
use crate::panel::{About, Panel, Stands};
use crate::sidebar::Edge;
use crate::workspace::Workspace;

/// A terminal beside it has so many columns at least.
const COLUMNS: u16 = 80;
/// As wide as these are where no terminal says it.
const USUAL: f32 = 660.0;
/// A page beside it gets no narrower, as long as there is room for both.
const PAGE: f32 = 440.0;

impl Workspace {
    fn at_right(&self) -> Vec<&'static str> {
        self.abouts(Stands::Right).map(|it| it.id).collect()
    }

    pub(crate) fn abouts(&self, stands: Stands) -> impl Iterator<Item = &'static About> {
        self.panels.iter().map(|it| it.about()).filter(move |it| it.stands == stands)
    }

    /// The view on screen at the right.
    pub fn shown_aside(&self) -> Option<&Rc<dyn Panel>> {
        self.panel(self.aside.shown(&self.at_right())?)
    }

    /// Something about the place is another. A view that goes gives the keyboard
    /// back.
    pub(crate) fn change_aside(
        &mut self,
        change: impl FnOnce(&mut Aside, &[&str]),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let had = self.has_keyboard(self.shown_aside(), window, cx);
        let before = self.aside.clone();
        let views = self.at_right();
        change(&mut self.aside, &views);
        if self.aside == before {
            return;
        }
        // One came where there is no room for the page too: it is what the person asked for.
        let came = self.aside.stands.len() >= before.stands.len();
        if came && self.page.is_some() && self.shown_aside().is_some() && self.is_tight(window, cx)
        {
            self.set_page(None, window, cx);
        }
        self.tell_panels(window, cx);
        if had && !self.has_keyboard(self.shown_aside(), window, cx) {
            self.focus_front(window, cx);
        }
        self.host.clone().keep_aside(&self.aside, cx);
        cx.notify();
    }

    /// Brings a view to the place, and leaves the keyboard where it is.
    pub fn show_aside(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.at_right().contains(&id) {
            self.change_aside(|aside, _| aside.show(id), window, cx);
        }
    }

    /// For the view's own ×: the place is again whose it was before.
    pub fn close_aside(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.change_aside(|aside, _| aside.close(id), window, cx);
    }

    // Drawing.

    /// What the place shares with what is in front, and what that needs of it.
    fn aside_room(&self, window: &Window, cx: &App) -> (f32, Front) {
        // Beside each of the three columns, and at both ends.
        let whole = f32::from(window.viewport_size().width - GAP * 4.0);
        let front = if self.shown_page().is_some() && self.peek.is_none() {
            Front::Narrows(PAGE)
        } else {
            let terminal = self.front_terminal().and_then(|it| it.read(cx).width_of(COLUMNS));
            Front::Keeps(terminal.map_or(USUAL, f32::from))
        };
        (whole - self.column_width(window), front)
    }

    /// Whether a view and what is in front haven't room for both.
    fn is_tight(&self, window: &Window, cx: &App) -> bool {
        let (room, front) = self.aside_room(window, cx);
        !front.has_room(room)
    }

    /// A page came: where a view has no room beside it, that goes.
    pub(crate) fn make_room_for_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.shown_page().is_some() && self.shown_aside().is_some() && self.is_tight(window, cx)
        {
            self.change_aside(|aside, _| aside.stands.clear(), window, cx);
        }
    }

    /// The view on screen and how it lies.
    pub(crate) fn aside_lies(&self, window: &Window, cx: &App) -> Option<(&Rc<dyn Panel>, Lies)> {
        let view = self.shown_aside()?;
        let (room, front) = self.aside_room(window, cx);
        Some((view, self.aside.lies(view.about().id, room, front)))
    }

    /// A card of its own beside the tab, or over it.
    pub(crate) fn aside_shown(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let (view, Lies { width, is_over }) = self.aside_lies(window, cx)?;
        let theme = self.theme;
        let whole = StyleRefinement::default().size_full();
        let card = card(&theme, theme.card, view.view().cached(whole)).size_full();
        // The gap beside it is what widens it; over the tab there is none.
        let handle = div()
            .id("the right place's edge")
            .absolute()
            .top_0()
            .left(-GAP)
            .w(GAP)
            .h_full()
            .occlude()
            .cursor(CursorStyle::ResizeLeftRight)
            .on_mouse_down(MouseButton::Left, cx.listener(Self::take_aside));
        let aside = div().id("the right place").w(px(width)).child(card).child(handle);
        let shadow = BoxShadow::new(px(0.), px(4.), black().opacity(0.3)).blur_radius(px(16.));
        let lies_over = |it: Stateful<Div>| {
            it.absolute().top(GAP).bottom(GAP).right(GAP).rounded(RADIUS).shadow(vec![shadow])
        };
        Some(match is_over {
            true => lies_over(aside).occlude(),
            false => aside.relative().flex_none().h_full(),
        })
    }

    fn take_aside(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let Some((view, Lies { width, .. })) = self.aside_lies(window, cx) else { return };
        let id = view.about().id;
        if event.click_count == 2 {
            self.resizing = None;
            return self.change_aside(|aside, _| aside.reset_width(id), window, cx);
        }
        self.resizing = Some(Edge::Aside(f32::from(event.position.x) + width));
        cx.notify();
    }

    /// Its edge, which is held at `right` less its width, is at `x`.
    pub(crate) fn drag_aside(&mut self, right: f32, x: f32, window: &Window, cx: &App) {
        let (room, front) = self.aside_room(window, cx);
        if let Some(id) = self.shown_aside().map(|it| it.about().id) {
            self.aside.drag(id, right - x, room, front);
        }
    }
}
