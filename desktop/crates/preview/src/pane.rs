//! A file that is shown and not edited: read off the interface's thread, read
//! again when it is written, and kept on the screen while that goes on.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::StreamExt as _;
use futures::channel::{mpsc, oneshot};
use gpui::{
    AnyElement, App, Context, Entity, FocusHandle, Focusable, SharedString, Task, Window, div,
    prelude::*,
};
use overterm_field::here;
use overterm_pages::{Document, Password, Refused};
use overterm_platform::process::Processes;
use overterm_platform::{Folder, Platform};
use overterm_reader::{Cancel, size};
use overterm_table::{Scan, Source};
use overterm_text::Rope;

use crate::keys::{self, OpenOutside, Reveal};
use crate::kind::{Kind, Preview};
use crate::look::{Look, control, empty, note};
use crate::model::{ModelView, Scene};
use crate::office::{self, FirstPage};
use crate::pages::{Lock, PagesView, Unlock};
use crate::picture::{Picture, PictureView};
use crate::table::{Opened, TableView};
use crate::threads::on_threads;
use crate::watch::{POLL, Stamp, watch};

/// Reading that takes no longer isn't spoken of.
const QUICK: Duration = Duration::from_millis(250);

/// After a change, until the file is looked at: whoever writes it writes more.
const QUIET: Duration = Duration::from_millis(80);

/// A file that can't be shown is still being written, usually: said only if
/// nothing newer comes.
const STALE: Duration = Duration::from_millis(800);

/// Of models, of a PDF's pages and of pictures, by the names they are built as.
/// What packs the app packs them too.
pub const READERS: [&str; 3] = ["overterm-model", "overterm-page", "overterm-picture"];

/// The programs that read files for a preview, and can do nothing else.
#[derive(Debug, Clone)]
pub struct Readers {
    pub models: overterm_model3d::process::Reader,
    pub pictures: overterm_pictures::Reader,
    pub pages: overterm_pages::Reader,
    /// No program of ours: the system's.
    pub office: FirstPage,
}

impl Readers {
    /// They lie in one folder: beside the app.
    pub fn in_folder(folder: &Path, processes: &Processes) -> Self {
        let [model, page, picture] = READERS;
        let program = |name: &str| folder.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
        Self {
            models: overterm_model3d::process::Reader::new(processes.clone(), program(model)),
            pictures: overterm_pictures::Reader::new(processes.clone(), program(picture)),
            pages: overterm_pages::Reader::new(processes.clone(), program(page)),
            office: office::FIRST_PAGE,
        }
    }
}

pub struct PreviewPane {
    path: PathBuf,
    name: SharedString,
    preview: Preview,
    readers: Readers,
    home: PathBuf,
    look: Look,
    focus: FocusHandle,
    shown: Shown,
    /// Why there is nothing to be seen.
    failed: Option<String>,
    /// Why what is seen isn't the file as it is.
    stale: Option<String>,
    is_unsaved: bool,
    /// What is written in it and not saved, where that can be shown.
    text: Option<Rope>,
    /// What somebody typed to have it opened: here and in the document that is
    /// open, and nowhere else.
    password: Password,
    /// Somebody looks at something else in its place.
    is_hidden: bool,
    reading: Option<Reading>,
    /// The file as it was when it was read last; none, too, when it wasn't
    /// there.
    stamp: Option<Stamp>,
    was_read: bool,
    looking: Option<Task<()>>,
    watching: Option<Task<()>>,
    polling: Option<Task<()>>,
}

enum Shown {
    Nothing,
    Model(Entity<ModelView>),
    Picture(Entity<PictureView>),
    Table(Entity<TableView>),
    Pages(Entity<PagesView>),
    /// Until somebody has its password.
    Locked(Entity<Lock>),
}

struct Reading {
    cancel: Cancel,
    since: Instant,
    bytes: Option<u64>,
    _task: Task<()>,
}

/// Whoever drops it isn't waiting any more.
impl Drop for Reading {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

enum Answer {
    Model(Arc<Scene>),
    Picture(Picture),
    Table(Opened),
    Pages(Box<Document>),
    Locked,
}

impl PreviewPane {
    /// `preview` is what [`Preview::of`] said of the file.
    pub fn open(
        path: PathBuf,
        preview: Preview,
        platform: &Platform,
        readers: Readers,
        look: Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let mut pane = Self {
            path,
            name: name.into(),
            preview,
            readers,
            home: platform.folders().path(Folder::Home).to_owned(),
            look,
            focus: cx.focus_handle(),
            shown: Shown::Nothing,
            failed: None,
            stale: None,
            is_unsaved: false,
            text: None,
            password: Password::default(),
            is_hidden: false,
            reading: None,
            stamp: None,
            was_read: false,
            looking: None,
            watching: None,
            polling: None,
        };
        pane.follow(window, cx);
        pane
    }

