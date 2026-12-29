//! How full the disks are, looked after while there is a window, whether the page
//! shows or not. One that is almost full is said once, in the corner of the window in
//! front, with the way to what could go. Who isn't there is told as they come back.

use std::collections::BTreeSet;
use std::path::PathBuf;

use gpui::{App, Context, Entity, Subscription, prelude::*};
use overterm_disk::guard::Look;
use overterm_disk::space::{Level, Line, Volume, notice};
use overterm_window::{Corner, Workspace, windows};

use crate::known;
use crate::links::{Link, show};
use crate::panel::DISK;
use crate::reads::Reads;

/// The most checkouts whose disks are asked about.
const MOST: usize = 64;

/// What the person has set of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Low {
    /// So many gigabytes free are little. `None`: Disk is off.
    pub line: Option<f64>,
    pub says: bool,
}

#[derive(Default)]
pub(crate) struct Room {
    /// Whose disks count, by any window.
    checkouts: BTreeSet<PathBuf>,
    /// `None` until the app has it looked after.
    pub(crate) low: Option<Low>,
    look: Option<Look>,
    hearing: Vec<Subscription>,
}

impl Reads {
    /// The disks that these are on count from now on.
    pub(crate) fn minds(
        &self,
        line: f64,
        checkouts: impl IntoIterator<Item = PathBuf>,
        cx: &mut App,
    ) {
        let all = self.room.update(cx, |it, _| {
            if it.checkouts.len() > MOST {
                it.checkouts.clear();
            }
            it.checkouts.extend(checkouts);
            it.checkouts.iter().cloned().collect()
        });
        self.guard.set(Some(Line { gigabytes: line }), all);
    }

    /// Has the disks looked after from now on, and says which is almost full. Again
    /// whenever the person sets it otherwise.
    pub fn looks_after_the_disks(&self, low: Low, cx: &mut App) {
        let is_first = self.room.read(cx).low.is_none();
        self.room.update(cx, |it, _| it.low = Some(low));
        if is_first {
            let (reads, room) = (self.clone(), self.room.downgrade());
            let hears = cx.observe(&self.news, move |_, cx| {
                reads.unmark(cx);
                reads.say_low(cx);
            });
            let reads = self.clone();
            let opens = cx.observe_new::<Workspace>(move |_, window, cx| {
                let Some(window) = window else { return };
                let (active, reads) = (reads.clone(), reads.clone());
                let seen = move |_: &mut Workspace, _: &mut gpui::Window, cx: &mut Context<_>| {
                    let reads = active.clone();
                    cx.defer(move |cx| {
                        reads.look_after(cx);
                        reads.say_low(cx);
                    });
                };
                cx.observe_window_activation(window, seen).detach();
                cx.defer(move |cx| reads.look_after(cx));
            });
            let reads = self.clone();
            let closes = cx.on_window_closed(move |cx, _| reads.look_after(cx));
            let _ = room.update(cx, |it: &mut Room, _| it.hearing = vec![hears, opens, closes]);
        }
        self.look_after(cx);
    }

    /// The disk that the home is on as it was read last, and whether it is almost full.
    /// `None` while nobody looks after the disks.
    pub fn home(&self) -> Option<(Volume, bool)> {
        let line = self.guard.line()?;
        let volume = self.guard.volumes().into_iter().next()?;
        let is_low = line.level(volume.space.available) != Level::Enough;
        Some((volume, is_low))
    }

    /// While there is a window, and Disk is on.
    fn look_after(&self, cx: &mut App) {
        let line = self.room.read(cx).low.and_then(|it| it.line);
        let Some(line) = line.filter(|_| !windows(cx).is_empty()) else {
            let look = self.room.update(cx, |it, _| it.look.take());
            if self.room.read(cx).low.is_some_and(|it| it.line.is_none()) {
                self.guard.set(None, Vec::new());
                self.unmark(cx);
            }
            return drop(look);
        };
        let tops = known::tabs(&self.sampler.context(), cx).all.into_iter().map(|it| it.top);
        self.minds(line, tops, cx);
        let guard = self.guard.clone();
        self.room.update(cx, |it, _| {
            it.look.get_or_insert_with(|| guard.look());
        });
    }

    /// Those that went under the line since, once somebody is there to read it.
    fn say_low(&self, cx: &mut App) {
        let Some(front) = cx.active_window().and_then(|it| it.downcast::<Workspace>()) else {
            return;
        };
        let Some(Low { line: Some(line), says }) = self.room.read(cx).low else { return };
        let line = Line { gigabytes: line };
        let crossed = self.guard.crossed();
        if !says || crossed.is_empty() {
            return;
        }
        // As it is now: it may have room again. The home's comes first.
        let mut all = self.guard.volumes().into_iter();
        let is_low = |space: u64| line.level(space) != Level::Enough;
        let low = all.find(|it| {
            is_low(it.space.available) && crossed.iter().any(|crossed| crossed.id == it.id)
        });
        let Some(volume) = low else { return };
        let (title, words) = notice(&volume, line);
        cx.defer(move |cx| {
            let _ = front.update(cx, |it, window, cx| {
                // The page says it itself.
                if it.shown_page().is_some_and(|it| it.about().id == DISK.id) {
                    return;
                }
                let open = Some("Show in Disk".into());
                let corner = Corner { title: title.into(), words: words.into(), open };
                it.show_corner(corner, |_, window, cx| show(Link::Tools, window, cx), window, cx);
            });
        });
    }

    #[cfg(test)]
    pub(crate) fn is_looked_after(&self, cx: &App) -> bool {
        self.room.read(cx).look.is_some()
    }
}

pub(crate) fn room(cx: &mut App) -> Entity<Room> {
    cx.new(|_| Room::default())
}
