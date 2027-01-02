//! The place at the right of the window, for one view at a time. A view is a
//! [`Panel`] that [`Stands::Right`]: with that it has its button at the strip's
//! end, its key and its place, and nothing here knows of it. Which one shows, and
//! how wide, are `overterm-layout`'s ([`Aside`]).

use std::rc::Rc;

use gpui::{
    App, Context, CursorStyle, IntoElement, MouseButton, MouseDownEvent, StyleRefinement, Window,
    div, prelude::*, px,
};
use overterm_layout::{Aside, Front};

use crate::card::{GAP, card};
use crate::panel::{About, Panel, Stands};
use crate::sidebar::Edge;
use crate::workspace::Workspace;

/// A terminal beside it has so many columns before the view has more than its least.
const COLUMNS: u16 = 80;
/// As wide as these are where no terminal says it.
const USUAL: f32 = 660.0;
/// What is beside it gets no narrower, as long as there is room for both.
const LEAST: f32 = 440.0;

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
        self.change_aside_beside(change, None, window, cx);
    }

    /// As [`change_aside`](Self::change_aside), but the sidebar's panel `keeps`, where it
    /// is the one on screen, stays beside what comes, however tight.
    fn change_aside_beside(
        &mut self,
        change: impl FnOnce(&mut Aside, &[&str]),
        keeps: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let keeps =
            keeps.is_some_and(|id| self.shown_panel().is_some_and(|it| it.about().id == id));
        let had = self.has_keyboard(self.shown_aside(), window, cx);
        let before = self.aside.clone();
        let views = self.at_right();
        change(&mut self.aside, &views);
        if self.aside == before {
            return;
        }
        let came = self.aside.stands.len() >= before.stands.len()
            && self.aside.shown(&views) != before.shown(&views);
        // It is what the person asked for: where there is no room, what was there goes.
        if came && self.page.is_some() && self.is_tight(window, cx) {
            self.set_page(None, window, cx);
        }
        if came && !keeps && self.is_tight(window, cx) {
            self.put_panel_away(window, cx);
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

    /// Brings a view the sidebar's panel `from` opened for one of its rows: the panel stays
    /// beside it, since its row says what the view shows, and where there is no room for
    /// both and the terminal, the terminal is the narrower — as by the window's edge.
    pub fn show_aside_from(
        &mut self,
        from: &str,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.at_right().contains(&id) {
            self.change_aside_beside(|aside, _| aside.show(id), Some(from), window, cx);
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
        let wants = if self.shown_page().is_some() && self.peek.is_none() {
            LEAST
        } else {
            let terminal = self.front_terminal().and_then(|it| it.read(cx).width_of(COLUMNS));
            terminal.map_or(USUAL, f32::from).max(LEAST)
        };
        (whole - self.column_width(window), Front { wants, least: LEAST })
    }

    /// Whether a view shows and there is no room for what is in front too.
    fn is_tight(&self, window: &Window, cx: &App) -> bool {
        let (room, front) = self.aside_room(window, cx);
        self.shown_aside().is_some() && !front.has_room(room)
    }

    /// A page came, or the sidebar's panel: where a view has no room any more, that goes.
    pub(crate) fn put_view_away(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_tight(window, cx) {
            self.change_aside(|aside, _| aside.stands.clear(), window, cx);
        }
    }

    /// The view on screen and how wide it is.
    pub(crate) fn aside_width(&self, window: &Window, cx: &App) -> Option<(&Rc<dyn Panel>, f32)> {
        let view = self.shown_aside()?;
        let (room, front) = self.aside_room(window, cx);
        Some((view, self.aside.width(view.about().id, room, front)))
    }

    /// A card of its own beside what is in front.
    pub(crate) fn aside_shown(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let (view, width) = self.aside_width(window, cx)?;
        let theme = self.theme;
        let whole = StyleRefinement::default().size_full();
        let card = card(&theme, theme.card, view.view().cached(whole)).size_full();
        // The gap beside it is what widens it.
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
        Some(aside.relative().flex_none().h_full())
    }

    fn take_aside(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let Some((view, width)) = self.aside_width(window, cx) else { return };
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
