//! A Mac's own preview over the window, of the row that is selected.
//!
//! Space opens it and puts it away, as in the Finder. It has the keyboard while it is
//! up, and gives the list's arrows back: they go on moving the selection, and the
//! preview shows what is selected then.

use std::path::PathBuf;

use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui::{Context, Task, Window};
use overterm_field::here;
#[cfg(not(test))]
use overterm_quick_look as system;
use overterm_quick_look::Arrow;

use crate::panel::FilesPanel;
#[cfg(test)]
use crate::tests::quick_look as system;
use crate::tree::Row;

/// What this list had shown last. It may have been put away since, which the system
/// doesn't say.
pub(crate) struct QuickLook {
    path: PathBuf,
    /// Hears the keys pressed in it, until another list has it.
    _hearing: Task<()>,
}

impl FilesPanel {
    pub fn toggle_quick_look(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.is_quick_looking() {
            self.close_quick_look(cx);
        } else if let Some((_, row)) = self.tree.selected() {
            let row = row.clone();
            self.quick_look(&row, window, cx);
        }
    }

    pub fn quick_look(&mut self, row: &Row, window: &Window, cx: &mut Context<Self>) {
        if row.entry().link.as_ref().is_some_and(|it| it.is_broken) {
            return window.play_system_bell();
        }
        let path = row.path();
        let shown = path.clone();
        let (tell, mut told) = mpsc::unbounded();
        let hearing = cx.spawn_in(window, async move |this, cx| {
            let place = cx.update(|window, _| system::Place::of(window));
            // Between two updates nothing of GPUI's is held, as the panel wants it.
            let is_shown = place.ok().flatten().is_some_and(|it| system::show(&shown, &it, tell));
            while is_shown && let Some(arrow) = told.next().await {
                here::update(&this, cx, |this, _, cx| this.step_in_quick_look(arrow, cx));
            }
            here::update(&this, cx, |this, window, _| {
                this.quick_look = None;
                if !is_shown {
                    window.play_system_bell();
                }
            });
        });
        self.quick_look = Some(QuickLook { path, _hearing: hearing });
    }

    fn step_in_quick_look(&mut self, arrow: Arrow, cx: &mut Context<Self>) {
        match arrow {
            Arrow::Up => self.tree.step(-1),
            Arrow::Down => self.tree.step(1),
            Arrow::Left => self.tree.step_out(),
            Arrow::Right => self.tree.step_in(),
        }
        self.show_selection();
        self.follow_with_quick_look(cx);
        self.read(cx);
        cx.notify();
    }

    /// Shows what is selected now, if it is up.
    pub fn follow_with_quick_look(&mut self, cx: &Context<Self>) {
        if !self.is_quick_looking() {
            return;
        }
        let Some(path) = self.tree.selection().map(ToOwned::to_owned) else { return };
        if let Some(shown) = self.quick_look.as_mut().filter(|it| it.path != path) {
            shown.path.clone_from(&path);
            cx.spawn(async move |_, _| system::change(&path)).detach();
        }
    }

    /// With the list that it is of.
    pub fn close_quick_look(&mut self, cx: &Context<Self>) {
        if self.is_quick_looking() {
            cx.spawn(async move |_, _| system::close()).detach();
        }
        self.quick_look = None;
    }

    fn is_quick_looking(&self) -> bool {
        self.quick_look.is_some() && system::is_shown()
    }
}
