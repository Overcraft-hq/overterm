//! The text and its file: read, saved, and followed as others change it. The
//! rules are the document's (`overterm-text`); here is when each is asked,
//! and what the person is told. Nothing of it waits for the disk.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use futures::StreamExt as _;
use futures::channel::{mpsc, oneshot};
use gpui::{
    AnyElement, Context, Pixels, PromptLevel, Role, SharedString, Task, Window, div, prelude::*, px,
};
use overterm_platform::watch::{Change, Concern, Following, Reach, Watchers};
use overterm_text::{Conflict, Disk as Found, OpenError, Outcome, Resolution, SaveError};

use crate::bridge::{lines_added_above, sorted};
use crate::elsewhere::{Going, Went};
use crate::pane::{EditorEvent, EditorPane};
use crate::places::top;

/// How often a file is looked at that the system doesn't watch for us, while
/// its window is the one in use. It asks for the file's date and size.
const POLL: Duration = Duration::from_secs(2);
/// What the words of a bar have at least, before its buttons go under them.
const WORDS: Pixels = px(220.);

#[derive(Default)]
pub(crate) struct Disk {
    /// Looks and saves go one after another: a look that began before a save
    /// would take it for someone else's.
    pub(crate) busy: Option<Task<()>>,
    wants_look: bool,
    wants_save: bool,
    is_saving: bool,
    /// The file is to be made: it isn't there.
    pub(crate) wants_file: bool,
    /// Where Save As goes, in place of the next save.
    wants_elsewhere: Option<Going>,
    /// Who waits for the next save.
    waiting: Vec<oneshot::Sender<bool>>,
    pub(crate) notice: Option<Notice>,
    watching: Option<Task<()>>,
    /// How often the interface had to do with that.
    #[cfg(test)]
    pub(crate) heard: usize,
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

/// What a file goes by: its own name, and that of what a link leads to, each
/// in its real folder, as changes are told.
fn names(file: &Path) -> BTreeSet<PathBuf> {
    let folder = file.parent().and_then(|folder| folder.canonicalize().ok());
    let own = folder.zip(file.file_name()).map(|(folder, name)| folder.join(name));
    own.into_iter().chain(file.canonicalize()).collect()
}

/// The folder to watch for the file of this name. None for one in the home
/// folder itself, or in what that is in: everything a person does happens
/// there.
///
/// `from_top`: that of the whole checkout, when it is in one. For Windows,
/// where no folder above a watched one can be renamed: a file open in a
/// worktree would keep it from moving. Elsewhere that is no matter, and costs
/// (docs/rust.md, The editor).
pub(crate) fn place(name: &Path, home: Option<&Path>, from_top: bool) -> Option<(PathBuf, Reach)> {
    let is_the_persons = |folder: &Path| home.is_some_and(|home| home.starts_with(folder));
    let folder = name.parent().filter(|folder| !is_the_persons(folder))?;
    // Not a disk's top either.
    let mut above = folder
        .ancestors()
        .take(if from_top { 64 } else { 0 })
        .take_while(|above| !is_the_persons(above) && above.parent().is_some());
    // A worktree has a file there, a repository a folder.
    let top = above.find(|above| above.join(".git").symlink_metadata().is_ok());
    Some(match top {
        Some(top) => (top.to_owned(), Reach::All),
        None => (folder.to_owned(), Reach::Itself),
    })
}

/// Has `told` hear when the file may have changed, and whether more will be
/// told; and whether all of what it goes by is watched. Of other files it
/// hears nothing.
fn follow(
    file: &Path,
    (watchers, home): &(Watchers, PathBuf),
    told: &mpsc::UnboundedSender<bool>,
) -> (Vec<Following>, bool) {
    let (names, home) = (names(file), home.canonicalize().ok());
    let following: Vec<_> = names
        .iter()
        .filter_map(|name| {
            let (root, reach) = place(name, home.as_deref(), cfg!(windows))?;
            watchers.follow(&root, reach, hears(name.clone(), told.clone())).ok()
        })
        .collect();
    let is_whole = !names.is_empty() && following.len() == names.len();
    (following, is_whole)
}

/// Looks through a watcher's changes, on its thread, for those of one file.
fn hears(name: PathBuf, told: mpsc::UnboundedSender<bool>) -> impl Fn(&[Change]) + Send + Sync {
    let date = |name: &Path| {
        std::fs::metadata(name).ok().map(|about| (about.modified().ok(), about.len()))
    };
    let seen = Mutex::new(date(&name));
    move |changes| {
        let goes_on = match changes.iter().map(|change| change.concerns(&name)).max() {
            None | Some(Concern::None) => return,
            // More happened than was told, as in a build.
            Some(Concern::Perhaps) => {
                let now = date(&name);
                let mut seen = seen.lock().unwrap_or_else(PoisonError::into_inner);
                if std::mem::replace(&mut *seen, now) == now {
                    return;
                }
                true
            }
            Some(Concern::Itself) => true,
            Some(Concern::Lost) => false,
        };
        let _ = told.unbounded_send(goes_on);
    }
}

impl EditorPane {
    /// Follows the file from now on.
    pub(crate) fn follow_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(file) = self.file().map(Path::to_owned) else { return };
        let Some(watchers) = self.watchers.clone() else { return };
        self.disk.polling = None;
        let (told, mut changes) = mpsc::unbounded();
        let started =
            cx.background_executor().spawn(async move { follow(&file, &watchers, &told) });
        self.disk.watching = Some(cx.spawn_in(window, async move |pane, cx| {
            let (_following, is_whole) = started.await;
            if !is_whole {
                let _ = pane.update_in(cx, |pane, window, cx| pane.poll(window, cx));
            }
            // What changed before the watching began.
            let mut is_watched = true;
            loop {
                let looked = pane.update_in(cx, |pane, window, cx| {
                    #[cfg(test)]
                    {
                        pane.disk.heard += 1;
                    }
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
        if self.document.file().is_some() || self.is_missing() {
            self.disk.wants_look = true;
            self.next_of_disk(window, cx);
        }
    }

    /// Formats the text if that is wanted, and writes it to its file, off the
    /// interface's thread; whether it is written is what comes back. What
    /// keeps it from that is said in a bar.
    pub fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Task<bool> {
        if self.document.file().is_none() || self.is_reading() {
            return Task::ready(false);
        }
        let Some(formatted) = self.format_first(window, cx) else { return self.write(window, cx) };
        // It is on its way: closed now, nobody is asked about it.
        self.disk.is_saving = true;
        cx.spawn_in(window, async move |pane, cx| {
            formatted.await;
            match pane.update_in(cx, |pane, window, cx| pane.write(window, cx)) {
                Ok(written) => written.await,
                Err(_) => false,
            }
        })
    }

    fn write(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Task<bool> {
        let (done, saved) = oneshot::channel();
        self.disk.waiting.push(done);
        self.disk.wants_save = true;
        self.next_of_disk(window, cx);
        cx.background_executor().spawn(async move { saved.await.unwrap_or(false) })
    }

    /// Writes the text to `path`, as [`EditorPane::save_to`] asks.
    pub(crate) fn go_elsewhere(
        &mut self,
        path: PathBuf,
        replaces: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> oneshot::Receiver<Went> {
        let (went, comes) = oneshot::channel();
        self.disk.wants_elsewhere = Some(Going { path, replaces, went });
        self.next_of_disk(window, cx);
        comes
    }

    fn write_elsewhere(&mut self, going: Going, window: &mut Window, cx: &mut Context<Self>) {
        let Going { path, replaces, went } = going;
        let save = match self.document.save_as(&path, replaces) {
            Ok(save) => save,
            Err(error) => {
                let _ = went.send(Went::of(error));
                return self.next_of_disk(window, cx);
            }
        };
        self.disk.is_saving = true;
        let saved = cx.background_executor().spawn(async move {
            let saved = save.run();
            (saved, top(&path).map(Path::to_owned))
        });
        self.disk.busy = Some(cx.spawn_in(window, async move |pane, cx| {
            let (saved, top) = saved.await;
            let _ = pane.update_in(cx, |pane, window, cx| {
                (pane.disk.busy, pane.disk.is_saving) = (None, false);
                let went_there = match saved {
                    Ok(saved) => {
                        pane.document.saved(saved);
                        pane.disk.notice = None;
                        pane.is_elsewhere(top, window, cx);
                        cx.emit(EditorEvent::Saved);
                        pane.tell_unsaved(cx);
                        Went::There
                    }
                    Err(SaveError::Conflict(conflict)) => {
                        pane.not_saved(SaveError::Conflict(conflict), cx);
                        Went::Asked
                    }
                    Err(error) => Went::of(error),
                };
                let _ = went.send(went_there);
                cx.notify();
                pane.next_of_disk(window, cx);
            });
        }));
    }

    pub(crate) fn next_of_disk(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.disk.busy.is_some() {
            return;
        }
        if let Some(going) = self.disk.wants_elsewhere.take() {
            self.write_elsewhere(going, window, cx);
        } else if std::mem::take(&mut self.disk.wants_save) {
            // It looks before it writes.
            self.disk.wants_look = false;
            let waiting = std::mem::take(&mut self.disk.waiting);
            let save = match self.document.save() {
                Ok(save) => save,
                Err(error) => {
                    self.disk.is_saving = false;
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
                            if let Some(server) = &pane.service.server {
                                server.saved();
                            }
                            pane.disk.notice = None;
                            pane.asks_for_marks(cx);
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
        } else if std::mem::take(&mut self.disk.wants_file) {
            self.read_missing(true, window, cx);
        } else if std::mem::take(&mut self.disk.wants_look) {
            let Some(file) = self.document.file().cloned() else {
                return self.read_missing(false, window, cx);
            };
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
                self.asks_for_marks(cx);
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
        self.aim_ends();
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
            // Where there is little room the buttons are under the words.
            .flex_wrap()
            .items_center()
            .gap_x(px(8.))
            .gap_y(px(4.))
            .min_h(px(30.))
            .px(px(12.))
            .py(px(4.))
            .border_b_1()
            .border_color(self.look.border)
            .text_size(px(12.))
            .line_height(px(18.))
            .child(div().flex_grow(1.).flex_shrink(1.).flex_basis(WORDS).min_w_0().child(words))
            .children(buttons)
    }

    pub(crate) fn choice(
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
            .debug_selector(|| id.to_owned())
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
    fn a_file_is_watched_by_its_folder_or_its_checkouts_top_and_never_by_home() {
        let place_of = |file: &Path, home: &Path, from_top| {
            names(file).iter().map(|name| place(name, Some(home), from_top)).collect::<Vec<_>>()
        };
        let home = tempfile::tempdir().unwrap();
        let home = home.path().canonicalize().unwrap();
        let (tree, deep) = (home.join("work/tree"), home.join("work/tree/src/deep"));
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::write(tree.join(".git"), "gitdir: elsewhere").unwrap();
        for file in ["a", "work/b", "work/tree/c", "work/tree/src/deep/d"] {
            std::fs::write(home.join(file), "").unwrap();
        }
        // The dotfiles' own repository makes no checkout of all that is there.
        std::fs::create_dir(home.join(".git")).unwrap();
        let itself = |folder: &Path| vec![Some((folder.to_owned(), Reach::Itself))];
        let all = vec![Some((tree.clone(), Reach::All))];
        for from_top in [false, true] {
            assert_eq!(place_of(&home.join("a"), &home, from_top), [None]);
            assert_eq!(place_of(&home.join("work/b"), &home, from_top), itself(&home.join("work")));
        }
        assert_eq!(place_of(&deep.join("d"), &home, false), itself(&deep));
        assert_eq!(place_of(&deep.join("d"), &home, true), all);
        assert_eq!(place_of(&tree.join("c"), &home, true), all);
        #[cfg(unix)]
        {
            let link = home.join("work/link");
            std::os::unix::fs::symlink(deep.join("d"), &link).unwrap();
            let both = [itself(&home.join("work")), all].concat();
            assert_eq!(place_of(&link, &home, true), both);
            std::os::unix::fs::symlink(home.join("a"), tree.join("out")).unwrap();
            assert!(place_of(&tree.join("out"), &home, true).contains(&None));
        }
    }

    #[test]
    fn only_what_may_be_the_files_is_passed_on() {
        let folder = tempfile::tempdir().unwrap();
        let folder = folder.path().canonicalize().unwrap();
        let file = folder.join("a");
        std::fs::write(&file, "").unwrap();
        let (told, mut changes) = mpsc::unbounded();
        let hears = hears(file.clone(), told);
        let mut after = |change: Change| {
            hears(&[change]);
            changes.try_recv().ok()
        };
        let rescan = Change::Rescan(folder.clone());
        assert_eq!(after(Change::RootGone(folder.join("b"))), None);
        assert_eq!(after(rescan.clone()), None, "as it was");
        std::fs::write(&file, "more").unwrap();
        assert_eq!(after(rescan.clone()), Some(true));
        assert_eq!(after(rescan), None);
        assert_eq!(after(Change::RootGone(folder)), Some(false));
    }
}