    pub fn name(&self) -> SharedString {
        self.name.clone()
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn set_look(&mut self, look: Look, cx: &mut Context<Self>) {
        self.look = look;
        match &self.shown {
            Shown::Nothing => {}
            Shown::Model(view) => view.update(cx, |view, cx| view.set_look(look, cx)),
            Shown::Picture(view) => view.update(cx, |view, cx| view.set_look(look, cx)),
            Shown::Table(view) => view.update(cx, |view, cx| view.set_look(look, cx)),
            Shown::Pages(view) => view.update(cx, |view, cx| view.set_look(look, cx)),
            Shown::Locked(view) => view.update(cx, |view, cx| view.set_look(look, cx)),
        }
        cx.notify();
    }

    /// The file's text is open too, and changed there: this is it, or none
    /// once it is saved. What can show it does; the others show the file, and
    /// say so.
    pub fn set_unsaved(&mut self, text: Option<&Rope>, cx: &mut Context<Self>) {
        self.is_unsaved = text.is_some();
        if self.preview.is_of_the_text() {
            let was = std::mem::replace(&mut self.text, text.cloned());
            if self.text.is_some() {
                self.read(cx);
            } else if was.is_some() {
                self.was_read = false;
                self.look_at_file(cx);
            }
        }
        cx.notify();
    }

    /// Hidden, it reads nothing and nothing in it moves; seen again, it looks
    /// whether the file is the same.
    pub fn set_hidden(&mut self, is_hidden: bool, cx: &mut Context<Self>) {
        self.is_hidden = is_hidden;
        if let Shown::Picture(view) = &self.shown {
            view.update(cx, |view, cx| view.set_hidden(is_hidden, cx));
        }
        match is_hidden {
            true => self.looking = None,
            false => self.look_at_file(cx),
        }
    }

    /// Where somebody types, in the window.
    pub fn typing_places(&self, cx: &App) -> Vec<gpui::Bounds<gpui::Pixels>> {
        match &self.shown {
            Shown::Pages(view) => view.read(cx).typing_places(cx),
            Shown::Locked(view) => view.read(cx).typing_places(cx),
            _ => Vec::new(),
        }
    }

    /// It is about to be another window's.
    pub fn leave_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        (self.watching, self.polling) = (None, None);
        match &self.shown {
            Shown::Nothing | Shown::Table(_) => {}
            Shown::Model(view) => {
                let surface = view.read(cx).surface().clone();
                surface.update(cx, |surface, _| surface.leave_window(window));
            }
            Shown::Picture(view) => {
                let surface = view.read(cx).surface().clone();
                surface.update(cx, |surface, _| surface.leave_window(window));
            }
            Shown::Pages(view) => view.update(cx, |view, cx| view.leave_window(window, cx)),
            Shown::Locked(view) => view.update(cx, |view, _| view.leave_window()),
        }
    }

    /// It is this window's from now on, as it is.
    pub fn enter_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.follow(window, cx);
        cx.notify();
    }

    /// For a check, and for whoever wants to say it: what is shown.
    pub fn is_ready(&self) -> bool {
        !matches!(self.shown, Shown::Nothing | Shown::Locked(_))
    }

    /// How many rows a table has, as far as is known.
    pub fn rows(&self, cx: &App) -> Option<u64> {
        if let Shown::Table(view) = &self.shown { Some(view.read(cx).rows()) } else { None }
    }

    /// Why nothing is shown.
    pub fn failure(&self) -> Option<&str> {
        self.failed.as_deref()
    }

    /// As if it had been read from the file.
    #[cfg(test)]
    pub(crate) fn show_scene(&mut self, scene: Arc<Scene>, cx: &mut Context<Self>) {
        self.show(Answer::Model(scene), cx);
    }

    #[cfg(test)]
    pub(crate) fn model(&self) -> Option<&Entity<ModelView>> {
        if let Shown::Model(view) = &self.shown { Some(view) } else { None }
    }

    #[cfg(test)]
    pub(crate) fn picture(&self) -> Option<&Entity<PictureView>> {
        if let Shown::Picture(view) = &self.shown { Some(view) } else { None }
    }

