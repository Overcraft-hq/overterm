//! On Linux what is selected is there to be pasted with the middle button, in
//! this program and in any other, and what was copied stays what it is. The
//! system keeps it, as X11's and Wayland's primary selection.

use std::time::Duration;

use gpui::{App, Context, MouseDownEvent, Task, Window};
use gpui_base::input::InputHitArea;
use overterm_text::Kind;

use crate::bridge::Place;
use crate::input::put_at;
use crate::pane::EditorPane;

/// Elsewhere nobody knows of it. A test does, on any system.
const IS_KNOWN: bool = cfg!(any(test, target_os = "linux"));
/// The selection is told when it wasn't changed for so long: not at each step of
/// the pointer.
const RESTS: Duration = Duration::from_millis(100);
/// More is a text, and not something to be pasted.
const MOST: usize = 1 << 20;

#[derive(Default)]
pub(crate) struct Selecting {
    /// Selected to show the person a place, a match or a definition say. What
    /// they selected themselves is still what the button pastes.
    shown: Vec<Place>,
    telling: Option<Task<()>>,
}

impl EditorPane {
    /// Goes there for the person, who selects nothing by it.
    pub(crate) fn show(&mut self, places: Vec<Place>, cx: &mut Context<Self>) {
        self.selecting.shown.clone_from(&places);
        self.go(places, cx);
    }

    /// The selections are others.
    pub(crate) fn primary_looks(&mut self, cx: &mut Context<Self>) {
        if !IS_KNOWN || !self.options.shares_selection {
            return;
        }
        self.selecting.telling = None;
        let places = self.places(cx);
        if places == self.selecting.shown {
            return;
        }
        self.selecting.shown = Vec::new();
        let length: usize = places.iter().map(|(place, _)| place.len()).sum();
        if !(1..=MOST).contains(&length) {
            return;
        }
        self.selecting.telling = Some(cx.spawn(async move |pane, cx| {
            cx.background_executor().timer(RESTS).await;
            let _ = pane.update(cx, |pane, cx| {
                let texts = pane.selected_texts(cx);
                if !texts.is_empty() {
                    system::write(texts.join("\n"), cx);
                }
            });
        }));
    }

    /// The middle button pastes where the pointer is, and not at the caret,
    /// which goes there.
    pub(crate) fn paste_primary(
        &mut self,
        press: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !IS_KNOWN || !self.options.shares_selection || !self.can_edit() {
            return;
        }
        let hit = self.view.read(cx).hit_test(press.position).filter(|hit| !hit.spacer);
        let Some(InputHitArea::Text { offset, .. }) = hit.map(|hit| hit.area) else { return };
        let Some(text) = system::read(cx).filter(|text| !text.is_empty()) else { return };
        cx.stop_propagation();
        self.take_keyboard(window, cx);
        self.end_composing(window, cx);
        let place = offset..offset;
        self.go(vec![(place.clone(), false)], cx);
        self.looked_at(cx);
        let edit = put_at(std::slice::from_ref(&place), &[&*self.fitting(&text)]);
        self.edit(edit, Kind::Command, window, cx);
    }
}

#[cfg(target_os = "linux")]
pub(crate) mod system {
    use gpui::ClipboardItem;

    use super::App;

    pub fn read(cx: &App) -> Option<String> {
        cx.read_from_primary().and_then(|item| item.text())
    }

    pub fn write(text: String, cx: &mut App) {
        cx.write_to_primary(ClipboardItem::new_string(text));
    }
}

/// A test's own, for what the systems without one can't show.
#[cfg(all(test, not(target_os = "linux")))]
pub(crate) mod system {
    use super::App;

    struct Primary(String);

    impl gpui::Global for Primary {}

    pub fn read(cx: &App) -> Option<String> {
        cx.try_global::<Primary>().map(|it| it.0.clone())
    }

    pub fn write(text: String, cx: &mut App) {
        cx.set_global(Primary(text));
    }
}

#[cfg(not(any(test, target_os = "linux")))]
mod system {
    use super::App;

    pub fn read(_: &App) -> Option<String> {
        None
    }

    pub fn write(_: String, _: &mut App) {}
}
