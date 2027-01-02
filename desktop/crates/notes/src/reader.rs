//! The reading view: a note, a base or a canvas as Obsidian shows it, and a drawing on
//! Excalidraw's canvas (`drawn.rs`), drawn by the app's own page
//! (`Resources/notes`) in the system's web view. What is drawn is the text as
//! the editor holds it; the page goes nowhere and loads nothing but the app's
//! files and the vault's (`serve`), and what is pressed in it is said here.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use futures::StreamExt as _;
use futures::channel::{mpsc, oneshot};
use gpui::{
    AnyElement, App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, Focusable, Hsla,
    KeyDownEvent, Render, SharedString, Subscription, Task, Window, canvas, div, prelude::*, px,
};
use jiff::ZonedDateTime;
use overterm_field::edit::Find;
use overterm_field::here;
use overterm_notes::code;
use overterm_notes::index::Index;
use overterm_notes::live::To;
use overterm_notes::mention::Mention;
use overterm_notes::parser;
use overterm_notes::vault::{Kind, Vault, title};
use overterm_webview::{Answer, Own, Place, WebView, quoted};
use overterm_window::Workspace;
use serde_json::Value;

use crate::book::{Book, lets_go};
use crate::drawn::{self, Board, Picture};
use crate::finding::{FindNext, FindPrevious, Finding, PLACE};
use crate::hub::Notes;
use crate::links::{self, Goes};
use crate::render::{self, Drawing, Look};
use crate::{plane, remote, serve};

/// A press in the page is the system's view's: how soon the window hears of it.
const EVERY: Duration = Duration::from_millis(200);
/// What a press on code may name.
const LONGEST_CODE: usize = 400;
const NO_CANVAS: &str = "This isn’t a canvas that can be read. What is in the file is under Text.";
const ELSEWHERE: &str =
    "The reading view is laid in the window on a Mac only, for now. The note’s text is under Text.";

/// What the reader's owner does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReaderEvent {
    /// The task on this line, from 0, is ticked, or unticked: the one that says
    /// these words.
    Tick { line: usize, words: String },
    /// Another note is read, at a heading or a block of it.
    Read { file: PathBuf, anchor: Option<String> },
    /// Another file of the vault is opened as the window opens one.
    Open(PathBuf),
    /// A place in a checkout's code is shown, counted from 1.
    Code { file: PathBuf, line: Option<usize>, column: Option<usize> },
    /// A block's command is asked about, and run in a terminal.
    Run(String),
    /// The notes that have it are listed.
    Tag(String),
    /// Something was drawn on the file's text `over`, which with that is `text`.
    Drawn { over: Arc<str>, text: Arc<str> },
}

pub struct Reader {
    hub: Entity<Notes>,
    file: PathBuf,
    /// A base and a canvas have a page of their own: a base's views, run over the vault,
    /// and a canvas's cards on their plane; a drawing has Excalidraw.
    pub(crate) kind: Kind,
    pub(crate) look: Look,
    /// Nothing until the editor has read the file.
    pub(crate) text: Option<Arc<str>>,
    book: Option<(Entity<Book>, Subscription)>,
    pub(crate) focus: FocusHandle,
    pub(crate) is_hidden: bool,
    /// Something of the window's lies over it.
    is_covered: bool,
    pub(crate) view: Option<Rc<WebView>>,
    /// The vault its page may load from.
    root: Arc<Mutex<Option<PathBuf>>>,
    /// Which laying of the view is the last one.
    laid: Rc<Cell<u64>>,
    /// The page can be asked to draw.
    pub(crate) is_ready: bool,
    /// It has drawn once: before that it is blank.
    pub(crate) is_drawn: bool,
    /// What a drawing's page has.
    pub(crate) board: Board,
    /// What is drawn, or will be once the page is ready, and of which text.
    drawing: Option<(Arc<str>, Arc<str>)>,
    /// Its text is none that can be drawn.
    is_unread: bool,
    /// The page was asked to draw and hasn't said that it did.
    is_behind: bool,
    /// Goes on paper once it is drawn: to where the person says there, or into this file.
    printing: Option<Option<PathBuf>>,
    /// The pictures asked of a drawing, until it is on its canvas.
    pub(crate) pictures: Vec<Picture>,
    /// Gone to once it is drawn.
    anchor: Option<String>,
    pub(crate) finding: Option<Finding>,
    /// What didn't work, until something else is done.
    pub(crate) failed: Option<SharedString>,
    making: Option<Task<()>>,
    hearing: Option<Task<()>>,
    polling: Option<Task<()>>,
    covers: Option<Subscription>,
    left: Option<Subscription>,
    _hub: Subscription,
    /// What the page was asked to run.
    #[cfg(test)]
    pub ran: Vec<String>,
    #[cfg(test)]
    pub printed: Vec<Option<PathBuf>>,
}

