//! The reading view: a note as Obsidian shows it, drawn by the app's own page
//! (`Resources/notes`) in the system's web view. What is drawn is the text as
//! the editor holds it; the page goes nowhere and loads nothing but the app's
//! files and the vault's (`serve`), and what is pressed in it is said here.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui::{
    AnyElement, App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, Focusable, Hsla,
    KeyDownEvent, Render, SharedString, Subscription, Task, Window, canvas, div, prelude::*, px,
};
use jiff::ZonedDateTime;
use overterm_field::edit::Find;
use overterm_field::here;
use overterm_notes::index::Index;
use overterm_notes::names;
use overterm_notes::parser;
use overterm_notes::vault::{Kind, Vault, title};
use overterm_webview::{Own, Place, WebView, quoted};
use overterm_window::Workspace;
use serde_json::Value;

use crate::book::{Book, lets_go};
use crate::finding::{FindNext, FindPrevious, Finding, PLACE};
use crate::hub::Notes;
use crate::render::{self, Drawing, Look};
use crate::{remote, serve};

/// A press in the page is the system's view's: how soon the window hears of it.
const EVERY: Duration = Duration::from_millis(200);
/// What a press on code may name.
const LONGEST_CODE: usize = 400;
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
    /// The notes that have it are listed.
    Tag(String),
}