    #[cfg(test)]
    pub(crate) fn table(&self) -> Option<&Entity<TableView>> {
        if let Shown::Table(view) = &self.shown { Some(view) } else { None }
    }

    #[cfg(test)]
    pub(crate) fn pages(&self) -> Option<&Entity<PagesView>> {
        if let Shown::Pages(view) = &self.shown { Some(view) } else { None }
    }

    #[cfg(test)]
    pub(crate) fn lock(&self) -> Option<&Entity<Lock>> {
        if let Shown::Locked(view) = &self.shown { Some(view) } else { None }
    }

    /// What was drawn of it.
    #[cfg(feature = "diagnose")]
    pub fn seen(&self, cx: &App) -> Option<crate::Seen> {
        match &self.shown {
            Shown::Nothing | Shown::Locked(_) => None,
            Shown::Model(view) => Some(view.read(cx).surface().read(cx).seen.clone()),
            Shown::Picture(view) => Some(view.read(cx).surface().read(cx).seen.clone()),
            Shown::Table(view) => {
                let is_at_rest = view.read(cx).is_at_rest();
                Some(crate::Seen { is_at_rest, ..Default::default() })
            }
            Shown::Pages(view) => {
                let is_at_rest = view.read(cx).is_at_rest();
                Some(crate::Seen { is_at_rest, ..Default::default() })
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn stale(&self) -> Option<&str> {
        self.stale.as_deref()
    }

    /// Reads it, and from now on whenever it changes.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.look_at_file(cx);
        // The asking goes on in the window that it is in by now.
        self.polling = None;
        let (file, home) = (self.path.clone(), self.home.clone());
        let (told, mut changes) = mpsc::unbounded();
        let started =
            cx.background_executor().spawn(async move { watch(&file, Some(&home), told) });
        self.watching = Some(cx.spawn_in(window, async move |pane, cx| {
            let (_watcher, is_whole) = started.await;
            let mut is_watched = is_whole;
            loop {
                let looked = here::update(&pane, cx, |pane, window, cx| {
                    if !is_watched {
                        pane.poll(window, cx);
                    }
                    // Also for what changed before the watching began.
                    pane.look_at_file(cx);
                });
                if looked.is_none() {
                    return;
                }
                let Some(told) = changes.next().await else { return };
                is_watched = told;
            }
        }));
    }

    /// The system doesn't tell: the file is asked.
    fn poll(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.polling.is_some() {
            return;
        }
        self.polling = Some(cx.spawn_in(window, async move |pane, cx| {
            loop {
                cx.background_executor().timer(POLL).await;
                let looked = here::update(&pane, cx, |pane, window, cx| {
                    if window.is_window_active() {
                        pane.look_at_file(cx);
                    }
                });
                if looked.is_none() {
                    return;
                }
            }
        }));
    }

    /// Reads the file if it isn't the one that was read.
    fn look_at_file(&mut self, cx: &mut Context<Self>) {
        if self.is_hidden || self.text.is_some() {
            return;
        }
        let is_first = !self.was_read;
        let path = self.path.clone();
        self.looking = Some(cx.spawn(async move |pane, cx| {
            if !is_first {
                cx.background_executor().timer(QUIET).await;
            }
            let stamp = cx.background_executor().spawn(async move { Stamp::of(&path) }).await;
            let _ = pane.update(cx, |pane, cx| {
                pane.looking = None;
                if pane.text.is_some() {
                    return;
                }
                if stamp != pane.stamp || !pane.was_read {
                    (pane.stamp, pane.was_read) = (stamp, true);
                    pane.read(cx);
                }
            });
        }));
    }

    pub(crate) fn read(&mut self, cx: &mut Context<Self>) {
        let cancel = Cancel::new();
        let (answer, answered) = oneshot::channel();
        let (path, preview, readers) = (self.path.clone(), self.preview, self.readers.clone());
        let (own, text) = (cancel.clone(), self.text.clone());
        let password = self.password.clone();
        let work = move || match read(&path, preview.kind, text, &password, &readers, &own) {
            Ok((read, rest)) => {
                let _ = answer.send(Ok(read));
                if let Some(rest) = rest {
                    rest.run();
                }
            }
            Err(why) => drop(answer.send(Err(why))),
        };
        // A thread of its own: a large file takes a while, and what else the
        // app does in the background has only a few.
        let started = std::thread::Builder::new().name("preview".to_owned()).spawn(work);
        let task = cx.spawn(async move |pane, cx| {
            // For the words that it is being read; and again each second.
            let answered = async {
                match started {
                    Ok(_) => answered.await.ok(),
                    Err(_) => None,
                }
                .unwrap_or_else(|| Err("The file can't be read.".to_owned()))
            };
            let mut answered = std::pin::pin!(futures::FutureExt::fuse(answered));
            let mut wait = QUICK;
            let answer = loop {
                let mut tick = futures::FutureExt::fuse(cx.background_executor().timer(wait));
                futures::select_biased! {
                    answer = answered => break answer,
                    () = tick => {}
                }
                wait = Duration::from_secs(1);
                if pane.update(cx, |_, cx| cx.notify()).is_err() {
                    return;
                }
            };
            let why = match answer {
                Ok(answer) => {
                    let _ = pane.update(cx, |pane, cx| pane.show(answer, cx));
                    return;
                }
                Err(why) => why,
            };
            if pane.read_with(cx, |pane, _| pane.is_ready()).unwrap_or(false) {
                cx.background_executor().timer(STALE).await;
            }
            let _ = pane.update(cx, |pane, cx| pane.fail(why, cx));
        });
        let bytes = self.stamp.map(|stamp| stamp.bytes());
        self.reading = Some(Reading { cancel, since: Instant::now(), bytes, _task: task });
        self.failed = None;
        cx.notify();
    }

    fn show(&mut self, answer: Answer, cx: &mut Context<Self>) {
        self.reading = None;
        (self.failed, self.stale) = (None, None);
        let bytes = self.stamp.map_or(0, |stamp| stamp.bytes());
        let (name, look, focus) = (self.name.clone(), self.look, self.focus.clone());
        match (answer, &self.shown) {
            (Answer::Model(scene), Shown::Model(view)) => {
                view.update(cx, |view, cx| view.replace(scene, bytes, cx));
            }
            (Answer::Model(scene), _) => {
                let view = cx.new(|cx| ModelView::new(name, scene, bytes, look, focus, cx));
                self.shown = Shown::Model(view);
            }
            (Answer::Picture(picture), Shown::Picture(view)) => {
                view.update(cx, |view, cx| view.replace(picture, cx));
            }
            (Answer::Picture(picture), _) => {
                let reader = self.readers.pictures.clone();
                let view = cx.new(|cx| PictureView::new(name, picture, reader, look, focus, cx));
                self.shown = Shown::Picture(view);
            }
            (Answer::Table(opened), Shown::Table(view)) => {
                view.update(cx, |view, cx| view.replace(opened, cx));
            }
            (Answer::Table(opened), _) => {
                let view = cx.new(|cx| TableView::new(name, opened, look, focus, cx));
                self.shown = Shown::Table(view);
            }
            (Answer::Pages(document), Shown::Pages(view)) => {
                view.update(cx, |view, cx| view.replace(*document, cx));
            }
            (Answer::Pages(document), _) => {
                let view = cx.new(|cx| PagesView::new(name, *document, look, focus, cx));
                self.shown = Shown::Pages(view);
            }
            (Answer::Locked, Shown::Locked(view)) => {
                let was_tried = !std::mem::take(&mut self.password).is_empty();
                view.update(cx, |view, cx| view.is_still_locked(was_tried, cx));
            }
            (Answer::Locked, _) => {
                self.password = Password::default();
                let view = cx.new(|_| Lock::new(name, look, focus));
                cx.subscribe(&view, |pane, _, Unlock(password), cx| {
                    pane.password.clone_from(password);
                    pane.read(cx);
                })
                .detach();
                self.shown = Shown::Locked(view);
            }
        }
        if self.is_hidden {
            // It was being read as it was hidden.
            self.set_hidden(true, cx);
        }
        cx.notify();
    }

    fn fail(&mut self, why: String, cx: &mut Context<Self>) {
        self.reading = None;
        if self.is_ready() {
            self.stale = Some(format!(
                "The file as it is now can't be shown: {why} This is the last version that could."
            ));
        } else {
            self.failed = Some(why);
        }
        cx.notify();
    }

    pub(crate) fn stop(&mut self, cx: &mut Context<Self>) {
        self.reading = None;
        self.failed = Some("Stopped before it was read.".to_owned());
        cx.notify();
    }

    fn is_office(&self) -> bool {
        self.preview.kind == Kind::Office
    }

    pub(crate) fn open_outside(&mut self, _: &OpenOutside, cx: &mut Context<Self>) {
        cx.open_with_system(&self.path);
    }

    pub(crate) fn reveal(&mut self, _: &Reveal, cx: &mut Context<Self>) {
        cx.reveal_path(&self.path);
    }

    fn nothing(&self, cx: &mut Context<Self>) -> AnyElement {
        let look = &self.look;
        if let Some(why) = &self.failed {
            let again = control("again", "Read Again")
                .press(look, cx.listener(|pane, _, _, cx| pane.read(cx)));
            if self.is_office() {
                // Where nothing can show them, there is nothing to be tried.
                let ways_out = office::ways_out(look, cx)
                    .when(cfg!(target_os = "macos"), |ways_out| ways_out.child(again));
                return empty(look, why.clone()).child(ways_out).into_any_element();
            }
            return empty(look, why.clone()).child(again).into_any_element();
        }
        let since = self.reading.as_ref().map(|reading| reading.since.elapsed());
        let Some(since) = since.filter(|since| *since >= QUICK) else {
            return div().size_full().into_any_element();
        };
        let bytes = self.reading.as_ref().and_then(|reading| reading.bytes);
        let bytes = bytes.map_or(String::new(), |bytes| format!(" ({})", size(bytes)));
        let time = match since.as_secs() {
            0 | 1 => String::new(),
            seconds => format!(" {seconds} s"),
        };
        let stop = control("stop", "Stop").press(look, cx.listener(|pane, _, _, cx| pane.stop(cx)));
        empty(look, format!("Reading {}{bytes}…{time}", self.name)).child(stop).into_any_element()
    }
}

/// On a thread that may wait: what can be shown, and what there is to do then.
fn read(
    path: &Path,
    kind: Kind,
    text: Option<Rope>,
    password: &Password,
    readers: &Readers,
    cancel: &Cancel,
) -> Result<(Answer, Option<Scan>), String> {
    match kind {
        Kind::Model(_) => {
            let model = readers.models.file(path, cancel).map_err(|error| error.sentence)?;
            Ok((Answer::Model(Arc::new(on_threads(|| Scene::new(model)))), None))
        }
        Kind::Picture(coding) => {
            let extension = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
            let read = readers.pictures.file(path, &extension, coding, cancel)?;
            Ok((Answer::Picture(read.into()), None))
        }
        Kind::Table(written) => {
            let source = text.map_or_else(|| Source::File(path.to_owned()), Source::Text);
            let (opened, rest) = Opened::of(source, written)?;
            Ok((Answer::Table(opened), Some(rest)))
        }
        Kind::Pages => match readers.pages.open(path, password, cancel) {
            Ok(document) => Ok((Answer::Pages(Box::new(document)), None)),
            Err(Refused::Locked) => Ok((Answer::Locked, None)),
            Err(Refused::Sentence(why)) => Err(why),
        },
        Kind::Office => Ok((Answer::Picture(office::read(path, readers.office, cancel)?), None)),
    }
}

impl Focusable for PreviewPane {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for PreviewPane {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = self.look;
        let unsaved = "Your unsaved edits aren't drawn: this is the file as it was saved.";
        let shown = match &self.shown {
            Shown::Nothing => self.nothing(cx),
            Shown::Model(view) => view.clone().into_any_element(),
            Shown::Picture(view) => view.clone().into_any_element(),
            Shown::Table(view) => view.clone().into_any_element(),
            Shown::Pages(view) => view.clone().into_any_element(),
            Shown::Locked(view) => view.clone().into_any_element(),
        };
        div()
            .id("preview")
            // What is shown takes the keys itself.
            .when(matches!(self.shown, Shown::Nothing), |pane| pane.track_focus(&self.focus))
            .size_full()
            .flex()
            .flex_col()
            .bg(look.background)
            .text_color(look.text)
            .children(
                self.stale.clone().map(|words| note(&look, "stale", words, true).border_b_1()),
            )
            .when(self.is_unsaved && !self.preview.is_of_the_text(), |pane| {
                pane.child(note(&look, "unsaved", unsaved, false).border_b_1())
            })
            .child(div().flex_1().min_h_0().child(shown))
            .when(self.is_office(), |pane| {
                pane.key_context(keys::OFFICE)
                    .on_action(cx.listener(|pane, action, _, cx| pane.open_outside(action, cx)))
                    .on_action(cx.listener(|pane, action, _, cx| pane.reveal(action, cx)))
                    .when(self.is_ready(), |pane| pane.child(office::foot(&look, cx)))
            })
    }
}