impl EventEmitter<ReaderEvent> for Reader {}

impl Focusable for Reader {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// The view is where it was laid, until nobody lays it there.
struct Laid {
    view: Rc<WebView>,
    last: Rc<Cell<u64>>,
    own: u64,
}

impl Drop for Laid {
    fn drop(&mut self) {
        if self.last.get() == self.own {
            self.view.place(None);
        }
    }
}

impl Reader {
    pub fn new(
        hub: Entity<Notes>,
        file: PathBuf,
        look: Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let kind = Kind::of(&file.to_string_lossy());
        let hears = cx.observe(&hub, |this, _, cx| this.choose_book(cx));
        lets_go(cx, |this| this.book.as_ref().map(|it| it.0.clone()));
        let mut this = Self {
            hub,
            file,
            kind,
            look,
            text: None,
            book: None,
            focus: cx.focus_handle(),
            is_hidden: true,
            is_covered: false,
            view: None,
            root: Arc::default(),
            laid: Rc::default(),
            is_ready: false,
            is_drawn: false,
            board: Board::default(),
            drawing: None,
            is_unread: false,
            is_behind: false,
            printing: None,
            pictures: Vec::new(),
            anchor: None,
            finding: None,
            failed: None,
            making: None,
            hearing: None,
            polling: None,
            covers: None,
            left: None,
            _hub: hears,
            #[cfg(test)]
            ran: Vec::new(),
            #[cfg(test)]
            printed: Vec::new(),
        };
        this.enter_window(window, cx);
        this
    }

    /// The same for a file whose text is a drawing's, though its name says a note.
    #[must_use]
    pub fn of_drawing(mut self) -> Self {
        self.kind = Kind::Drawing;
        self
    }

    // The window.

    /// It is about to be another window's: the system's view is this one's.
    pub fn leave_window(&mut self) {
        (self.view, self.hearing, self.polling) = (None, None, None);
        (self.covers, self.left) = (None, None);
        (self.is_ready, self.is_drawn, self.is_covered) = (false, false, false);
        self.printing = None;
        self.pictures.clear();
        self.wipe();
    }

    pub fn enter_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.covers = window.root::<Workspace>().flatten().map(|workspace| {
            cx.observe(&workspace, |this, workspace, cx| {
                let is_covered = workspace.read(cx).is_covered();
                if this.is_covered != is_covered {
                    this.is_covered = is_covered;
                    cx.notify();
                }
            })
        });
        // A press elsewhere in the window: the page lets go of the keyboard,
        // which the system would leave with it.
        self.left = Some(cx.on_focus_out(&self.focus, window, |this: &mut Self, _, _, _| {
            if let Some(view) = &this.view {
                view.give_keyboard_back();
            }
        }));
        if !self.is_hidden {
            self.make_view(window, cx);
        }
        self.poll(window, cx);
        cx.notify();
    }