pub struct Reader {
    hub: Entity<Notes>,
    file: PathBuf,
    pub(crate) look: Look,
    /// Nothing until the editor has read the file.
    text: Option<Arc<str>>,
    book: Option<(Entity<Book>, Subscription)>,
    pub(crate) focus: FocusHandle,
    is_hidden: bool,
    /// Something of the window's lies over it.
    is_covered: bool,
    pub(crate) view: Option<Rc<WebView>>,
    /// The vault its page may load from.
    root: Arc<Mutex<Option<PathBuf>>>,
    /// Which laying of the view is the last one.
    laid: Rc<Cell<u64>>,
    /// The page can be asked to draw.
    is_ready: bool,
    /// It has drawn once: before that it is blank.
    is_drawn: bool,
    /// What is drawn, or will be once the page is ready, and of which text.
    drawing: Option<(Arc<str>, Arc<str>)>,
    /// The page was asked to draw and hasn't said that it did.
    is_behind: bool,
    /// Goes on paper once it is drawn: to where the person says there, or into this file.
    printing: Option<Option<PathBuf>>,
    /// Gone to once it is drawn.
    anchor: Option<String>,
    pub(crate) finding: Option<Finding>,
    /// What didn't work, until something else is done.
    failed: Option<SharedString>,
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
        let hears = cx.observe(&hub, |this, _, cx| this.choose_book(cx));
        lets_go(cx, |this| this.book.as_ref().map(|it| it.0.clone()));
        let mut this = Self {
            hub,
            file,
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
            drawing: None,
            is_behind: false,
            printing: None,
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

    // The window.

    /// It is about to be another window's: the system's view is this one's.
    pub fn leave_window(&mut self) {
        (self.view, self.hearing, self.polling) = (None, None, None);
        (self.covers, self.left) = (None, None);
        (self.is_ready, self.is_drawn, self.is_covered) = (false, false, false);
        self.printing = None;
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
        let page = if self.is_base() { serve::BASE } else { serve::PAGE };
        let own = Own {
            scheme: render::SCHEME,
            serves: Arc::new(move |asked| {
                let root = root.lock().unwrap_or_else(PoisonError::into_inner).clone();
                serve::serve(asked, root.as_deref())
            }),
            hears: "note",
            said,
            goes: Rc::new(move |going| serve::goes(page, going)),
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
                });
                if read.is_none() {
                    return;
                }
            }
        }));
    }

    // What it shows.

    /// A base's page is its own: its views, run over the vault.
    fn is_base(&self) -> bool {
        Kind::of(&self.file.to_string_lossy()) == Kind::Base
    }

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
                *self.root.lock().unwrap_or_else(PoisonError::into_inner) = Some(root);
                self.book = Some((book.clone(), hears));
                book.update(cx, |it, cx| it.show(id, true, cx));
            }
        }
        self.draw(cx);
        cx.notify();
    }

    /// The vault as it was last read, and what it calls the note.
    fn known(&self, cx: &App) -> Option<(Arc<Vault>, Arc<Index>, String)> {
        let book = self.book.as_ref()?.0.read(cx);
        Some((book.vault.clone()?, book.index.clone(), book.path_of(&self.file)?))
    }

    /// Draws the note when it isn't as it is drawn, off this thread.
    fn draw(&mut self, cx: &mut Context<Self>) {
        if self.is_hidden {
            return;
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
            Arc::from(drawing.script())
        });
        self.making = Some(cx.spawn(async move |this, cx| {
            let made: Arc<str> = making.await;
            let _ = this.update(cx, |this, cx| {
                this.making = None;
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
        // A base has no headings.
        if let Some(anchor) = self.anchor.take().filter(|_| !self.is_base()) {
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
        if let Some(view) = &self.view {
            // Its answer is nobody's.
            drop(view.evaluate(&script));
        }
        #[cfg(test)]
        self.ran.push(script);
    }

    // What the page says.

    pub(crate) fn heard(&mut self, said: &str, cx: &mut Context<Self>) {
        let Ok(Value::Object(said)) = serde_json::from_str(said) else { return };
        let word = |key: &str| said.get(key).and_then(Value::as_str).map(str::to_owned);
        let line = |key: &str| said.get(key).and_then(Value::as_u64);
        if said.contains_key("ready") {
            // Also when WebKit had to load it once more.
            self.is_ready = true;
            return self.ask_to_draw();
        }
        if said.contains_key("rendered") {
            // The whole note; its diagrams and bases tell of themselves later.
            if said.len() == 1 || said.contains_key("baseRows") {
                (self.is_drawn, self.is_behind) = (true, false);
                self.go_to_anchor(cx);
                if !self.is_base() && self.hub.read(cx).wishes.loads {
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
            return self.follow(&target, anchor, is_markdown, cx);
        }
        if let Some(address) = word("external") {
            return self.go_out(&address, cx);
        }
        if let Some(code) = word("code").filter(|it| it.chars().count() <= LONGEST_CODE) {
            // Only what the vault has: a checkout's file is the terminal's to open.
            if let Some((_, index, path)) = self.known(cx)
                && let Some(found) = index.resolver().resolve(&code, &path).cloned()
            {
                self.open(&found, None, cx);
            }
        }
        if said.contains_key("runBlock") {
            self.say("Running a note’s code in a terminal isn’t here yet.", cx);
        }
    }

    fn tick(&mut self, line: usize, cx: &mut Context<Self>) {
        let Some((_, text)) = &self.drawing else { return };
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

    /// A link out: the web, mail, Obsidian's own. Another program's scheme, in a
    /// note that an agent or a shared vault brought, isn't opened.
    fn go_out(&mut self, address: &str, cx: &mut Context<Self>) {
        let scheme = address.split(':').next().unwrap_or_default().to_ascii_lowercase();
        if ["http", "https", "mailto", "obsidian"].contains(&scheme.as_str()) {
            cx.open_url(address);
        } else {
            self.say(
                format!(
                    "Overterm doesn't open “{scheme}” links from a note — only web, mail and Obsidian links."
                ),
                cx,
            );
        }
    }

    /// A link of the note: to a place in it, to another file, or to a note that
    /// nobody has written yet, which is made where the link then finds it.
    fn follow(
        &mut self,
        target: &str,
        anchor: Option<String>,
        is_markdown: bool,
        cx: &mut Context<Self>,
    ) {
        let Some((vault, index, path)) = self.known(cx) else { return };
        if target.is_empty() {
            return anchor.iter().for_each(|it| self.go_to(it, cx));
        }
        let resolver = index.resolver();
        let found = match is_markdown {
            true => render::of_markdown(target, &path, resolver),
            false => resolver.resolve(target, &path).cloned(),
        };
        if let Some(found) = found {
            return self.open(&found, anchor, cx);
        }
        // A picture that isn't there is no note to write.
        if !matches!(Kind::of(target), Kind::Note | Kind::Other) {
            return self.say(format!("“{target}” isn’t in the vault."), cx);
        }
        let folder = names::folder(&path);
        let named = if is_markdown && !folder.is_empty() {
            names::standardized(&format!("{folder}/{target}"))
        } else {
            Some(target.to_owned())
        };
        let Some(named) = named else {
            return self.say(format!("“{target}” isn’t in the vault."), cx);
        };
        let name = target.to_owned();
        let making =
            cx.background_executor().spawn(async move { vault.linked_note(&named, &path) });
        cx.spawn(async move |this, cx| {
            let made = making.await;
            let _ = this.update(cx, |this, cx| match made {
                Ok(made) => {
                    if let Some((book, _)) = &this.book {
                        book.update(cx, |it, cx| it.read_again(cx));
                    }
                    this.open(&made.path, anchor, cx);
                }
                Err(why) => this.say(format!("“{name}” couldn't be made: {why}"), cx),
            });
        })
        .detach();
    }

    fn open(&mut self, path: &str, anchor: Option<String>, cx: &mut Context<Self>) {
        let Some((vault, _, own)) = self.known(cx) else { return };
        if path == own {
            return anchor.iter().for_each(|it| self.go_to(it, cx));
        }
        let Ok(file) = vault.place(path) else { return };
        match Kind::of(path) {
            Kind::Note => cx.emit(ReaderEvent::Read { file, anchor }),
            // Another program than the person's own may not be started by a note.
            Kind::Folder | Kind::Other => cx.reveal_path(&file),
            _ => cx.emit(ReaderEvent::Open(file)),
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
        if self.view.is_none() || !self.focus.is_focused(window) || held.control || held.alt {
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
            return Some(ELSEWHERE.into());
        }
        if self.view.is_none() {
            return Some("The page couldn’t be made.".into());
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
