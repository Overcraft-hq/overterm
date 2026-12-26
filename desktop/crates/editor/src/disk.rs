//! The text and its file: read, saved, and followed as others change it. The
//! rules are the document's (`overterm-text`); here is when each is asked,
//! and what the person is told. Nothing of it waits for the disk.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use futures::StreamExt as _;
use futures::channel::{mpsc, oneshot};
use gpui::{
    AnyElement, Context, PromptLevel, Role, SharedString, Task, Window, div, prelude::*, px,
};
use overterm_platform::watch::{Change, Detail, Watch, Watcher};
use overterm_text::{Conflict, Disk as Found, OpenError, Outcome, Resolution, SaveError};

use crate::bridge::{lines_added_above, sorted};
use crate::pane::{EditorEvent, EditorPane};

/// How often a file is looked at that the system doesn't watch for us, while
/// its window is the one in use. It asks for the file's date and size.
const POLL: Duration = Duration::from_secs(2);

#[derive(Default)]
pub(crate) struct Disk {
    /// Looks and saves go one after another: a look that began before a save
    /// would take it for someone else's.
    busy: Option<Task<()>>,
    wants_look: bool,
    wants_save: bool,
    is_saving: bool,
    /// Who waits for the next save.
    waiting: Vec<oneshot::Sender<bool>>,
    pub(crate) notice: Option<Notice>,
    watching: Option<Task<()>>,
    polling: Option<Task<()>>,
}

/// What the person is asked, or told, in a bar over the text.
#[derive(Debug)]
pub(crate) enum Notice {
    /// Someone else changed the file, and here are unsaved edits. Whether it
    /// was found in saving them.
    Conflict {
        conflict: Box<Conflict>,
        saving: bool,
    },
    Gone,
    /// It couldn't be saved: why.
    NotSaved(String),
    /// It couldn't be looked at: why.
    NotRead(String),
}

/// The folders to watch for a file: its own, and the one a link leads to.
/// Never home nor what home is in: everything a person does happens there.
fn folders(file: &Path, home: Option<&Path>) -> BTreeSet<PathBuf> {
    let home = home.and_then(|home| home.canonicalize().ok());
    [Some(file.to_owned()), file.canonicalize().ok()]
        .into_iter()
        .flatten()
        .filter_map(|file| file.parent()?.canonicalize().ok())
        .filter(|folder| !home.as_ref().is_some_and(|home| home.starts_with(folder)))
        .collect()
}

/// Whether all of the file's folders are watched, and by what.
fn watch(
    file: &Path,
    home: Option<&Path>,
    told: mpsc::UnboundedSender<bool>,
) -> (Option<Watcher>, bool) {
    let all = folders(file, home);
    let mut roots = all.iter();
    let Some(first) = roots.next() else { return (None, false) };
    let watch = roots.fold(Watch::new(first, Detail::Folders), |watch, root| watch.and(root));
    let own = all.clone();
    // Only the folders themselves: below them is somebody else's.
    let watch = watch.skipping(move |folder| !own.contains(folder));
    let watcher = Watcher::start(watch, move |changes| {
        let lost =
            |change: &Change| matches!(change, Change::Unwatched { .. } | Change::RootGone(_));
        let _ = told.unbounded_send(!changes.iter().any(lost));
    });
    let has_home = [Some(file.to_owned()), file.canonicalize().ok()]
        .into_iter()
        .flatten()
        .filter_map(|file| file.parent()?.canonicalize().ok())
        .any(|folder| !all.contains(&folder));
    match watcher {
        Ok(watcher) => (Some(watcher), !has_home),
        Err(_) => (None, false),
    }
}

