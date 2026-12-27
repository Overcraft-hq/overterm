//! How long something has been in sight as it is.

use std::time::{Duration, Instant};

use gpui::{Bounds, Context, Pixels, Task};

/// So long somebody has to have had a question before him, before a press on it is an
/// answer. Long enough that a click already on its way comes too early.
pub const MOMENT: Duration = Duration::from_millis(700);

/// It is made as something is first drawn and gone in the first frame without it
/// (`Window::use_keyed_state`), so whatever comes back begins anew.
#[derive(Default)]
pub(crate) struct Sight {
    /// Since when it is there; none while its window isn't in front, or not all of it is
    /// in the window.
    since: Option<Instant>,
    /// In its window, and the window on the screen.
    place: Option<[Bounds<Pixels>; 2]>,
    _waiting: Option<Task<()>>,
}

impl Sight {
    /// It was drawn at `place`. If that is somewhere else than before, or its window
    /// only now came to the front, the moment begins anew.
    pub(crate) fn drawn(
        &mut self,
        place: [Bounds<Pixels>; 2],
        is_seen: bool,
        cx: &mut Context<Self>,
    ) {
        let has_moved = self.place.replace(place) != Some(place);
        if !is_seen {
            self.since = None;
        } else if has_moved || self.since.is_none() {
            self.since = Some(cx.background_executor().now());
            self._waiting = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(MOMENT).await;
                let _ = this.update(cx, |_, cx| cx.notify());
            }));
        }
    }

    pub(crate) fn is_long_enough(&self, now: Instant) -> bool {
        self.since.is_some_and(|since| now.saturating_duration_since(since) >= MOMENT)
    }
}