    fn make_view(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (said, mut heard) = mpsc::unbounded::<String>();
        let root = self.root.clone();
        let page = match self.kind {
            Kind::Base => serve::BASE,
            Kind::Canvas => serve::CANVAS,
            Kind::Drawing => serve::DRAW,
            _ => serve::PAGE,
        };
        let own = Own {
            scheme: render::SCHEME,
            serves: Arc::new(move |asked| {
                let root = root.lock().unwrap_or_else(PoisonError::into_inner).clone();
                serve::serve(asked, root.as_deref())
            }),
            hears: if self.is_drawing() { "draw" } else { "note" },
            said,
            goes: Rc::new(move |going| serve::goes(page, going)),
            is_enlarged: self.kind == Kind::Note,
        };
        let Some(view) = WebView::own(window, own) else { return };
        self.hearing = Some(cx.spawn_in(window, async move |this, cx| {
            while let Some(said) = heard.next().await {
                if here::update(&this, cx, |it, _, cx| it.heard(&said, cx)).is_none() {
                    return;
                }
            }
        }));
        view.load(page);
        self.view = Some(Rc::new(view));
    }

    /// The keyboard follows a press in the page, which the window doesn't hear.
    fn poll(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.polling = None;
        if self.is_hidden || self.view.is_none() {
            return;
        }
        self.polling = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(EVERY).await;
                let read = here::update(&this, cx, |this, window, cx| {
                    let has_it = this.view.as_ref().is_some_and(|it| it.state().has_keyboard);
                    // Also from the bar, whose field the window says has it.
                    if has_it && !this.focus.is_focused(window) {
                        window.focus(&this.focus, cx);
                    }
                    // A drawing's keys are its page's: Excalidraw has one for each tool.
                    if !has_it
                        && this.board.text.is_some()
                        && this.focus.is_focused(window)
                        && window.is_window_active()
                        && !this.is_covered
                        && let Some(view) = &this.view
                    {
                        view.focus();
                    }
                });
                if read.is_none() {
                    return;
                }
            }
        }));
    }

    // What it shows.

    pub fn file(&self) -> &Path {
        &self.file
    }

    /// Hidden, it reads nothing and draws nothing.
    pub fn set_hidden(&mut self, hidden: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_hidden == hidden {
            return;
        }
        self.is_hidden = hidden;
        self.failed = None;
        if hidden {
            self.let_go(cx);
            // What was drawn last belongs to the text, which is shown now.
            self.flush(cx).detach();
            (self.making, self.printing) = (None, None);
        } else {
            if self.view.is_none() {
                self.make_view(window, cx);
            }
            self.choose_book(cx);
        }
        self.poll(window, cx);
        cx.notify();
    }

    pub fn set_text(&mut self, text: impl Into<Arc<str>>, cx: &mut Context<Self>) {
        let text = text.into();
        if self.text.as_ref() != Some(&text) {
            self.text = Some(text);
            self.draw(cx);
        }
    }

    pub fn set_look(&mut self, look: Look, cx: &mut Context<Self>) {
        if self.look != look {
            self.look = look;
            if self.board.text.is_some() {
                self.run(format!("OT.theme({})", self.look.is_dark));
            }
            self.color_find(cx);
            self.draw(cx);
            cx.notify();
        }
    }

    /// Goes to a heading, or a block (`^id`).
    pub fn go_to(&mut self, anchor: &str, cx: &mut Context<Self>) {
        self.anchor = Some(anchor.to_owned());
        if self.is_drawn && self.making.is_none() {
            self.go_to_anchor(cx);
        }
    }

    #[cfg(test)]
    pub(crate) fn is_unread(&self) -> bool {
        self.is_unread || self.board.refused.is_some()
    }

    #[cfg(test)]
    pub(crate) fn failed(&self) -> Option<&str> {
        self.failed.as_ref().map(AsRef::as_ref)
    }

    /// Says what didn't work.
    pub fn say(&mut self, why: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.failed = Some(why.into());
        cx.notify();
    }

    fn let_go(&mut self, cx: &mut Context<Self>) {
        if let Some((book, _)) = self.book.take() {
            let id = cx.entity_id();
            book.update(cx, |it, cx| it.show(id, false, cx));
        }
    }

    fn choose_book(&mut self, cx: &mut Context<Self>) {
        if self.is_hidden {
            return;
        }
        let wanted = self.hub.read(cx).book_of(&self.file, cx);
        if self.book.as_ref().map(|it| &it.0) != wanted.as_ref() {
            self.let_go(cx);
            if let Some(book) = wanted {
                let hears = cx.observe(&book, |this, _, cx| this.draw(cx));
                let (id, root) = (cx.entity_id(), book.read(cx).root().to_owned());
                // A drawing's file has all of its pictures in it.
                let root = (!self.is_drawing()).then_some(root);
                *self.root.lock().unwrap_or_else(PoisonError::into_inner) = root;
                self.book = Some((book.clone(), hears));
                book.update(cx, |it, cx| it.show(id, true, cx));
            }
        }
        self.draw(cx);
        cx.notify();
    }

    /// The vault as it was last read, and what it calls the note.
    pub(crate) fn known(&self, cx: &App) -> Option<(Arc<Vault>, Arc<Index>, String)> {
        links::known(&self.book.as_ref()?.0, &self.file, cx)
    }

    /// Draws the note when it isn't as it is drawn, off this thread.
    fn draw(&mut self, cx: &mut Context<Self>) {
        if self.is_hidden {
            return;
        }
        if self.is_drawing() {
            return self.bring(cx);
        }
        let Some(((vault, index, path), text)) = self.known(cx).zip(self.text.clone()) else {
            return cx.notify();
        };
        let look = self.look.clone();
        let of = text.clone();
        let making = cx.background_executor().spawn(async move {
            let reads = |path: &str| vault.read_if_here(path);
            let drawing = Drawing {
                path: &path,
                text: &text,
                index: &index,
                now: ZonedDateTime::now(),
                breaks: !vault.settings().strict_line_breaks,
                look: &look,
                reads: &reads,
            };
            drawing.script().map(Arc::from)
        });
        self.making = Some(cx.spawn(async move |this, cx| {
            let made: Option<Arc<str>> = making.await;
            let _ = this.update(cx, |this, cx| {
                this.making = None;
                if this.is_unread != made.is_none() {
                    this.is_unread = made.is_none();
                    cx.notify();
                }
                let Some(made) = made else { return };
                let is_same = this.drawing.as_ref().is_some_and(|it| it.0 == made);
                this.drawing = Some((made, of));
                if !is_same {
                    this.ask_to_draw();
                } else if this.is_drawn {
                    this.go_to_anchor(cx);
                    this.print_drawn(cx);
                }
            });
        }));
    }

    fn ask_to_draw(&mut self) {
        if self.is_ready
            && let Some((drawing, _)) = &self.drawing
        {
            let drawing = drawing.to_string();
            self.is_behind = true;
            self.run(drawing);
        }
    }

    fn go_to_anchor(&mut self, _: &mut Context<Self>) {
        // Only a note has headings.
        if let Some(anchor) = self.anchor.take().filter(|_| self.kind == Kind::Note) {
            self.run(format!("OT.scrollToAnchor({})", quoted(&anchor)));
        }
    }

    /// Prints the note, black on white, once it is drawn as it is now: asked in the system's
    /// own sheet, or written to a file as a PDF. Nothing is fetched for it.
    pub fn print(&mut self, to: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.is_hidden {
            return;
        }
        self.printing = Some(to);
        self.print_drawn(cx);
    }

    fn print_drawn(&mut self, cx: &mut Context<Self>) {
        if !self.is_drawn || self.is_behind || self.making.is_some() {
            return;
        }
        let Some(to) = self.printing.take() else { return };
        #[cfg(test)]
        self.printed.push(to.clone());
        let Some(view) = self.view.clone() else { return };
        let file = self.file.to_string_lossy().replace('\\', "/");
        // The system runs the window's events while it prints: not within this work.
        cx.spawn(async move |this, cx| {
            if !view.print(title(&file), to.as_deref()) {
                let _ = this.update(cx, |it, cx| it.say("The note couldn’t be printed.", cx));
            }
        })
        .detach();
    }

    pub(crate) fn run(&mut self, script: String) {
        // Its answer is nobody's.
        drop(self.ask_page(script));
    }

    /// None where there is no page.
    pub(crate) fn ask_page(&mut self, script: String) -> Option<oneshot::Receiver<Answer>> {
        let answer = self.view.as_ref().map(|it| it.evaluate(&script));
        #[cfg(test)]
        self.ran.push(script);
        answer
    }

    // What the page says.

    pub(crate) fn heard(&mut self, said: &str, cx: &mut Context<Self>) {
        let Ok(Value::Object(said)) = serde_json::from_str(said) else { return };
        let word = |key: &str| said.get(key).and_then(Value::as_str).map(str::to_owned);
        let line = |key: &str| said.get(key).and_then(Value::as_u64);
        if said.contains_key("ready") {
            // Also when WebKit had to load it once more.
            self.is_ready = true;
            if self.is_drawing() {
                self.wipe();
                return self.bring(cx);
            }
            return self.ask_to_draw();
        }
        if self.is_drawing() {
            return self.heard_of_drawing(&said, cx);
        }
        if said.contains_key("rendered") {
            // The whole note; its diagrams and bases tell of themselves later.
            if said.len() == 1 || said.contains_key("baseRows") || said.contains_key("canvas") {
                (self.is_drawn, self.is_behind) = (true, false);
                self.go_to_anchor(cx);
                if self.kind != Kind::Base && self.hub.read(cx).wishes.loads {
                    self.run("OT.loadRemoteImages()".into());
                }
                self.print_drawn(cx);
                cx.notify();
            }
            return;
        }
        if let Some(source) = word("loadImage") {
            return self.load_image(source, cx);
        }
        self.failed = None;
        cx.notify();
        if let Some(line) = line("toggleTask") {
            return self.tick(usize::try_from(line).unwrap_or(usize::MAX), cx);
        }
        if let Some(tag) = word("tag") {
            return cx.emit(ReaderEvent::Tag(tag.trim_start_matches('#').to_owned()));
        }
        let anchor = word("anchor").filter(|it| !it.is_empty());
        if let Some(path) = word("openFile") {
            return self.open(&path, anchor, cx);
        }
        if let Some(target) = word("open") {
            let is_markdown = said.get("markdown") == Some(&Value::Bool(true));
            return self.follow(&To::Note { target, anchor, is_markdown }, cx);
        }
        if let Some(address) = word("external") {
            return self.go(links::out(&address), cx);
        }
        if let Some(code) = word("code").filter(|it| it.chars().count() <= LONGEST_CODE) {
            let found = self
                .known(cx)
                .and_then(|(_, index, path)| index.resolver().resolve(&code, &path).cloned());
            if let Some(found) = found {
                self.open(&found, None, cx);
            } else if let Some(mention) = Mention::parse(&code) {
                self.follow(&To::Code(mention), cx);
            }
        }
        if let Some(line) = line("runBlock").and_then(|it| usize::try_from(it).ok()) {
            let text = self.text.as_deref().unwrap_or_default();
            match code::command_opening_at(text, line) {
                Some(command) => cx.emit(ReaderEvent::Run(command)),
                None => self.say("That block has nothing to run.", cx),
            }
        }
    }

    fn tick(&mut self, line: usize, cx: &mut Context<Self>) {
        let drawing = self.drawing.as_ref().filter(|_| self.kind == Kind::Note);
        let Some((_, text)) = drawing else { return };
        let tasks = parser::parse(text).tasks;
        match tasks.into_iter().find(|it| it.line == line) {
            Some(task) => cx.emit(ReaderEvent::Tick { line, words: task.text }),
            None => self.task_moved(None, cx),
        }
    }

    /// The task isn't in the note as it was read.
    pub fn task_moved(&mut self, words: Option<&str>, cx: &mut Context<Self>) {
        let task = words.map_or("The task".to_owned(), |it| format!("“{it}”"));
        let file = self.file.to_string_lossy().replace('\\', "/");
        self.say(
            format!(
                "{task} is no longer in “{}” as it was: the note changed since it was read. Open the note to tick it there.",
                title(&file)
            ),
            cx,
        );
    }

    /// A link of the note.
    pub(crate) fn follow(&mut self, to: &To, cx: &mut Context<Self>) {
        let Some((book, _)) = &self.book else { return };
        let goes = match to {
            To::Code(_) => self.hub.update(cx, |it, cx| it.follow(&self.file, to, cx)),
            _ => links::goes(book, &self.file, to, cx),
        };
        cx.spawn(async move |this, cx| {
            let goes = goes.await;
            let _ = this.update(cx, |this, cx| this.go(goes, cx));
        })
        .detach();
    }

    fn open(&mut self, path: &str, anchor: Option<String>, cx: &mut Context<Self>) {
        if let Some((vault, _, own)) = self.known(cx) {
            self.go(links::to_path(&vault, &own, path, anchor), cx);
        }
    }

    pub(crate) fn go(&mut self, goes: Goes, cx: &mut Context<Self>) {
        match goes {
            Goes::Here(anchor) => anchor.iter().for_each(|it| self.go_to(it, cx)),
            Goes::Note { file, anchor } => cx.emit(ReaderEvent::Read { file, anchor }),
            Goes::Open(file) => cx.emit(ReaderEvent::Open(file)),
            Goes::Code { file, line, column } => {
                cx.emit(ReaderEvent::Code { file, line, column });
            }
            Goes::Reveal(file) => cx.reveal_path(&file),
            Goes::Out(address) => cx.open_url(&address),
            Goes::Nowhere(why) => self.say(why, cx),
        }
    }

    /// The page may ask no other computer: the app does, for an image.
    fn load_image(&mut self, source: String, cx: &mut Context<Self>) {
        let only_here = self.hub.read(cx).platform.is_isolated();
        let Some(net) = self.hub.update(cx, |it, _| it.net()) else { return };
        cx.spawn(async move |this, cx| {
            let address = source.clone();
            let fetched = cx
                .background_executor()
                .spawn(async move { remote::image(&net, &address, only_here) });
            let fetched = fetched.await;
            let _ = this.update(cx, |this, cx| match fetched {
                Some(data) => {
                    this.run(format!("OT.remoteImage({}, {})", quoted(&source), quoted(&data)));
                }
                None => this.say("The image couldn’t be loaded.", cx),
            });
        })
        .detach();
    }

    // Drawn.

    /// The page's own keys, while the window has the keyboard.
    fn key(&mut self, event: &KeyDownEvent, window: &Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        let held = key.modifiers;
        // Until a drawing's page has the keyboard, its keys are nobody's.
        if self.view.is_none()
            || self.is_drawing()
            || !self.focus.is_focused(window)
            || held.control
            || held.alt
        {
            return;
        }
        if self.kind == Kind::Canvas {
            if let Some(script) = plane::on_canvas(&key.key).filter(|_| !held.platform) {
                self.run(script);
                cx.stop_propagation();
            }
            return;
        }
        let by = |share: &str| format!("scrollBy(0, innerHeight * {share})");
        let script = match key.key.as_str() {
            "up" | "home" if held.platform => "scrollTo(0, 0)".to_owned(),
            "down" | "end" if held.platform => "scrollTo(0, document.body.scrollHeight)".to_owned(),
            _ if held.platform => return,
            "up" | "k" => "scrollBy(0, -48)".to_owned(),
            "down" | "j" => "scrollBy(0, 48)".to_owned(),
            "space" if held.shift => by("-0.9"),
            "pageup" => by("-0.9"),
            "space" | "pagedown" => by("0.9"),
            "home" => "scrollTo(0, 0)".to_owned(),
            "end" => "scrollTo(0, document.body.scrollHeight)".to_owned(),
            _ => return,
        };
        self.run(script);
        cx.stop_propagation();
    }

    /// Why there is nothing to see, if it is so.
    fn words(&self, cx: &App) -> Option<SharedString> {
        let Some((book, _)) = &self.book else {
            return Some("The note is in no vault that is open.".into());
        };
        if let Some(why) = &book.read(cx).problem {
            return Some(format!("The vault can’t be read: {why}").into());
        }
        if !WebView::is_supported() {
            return Some(if self.is_drawing() { drawn::ELSEWHERE } else { ELSEWHERE }.into());
        }
        if self.view.is_none() {
            return Some("The page couldn’t be made.".into());
        }
        if let Some((_, why)) = &self.board.refused {
            return Some(why.clone());
        }
        if self.is_unread {
            return Some(NO_CANVAS.into());
        }
        (!self.is_drawn).then(|| "Reading…".into())
    }

    /// The room for the page, which the system lays over it.
    fn page(&self) -> Option<AnyElement> {
        let view = self.view.clone().filter(|_| !self.is_covered)?;
        let last = self.laid.clone();
        let place = canvas(
            move |bounds, window, cx| {
                window.use_keyed_state("page", cx, |_, _| {
                    last.set(last.get() + 1);
                    Laid { view: view.clone(), last: last.clone(), own: last.get() }
                });
                view.place(Some(Place {
                    x: f64::from(bounds.origin.x),
                    y: f64::from(bounds.origin.y),
                    width: f64::from(bounds.size.width),
                    height: f64::from(bounds.size.height),
                }));
            },
            |_, _, _, _| {},
        );
        Some(place.size_full().into_any_element())
    }
}