impl EditorPane {
    /// Follows the file from now on.
    pub(crate) fn follow_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(file) = self.document.file().map(|file| file.path().to_owned()) else { return };
        let home = self.home.clone();
        let (told, mut changes) = mpsc::unbounded();
        let started =
            cx.background_executor().spawn(async move { watch(&file, home.as_deref(), told) });
        self.disk.watching = Some(cx.spawn_in(window, async move |pane, cx| {
            let (_watcher, is_whole) = started.await;
            if !is_whole {
                let _ = pane.update_in(cx, |pane, window, cx| pane.poll(window, cx));
            }
            // What changed before the watching began.
            let mut is_watched = true;
            loop {
                let looked = pane.update_in(cx, |pane, window, cx| {
                    if !is_watched {
                        pane.poll(window, cx);
                    }
                    pane.look_at_file(window, cx);
                });
                if looked.is_err() {
                    return;
                }
                let Some(told) = changes.next().await else { return };
                is_watched = told;
            }
        }));
    }

    /// The system doesn't tell: the file is asked.
    fn poll(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.disk.polling.is_some() {
            return;
        }
        self.disk.polling = Some(cx.spawn_in(window, async move |pane, cx| {
            loop {
                cx.background_executor().timer(POLL).await;
                let looked = pane.update_in(cx, |pane, window, cx| {
                    if window.is_window_active() {
                        pane.look_at_file(window, cx);
                    }
                });
                if looked.is_err() {
                    return;
                }
            }
        }));
    }

    /// Whether someone else changed the file.
    pub fn look_at_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.document.file().is_some() {
            self.disk.wants_look = true;
            self.next_of_disk(window, cx);
        }
    }

    /// Writes the text to its file, off the interface's thread; whether it is
    /// written is what comes back. What keeps it from that is said in a bar.
    pub fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Task<bool> {
        if self.document.file().is_none() || self.is_reading() {
            return Task::ready(false);
        }
        let (done, saved) = oneshot::channel();
        self.disk.waiting.push(done);
        self.disk.wants_save = true;
        self.next_of_disk(window, cx);
        cx.background_executor().spawn(async move { saved.await.unwrap_or(false) })
    }

    fn next_of_disk(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.disk.busy.is_some() {
            return;
        }
        if std::mem::take(&mut self.disk.wants_save) {
            // It looks before it writes.
            self.disk.wants_look = false;
            let waiting = std::mem::take(&mut self.disk.waiting);
            let save = match self.document.save() {
                Ok(save) => save,
                Err(error) => {
                    self.not_saved(error, cx);
                    return answer(waiting, false);
                }
            };
            self.disk.is_saving = true;
            let saved = cx.background_executor().spawn(async move { save.run() });
            self.disk.busy = Some(cx.spawn_in(window, async move |pane, cx| {
                let saved = saved.await;
                let is_saved = saved.is_ok();
                let _ = pane.update_in(cx, |pane, window, cx| {
                    (pane.disk.busy, pane.disk.is_saving) = (None, false);
                    match saved {
                        Ok(saved) => {
                            pane.document.saved(saved);
                            pane.disk.notice = None;
                            cx.emit(EditorEvent::Saved);
                            pane.tell_unsaved(cx);
                        }
                        Err(error) => pane.not_saved(error, cx),
                    }
                    cx.notify();
                    pane.next_of_disk(window, cx);
                });
                answer(waiting, is_saved);
            }));
        } else if std::mem::take(&mut self.disk.wants_look) {
            let Some(file) = self.document.file().cloned() else { return };
            let found = cx.background_executor().spawn(async move { file.look() });
            self.disk.busy = Some(cx.spawn_in(window, async move |pane, cx| {
                let found = found.await;
                let _ = pane.update_in(cx, |pane, window, cx| {
                    pane.disk.busy = None;
                    pane.found(found, window, cx);
                    pane.next_of_disk(window, cx);
                });
            }));
        }
    }

    fn not_saved(&mut self, error: SaveError, cx: &mut Context<Self>) {
        self.disk.notice = Some(match error {
            SaveError::Conflict(conflict) => Notice::Conflict { conflict, saving: true },
            error => Notice::NotSaved(error.to_string()),
        });
        cx.notify();
    }

    fn found(
        &mut self,
        found: Result<Found, OpenError>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let found = match found {
            Ok(found) => found,
            Err(error) => {
                self.disk.notice = Some(Notice::NotRead(error.to_string()));
                cx.notify();
                return;
            }
        };
        if matches!(found, Found::Changed(_)) {
            // What is being composed would go with the text it is in.
            self.end_composing(window, cx);
        }
        let selections = sorted(&self.places(cx));
        let is_same = matches!(found, Found::Same);
        match self.document.looked(found, &selections) {
            // Its word is out already when it asks, or says what went wrong.
            Outcome::Nothing if is_same => {
                if matches!(self.disk.notice, Some(Notice::Gone | Notice::NotRead(_))) {
                    self.disk.notice = None;
                    cx.notify();
                }
            }
            Outcome::Nothing => {}
            Outcome::Reloaded(applied) => {
                self.disk.notice = None;
                self.follow_in_place(applied, window, cx);
            }
            Outcome::Ask(conflict) => {
                let saving =
                    matches!(self.disk.notice, Some(Notice::Conflict { saving: true, .. }));
                self.disk.notice = Some(Notice::Conflict { conflict: Box::new(conflict), saving });
                cx.notify();
            }
            Outcome::Lost => {
                self.disk.notice = Some(Notice::Gone);
                cx.notify();
            }
        }
        self.tell_unsaved(cx);
    }

    /// Someone else's change comes in: what is seen stays where it is.
    fn follow_in_place(
        &mut self,
        applied: overterm_text::Applied,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = self.view.read(cx);
        let top = view.visible_row_range().map_or(0, |rows| rows.start);
        let line = view.line_height().map_or(0.0, |height| f64::from(f32::from(height)));
        let added = lines_added_above(&applied.splices, top);
        let at = view.scroll_y_f64() - added as f64 * line;
        self.follow(applied, window, cx);
        self.view.update(cx, |view, cx| view.set_scroll_y_f64(at, cx));
    }

    pub(crate) fn resolve(
        &mut self,
        resolution: Resolution,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Notice::Conflict { conflict, saving }) = self.disk.notice.take() else { return };
        self.end_composing(window, cx);
        let selections = sorted(&self.places(cx));
        if let Some(applied) = self.document.resolve(&conflict, resolution, &selections) {
            self.follow_in_place(applied, window, cx);
        } else if saving {
            // It was asked in the way of a save, which goes on.
            self.save(window, cx).detach();
        }
        self.tell_unsaved(cx);
        cx.notify();
    }

    /// Whether this can be closed with nothing lost: asked, when there is
    /// something unsaved, and saved if that is the answer.
    pub fn may_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Task<bool> {
        if !self.is_unsaved() {
            return Task::ready(true);
        }
        if self.disk.is_saving {
            // Saved, and closed at once: nobody wants to be asked about that.
            let saved = self.save(window, cx);
            return cx.spawn_in(window, async move |pane, cx| {
                if saved.await {
                    return true;
                }
                match pane.update_in(cx, |pane, window, cx| pane.may_close(window, cx)) {
                    Ok(may) => may.await,
                    Err(_) => false,
                }
            });
        }
        let question = format!("Save the changes to “{}”?", self.name());
        let answer = window.prompt(
            PromptLevel::Warning,
            &question,
            Some("They are lost if you don’t."),
            &["Save", "Don’t Save", "Cancel"],
            cx,
        );
        cx.spawn_in(window, async move |pane, cx| match answer.await {
            Ok(0) => match pane.update_in(cx, |pane, window, cx| pane.save(window, cx)) {
                Ok(saved) => saved.await,
                Err(_) => false,
            },
            Ok(1) => true,
            _ => false,
        })
    }

    /// The bar over the text, when there is something to say or to ask.
    pub(crate) fn notice(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let name = self.name();
        let (words, buttons): (SharedString, Vec<AnyElement>) = match self.disk.notice.as_ref()? {
            Notice::Conflict { .. } => (
                format!("“{name}” changed on disk while you had edits here.").into(),
                vec![
                    self.choice("take", "Take the File’s", cx, |pane, window, cx| {
                        pane.resolve(Resolution::TakeTheirs, window, cx);
                    }),
                    self.choice("keep", "Keep Mine", cx, |pane, window, cx| {
                        pane.resolve(Resolution::KeepMine, window, cx);
                    }),
                ],
            ),
            Notice::Gone => (
                format!("“{name}” is gone from the disk. What is here is saved nowhere else.")
                    .into(),
                vec![self.choice("again", "Save It Again", cx, |pane, window, cx| {
                    pane.save(window, cx).detach();
                })],
            ),
            Notice::NotSaved(why) => (
                format!("“{name}” could not be saved. {why}").into(),
                vec![self.choice("again", "Try Again", cx, |pane, window, cx| {
                    pane.save(window, cx).detach();
                })],
            ),
            Notice::NotRead(why) => (
                format!("“{name}” could not be read again. {why}").into(),
                vec![self.choice("again", "Try Again", cx, |pane, window, cx| {
                    pane.look_at_file(window, cx);
                })],
            ),
        };
        Some(self.bar(words, buttons).bg(self.look.warning).into_any_element())
    }

    pub(crate) fn bar(
        &self,
        words: SharedString,
        buttons: Vec<AnyElement>,
    ) -> gpui::Stateful<gpui::Div> {
        div()
            .id("notice")
            .role(Role::Alert)
            .aria_label(words.clone())
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .min_h(px(30.))
            .px(px(12.))
            .py(px(4.))
            .border_b_1()
            .border_color(self.look.border)
            .text_size(px(12.))
            .line_height(px(18.))
            .child(div().flex_1().min_w_0().child(words))
            .children(buttons)
    }

    fn choice(
        &self,
        id: &'static str,
        name: &'static str,
        cx: &mut Context<Self>,
        does: fn(&mut Self, &mut Window, &mut Context<Self>),
    ) -> AnyElement {
        self.button(id, name, name)
            .flex_none()
            .border_1()
            .border_color(self.look.border)
            .text_color(self.look.text)
            .on_click(cx.listener(move |pane, _, window, cx| does(pane, window, cx)))
            .into_any_element()
    }

    #[cfg(test)]
    pub(crate) fn asks(&self) -> Option<&Notice> {
        self.disk.notice.as_ref()
    }
}

fn answer(waiting: Vec<oneshot::Sender<bool>>, is_saved: bool) {
    for one in waiting {
        let _ = one.send(is_saved);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_itself_is_not_watched() {
        let home = tempfile::tempdir().unwrap();
        let home = home.path().canonicalize().unwrap();
        let project = home.join("project");
        std::fs::create_dir(&project).unwrap();
        for file in [home.join("a"), project.join("b")] {
            std::fs::write(file, "").unwrap();
        }
        assert_eq!(folders(&home.join("a"), Some(&home)), [].into());
        assert_eq!(folders(&project.join("b"), Some(&home)), [project.clone()].into());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(home.join("a"), project.join("link")).unwrap();
            assert_eq!(folders(&project.join("link"), Some(&home)), [project].into());
        }
    }
}