impl Render for Reader {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let color = |name: &str| self.look.color(name);
        let words = self.words(cx);
        let failed = self.failed.clone().map(|why| {
            div()
                .id("failed")
                .debug_selector(|| "reader failed".into())
                .flex_none()
                .px(px(16.0))
                .py(px(8.0))
                .border_b_1()
                .border_color(color("border"))
                .bg(color("surface"))
                .cursor_pointer()
                .child(why)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.failed = None;
                    cx.notify();
                }))
        });
        let body = match words {
            Some(words) => div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .px(px(24.0))
                .text_color(color("muted"))
                .child(words)
                .into_any_element(),
            None => self.page().unwrap_or_else(|| div().into_any_element()),
        };
        div()
            .id("reader")
            .debug_selector(|| "reader".into())
            .key_context(PLACE)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &Find, window, cx| this.find(window, cx)))
            .on_action(cx.listener(|this, _: &FindNext, window, cx| {
                this.find_next(false, window, cx);
            }))
            .on_action(cx.listener(|this, _: &FindPrevious, window, cx| {
                this.find_next(true, window, cx);
            }))
            .on_key_down(cx.listener(|this, event, window, cx| this.key(event, window, cx)))
            .size_full()
            .flex()
            .flex_col()
            .bg(color("bg"))
            .text_color(color("fg"))
            .text_size(px(13.0))
            .children(failed)
            .children(self.find_bar(cx))
            .child(div().flex_1().min_h_0().child(body))
    }
}

impl Look {
    /// By the names the page has them by; clear when there is none.
    pub(crate) fn color(&self, name: &str) -> Hsla {
        self.shown.get(name).copied().unwrap_or_default()
    }
}
