//! The editor: the view and all that is around it, put together.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui::{
    AnyElement, AnyWindowHandle, App, AppContext as _, Bounds, Context, DispatchPhase, Entity,
    EventEmitter, FocusHandle, Focusable, IntoElement, MouseButton, MouseDownEvent, MouseUpEvent,
    NavigationDirection, Pixels, Render, Role, ScrollEvent, SharedString, Subscription, Task,
    WeakEntity, Window, canvas, div, prelude::*, px, relative,
};
use gpui_base::input::{
    Editor, EditorState, GutterColumn, InputAccessibility, InputEditorStyle, MoveToEnd, SelectAll,
    SelectToEnd, TabSize,
};
use overterm_notes::live::To;
use overterm_platform::watch::Watchers;
use overterm_platform::{Folder, Platform};
use overterm_syntax::Language;
use overterm_text::{Document, IndentStyle, Query, Rope, Selection, position};
use overterm_vim::Memory;

use crate::aiming::Aim;
use crate::blamed::Blamed;
use crate::breadcrumb::Breadcrumb;
use crate::bridge::{Place, longest_line, sorted};
use crate::colors::{Colors, LONG_LINE};
use crate::commit_card::Card;
use crate::completion::Completing;
use crate::disk::Disk;
use crate::elsewhere::{Opener, Others};
use crate::files::Files;
use crate::filling::{Filling, Going, PIECE};
use crate::folds::Folds;
use crate::helping::{Helper, Helping};
use crate::history::History;
use crate::hover::{Hover, Pointer};
use crate::input::{Composing, Typing};
use crate::keys;
use crate::knowing::Knower;
use crate::live::Live;
use crate::look::Look;
use crate::marks::Marks;
use crate::menu::Menu;
use crate::merging::Merging;
use crate::missing::{self, NoText, Opened};
use crate::note::NoteHelp;
use crate::picker::Picker;
use crate::places::Target;
use crate::primary::Selecting;
use crate::problems::ProblemsOf;
use crate::renaming::Renaming;
use crate::returning::Whereabouts;
use crate::room::Room;
use crate::search::Search;
use crate::servers::{Service, Serving};
use crate::signature::Signing;
use crate::vim::{Modal, Relative};

/// How much room it takes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shape {
    /// All it is given.
    #[default]
    Fills,
    /// One line, as high as that: a break pasted into it is a space, and
    /// Return is its owner's ([`EditorEvent::Entered`]).
    Line,
}

/// Whether a line longer than the window is broken there. One of more than
/// ten thousand bytes never is: every key would have to break it again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Wraps {
    Never,
    /// In Markdown and in what has no language.
    #[default]
    Prose,
    Always,
}

#[derive(Clone, Debug)]
pub struct Options {
    /// What a screen reader calls it; a file's is the file's name.
    pub name: SharedString,
    /// Said where there is no text.
    pub placeholder: SharedString,
    /// A file's is told from the file when this is None.
    pub language: Option<&'static Language>,
    pub shape: Shape,
    pub read_only: bool,
    /// Over the text: where the file is, and what the caret is in.
    pub breadcrumb: bool,
    pub line_numbers: bool,
    /// Counted from the caret's line, which keeps its own number.
    pub relative_line_numbers: bool,
    pub wraps: Wraps,
    /// In columns; also what an indentation is where a text shows none.
    pub tab_width: usize,
    /// The lines down the text at each step of its indentation.
    pub indent_guides: bool,
    /// Vim's keys, when it is some: what they remember, the same for all the
    /// panes of an app.
    pub vim: Option<Memory>,
    /// Where the person was: the same for all the panes they go between.
    pub history: History,
    /// The checkouts' files, to go to one: the same for all the panes.
    pub files: Option<Files>,
    /// The marks beside lines that are others than in the last commit, by the
    /// git of `files`.
    pub git_marks: bool,
    /// Whether a file is open in another pane, for Save As.
    pub others: Others,
    /// Another program that opens files, for the menu to name.
    pub opener: Opener,
    /// What is selected can be pasted with the middle button, on Linux. Not from
    /// an app that is to touch nothing of the person's.
    pub shares_selection: bool,
    /// The app's language servers: a file's is started as it is opened.
    pub servers: Option<Serving>,
    /// A program beside the server, for the files that have one.
    pub helper: Option<Helper>,
    /// Who knows the text's words where no server does.
    pub knower: Option<Knower>,
    /// Whether what a word may become is offered as one types; asked for, it
    /// is in any case.
    pub completions: bool,
    /// By the language server, before the text is written.
    pub format_on_save: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            name: "Editor".into(),
            placeholder: SharedString::default(),
            language: None,
            shape: Shape::Fills,
            read_only: false,
            breadcrumb: false,
            line_numbers: true,
            relative_line_numbers: false,
            wraps: Wraps::Prose,
            tab_width: 4,
            indent_guides: true,
            vim: None,
            history: History::default(),
            files: None,
            git_marks: true,
            others: Others::default(),
            opener: Opener::default(),
            shares_selection: true,
            servers: None,
            helper: None,
            knower: None,
            completions: true,
            format_on_save: false,
        }
    }
}

/// What the owner is told.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditorEvent {
    /// The file is read and can be edited.
    Opened,
    /// The file couldn't be read; why is said in its place.
    NotOpened,
    /// The text is another.
    Changed,
    /// Other places are selected.
    Selected,
    /// Whether closing it now would lose something.
    Unsaved(bool),
    Saved,
    /// It is another file from now on: the one it was saved to under another
    /// name.
    SavedAs(PathBuf),
    /// So many of a merge's conflicts are left in the text: another number
    /// than before.
    Conflicts(usize),
    /// The file is to be opened in another program: the last one, or with `asks` the one
    /// that the person chooses.
    OpenElsewhere {
        asks: bool,
    },
    /// What the file's checkout has to run is to be offered.
    OfferRunnables,
    /// The lines the caret or the selection is in are to be copied as a note names them.
    CopyNoteLink,
    /// The notes that name the file are to be looked for.
    NotesMentioning,
    /// A page to show, by its address.
    Link(SharedString),
    /// A link of a note in Live Preview was pressed on.
    Follow(To),
    /// None is left, the text is saved, and the person says it is what they
    /// want of the merge. Git hears of it from the owner, if it was offered
    /// ([`EditorPane::offer_mark_resolved`]).
    Resolved,
    /// The problems of the open files, for an agent to fix: the app's Ask an
    /// Agent sheet shows it, and sends nothing the person doesn't.
    FixProblems(crate::FixBrief),
    /// Return in a field of one line.
    Entered {
        shift: bool,
    },
    /// The person wants the program beside the server to look at the file, which is
    /// saved; and pressed on how it stands with that.
    Validate,
    HelperPressed,
    /// They pressed on the file's server, which hasn't been allowed to start yet.
    AllowServer,
    /// Vim's `:wa`, of all the files that are open.
    SaveAll,
    /// Vim's `:q`, or `:wq` once it is saved. `discard`: said with a `!`;
    /// whether to ask about what is unsaved all the same is the owner's to
    /// say.
    Close {
        discard: bool,
    },
    /// Vim's `:qa`, of all that is open.
    CloseAll {
        discard: bool,
    },
    /// The person goes to another file: open that, or turn to it, and give
    /// this to its [`go_to`](EditorPane::go_to).
    GoTo(Target),
}

/// Places in a text that isn't here yet.
type AskedFor = Box<dyn FnOnce(&Rope) -> Vec<Selection>>;

pub(crate) enum Stage {
    /// The file is being read.
    Reading,
    Ready,
    /// There is no text, and why.
    Not(NoText),
}

pub struct EditorPane {
    /// The one it is in: a pane may go to another.
    pub(crate) window: AnyWindowHandle,
    pub(crate) view: Entity<EditorState>,
    pub(crate) document: Document,
    pub(crate) options: Options,
    pub(crate) look: Look,
    /// Who watches its file, and the home that isn't watched itself.
    pub(crate) watchers: Option<(Watchers, PathBuf)>,
    pub(crate) colors: Colors,
    pub(crate) indent: IndentStyle,
    pub(crate) search: Option<Search>,
    /// What the last find bar looked for, and what it put there.
    pub(crate) marks: Marks,
    pub(crate) merging: Merging,
    pub(crate) blamed: Blamed,
    pub(crate) live: Live,
    /// What its vault has for it, when it is a note of one.
    pub(crate) note: Option<Rc<dyn NoteHelp>>,
    /// The app has notes, which can name this file.
    pub(crate) has_notes: bool,
    pub(crate) folds: Folds,
    pub(crate) room: Room,
    pub(crate) looked_for: Query,
    pub(crate) replaced_with: String,
    /// A list of places, to go to one.
    pub(crate) picker: Option<Picker>,
    pub(crate) menu: Option<Menu>,
    /// What its file's language server knows.
    pub(crate) service: Service,
    /// What the word at the caret may become.
    pub(crate) completing: Option<Completing>,
    /// What is known of the word that is pointed at.
    pub(crate) hover: Option<Hover>,
    pub(crate) pointer: Pointer,
    /// What the call takes that is being typed.
    pub(crate) signing: Option<Signing>,
    /// The field for another name.
    pub(crate) renaming: Option<Renaming>,
    pub(crate) formatting: Option<Task<()>>,
    /// What the server was asked last: where something is.
    pub(crate) asking: Option<Task<()>>,
    /// For the foot, until the person goes on.
    pub(crate) said: Option<SharedString>,
    /// The places something is shown at, and where they were when it was.
    pub(crate) popups: Vec<(usize, Option<Bounds<Pixels>>)>,
    pub(crate) disk: Disk,
    pub(crate) composing: Option<Composing>,
    /// Vim's keys, when they are on.
    pub(crate) vim: Option<Modal>,
    /// The selections after the last edit, or as they were last looked at.
    pub(crate) seen: Vec<Place>,
    /// Whether the next match added is to be a whole word.
    pub(crate) whole_word: bool,
    pub(crate) selecting: Selecting,
    pub(crate) has_long_lines: bool,
    pub(crate) wraps: bool,
    /// Where the view was last told to go, until a frame has shown it.
    pub(crate) aim: Cell<Option<Aim>>,
    pub(crate) stage: Stage,
    _reading: Option<Task<()>>,
    /// While the view has only the beginning of the text.
    pub(crate) filling: Option<Filling>,
    /// How much of it the view gets at once.
    pub(crate) piece: usize,
    /// The file, until the document has it.
    pub(crate) opening: Option<PathBuf>,
    /// The top of the checkout it is in.
    pub(crate) top: Option<PathBuf>,
    pub(crate) breadcrumb: Breadcrumb,
    /// What is to be selected when it is read.
    asked_for: Option<AskedFor>,
    /// Where one was in it the last time, until it is read.
    pub(crate) was: Option<Whereabouts>,
    pub(crate) helping: Helping,
    /// The commit that is shown.
    pub(crate) card: Option<Card>,
    was_unsaved: bool,
    _subscriptions: Vec<Subscription>,
}

/// What is read of a file before any of it is shown.
pub(crate) struct Read {
    document: Document,
    language: Option<&'static Language>,
    indent: IndentStyle,
    has_long_lines: bool,
}

impl Read {
    pub fn of(document: Document, language: Option<&'static Language>) -> Self {
        let text = document.buffer().text();
        let language = language.or_else(|| language_of(document.file()?.path(), text));
        Self {
            language,
            indent: IndentStyle::detect(text, language.map(|language| language.id)),
            has_long_lines: longest_line(text, 0..text.len()) > LONG_LINE,
            document,
        }
    }
}

/// By its name, or by how its text begins.
pub(crate) fn language_of(file: &Path, text: &Rope) -> Option<&'static Language> {
    let line = position::line_start(text, 1).min(1000);
    let line = text.slice(..position::clamp(text, line)).to_string();
    Language::of_file(file, line.trim_end())
}

impl EditorPane {
    /// A file, read off the interface's thread: until it is here, or if it
    /// can't be, that is what is shown.
    pub fn open(
        path: impl Into<PathBuf>,
        platform: &Platform,
        options: Options,
        look: Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let path = path.into();
        let mut pane = Self::new(Document::default(), options, look, window, cx);
        let home = platform.folders().path(Folder::Home).to_owned();
        pane.watchers = Some((platform.watchers().clone(), home));
        pane.opening = Some(path.clone());
        Self::is_known(cx);
        let language = pane.options.language;
        let read = cx.background_executor().spawn(async move { missing::read(&path, language) });
        pane.stage = Stage::Reading;
        pane._reading = Some(cx.spawn_in(window, async move |pane, cx| {
            let read = read.await;
            let _ = Self::in_window(&pane, cx, |pane, window, cx| pane.opened(read, window, cx));
        }));
        pane
    }

    /// A text that is no file's: a console's, a request's, a cluster object's.
    /// Its owner keeps it, and hears of every change.
    pub fn with_text(
        text: impl Into<Rope>,
        options: Options,
        look: Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut pane = Self::new(Document::default(), options, look, window, cx);
        let read = Read::of(Document::without_file(text), pane.options.language);
        pane.take(read, window, cx);
        pane
    }

    /// Another text in the same pane, as if it were a new one.
    #[cfg(test)]
    pub(crate) fn start(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.set_vim(None, window, cx);
        self.take(Read::of(Document::without_file(text), None), window, cx);
        self.set_vim(Some(Memory::default()), window, cx);
    }

    fn new(
        document: Document,
        options: Options,
        look: Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let colors = Colors::default();
        let is_line = options.shape == Shape::Line;
        let wraps = options.wraps != Wraps::Never && !is_line;
        let view = Self::view_of(&options, wraps, &colors, window, cx);
        let subscriptions = Self::ties(&view, window, cx);
        let mut pane = Self {
            window: window.window_handle(),
            view,
            document,
            look,
            watchers: None,
            colors,
            indent: IndentStyle::Spaces(options.tab_width),
            options,
            search: None,
            marks: Marks::default(),
            merging: Merging::default(),
            blamed: Blamed::default(),
            live: Live::default(),
            note: None,
            has_notes: false,
            folds: Folds::default(),
            room: Room::default(),
            looked_for: Query::default(),
            replaced_with: String::new(),
            picker: None,
            menu: None,
            service: Service::default(),
            completing: None,
            hover: None,
            pointer: Pointer::default(),
            signing: None,
            renaming: None,
            formatting: None,
            asking: None,
            said: None,
            popups: Vec::new(),
            disk: Disk::default(),
            composing: None,
            vim: None,
            seen: Vec::new(),
            whole_word: false,
            selecting: Selecting::default(),
            has_long_lines: false,
            wraps,
            aim: Cell::default(),
            stage: Stage::Ready,
            _reading: None,
            filling: None,
            piece: PIECE,
            opening: None,
            top: None,
            breadcrumb: Breadcrumb::default(),
            asked_for: None,
            was: None,
            helping: Helping::default(),
            card: None,
            was_unsaved: false,
            _subscriptions: subscriptions,
        };
        pane.dress(cx);
        pane.set_vim(pane.options.vim.clone(), window, cx);
        pane
    }

    /// For a task, in place of `update_in`: in the window that the pane is in by
    /// then, whoever read it last (`overterm_field::here`).
    pub(crate) fn in_window<R>(
        pane: &WeakEntity<Self>,
        cx: &mut impl gpui::AppContext,
        update: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) -> R,
    ) -> gpui::Result<R> {
        let window = pane.read_with(cx, |pane, _| pane.window)?;
        cx.update_window(window, |_, window, cx| {
            pane.update(cx, |pane, cx| update(pane, window, cx))
        })?
    }

    /// The text as one window draws it.
    fn view_of(
        options: &Options,
        wraps: bool,
        colors: &Colors,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<EditorState> {
        let pane = cx.weak_entity();
        let is_line = options.shape == Shape::Line;
        cx.new(|cx| {
            let mut view = EditorState::new(window, cx)
                .line_number(options.line_numbers && !is_line)
                // Wrapped or not is known with the text. Turned on before the
                // first frame, every line would be measured for no width.
                .soft_wrap(wraps)
                .searchable(false)
                .auto_close(false)
                .smart_indent(false)
                .folding(!is_line)
                // From the text outward.
                .gutter_order([
                    GutterColumn::Decorations,
                    GutterColumn::FoldIcons,
                    GutterColumn::LineNumbers,
                    GutterColumn::Icons,
                ])
                .indent_guides(options.indent_guides && !is_line)
                .tab_size(TabSize { tab_size: options.tab_width, hard_tabs: false })
                .scroll_beyond_last_line(is_line.then_some(0))
                .placeholder(options.placeholder.clone());
            view.set_highlighter_factory(colors.reader(), cx);
            // For good: what is typed goes to the buffer, and comes from there.
            view.set_readonly(true, cx);
            view.on_context_menu(Rc::new(move |_, _, at, window, cx| {
                let _ = pane.update(cx, |pane, cx| pane.open_menu(at, window, cx));
            }));
            view
        })
    }

    /// What it hears of its view, and of the window that is in.
    fn ties(
        view: &Entity<EditorState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Subscription> {
        let focus = view.focus_handle(cx);
        vec![
            cx.observe(view, |pane, _, cx| pane.looked_at(cx)),
            cx.on_focus(&focus, window, |pane, _, cx| pane.is_used(cx)),
            cx.on_blur(&focus, window, |pane, _, cx| {
                pane.dismiss_completion(cx);
                pane.dismiss_signature(cx);
                pane.leave_hover(cx);
            }),
            cx.observe_window_activation(window, |pane, window, cx| {
                if window.is_window_active() {
                    pane.look_at_file(window, cx);
                }
            }),
        ]
    }

    /// Another view, in another window. It has no text yet.
    pub(crate) fn see_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.window = window.window_handle();
        self.view = Self::view_of(&self.options, self.wraps, &self.colors, window, cx);
        self._subscriptions = Self::ties(&self.view, window, cx);
    }

    pub(crate) fn opened(
        &mut self,
        (top, read): Opened,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.top = top;
        match read {
            Ok(read) => {
                self.take(read, window, cx);
                self.follow_file(window, cx);
                self.has_marks(cx);
                self.read_conflicts(cx);
                self.serve(cx);
                self.is_used(cx);
                cx.emit(EditorEvent::Opened);
            }
            // It was looked at again, and nothing is new.
            Err(why) if matches!(&self.stage, Stage::Not(before) if *before == why) => return,
            Err(why) => {
                let is_first = self.is_reading();
                self.stage = Stage::Not(why);
                if is_first {
                    if self.is_missing() {
                        self.follow_file(window, cx);
                    }
                    cx.emit(EditorEvent::NotOpened);
                }
            }
        }
        cx.notify();
    }

    /// A whole new text, with no past.
    pub(crate) fn take(&mut self, read: Read, window: &mut Window, cx: &mut Context<Self>) {
        self.document = read.document;
        self.indent = read.indent;
        self.has_long_lines = read.has_long_lines;
        self.opening = None;
        let text = self.document.buffer().text().clone();
        self.view.update(cx, |view, cx| view.set_value("", window, cx));
        self.stage = Stage::Ready;
        self.colors.reset(read.language, &text);
        self.forget_folds();
        self.set_wraps(self.wants_wrap(read.language), window, cx);
        self.reset_vim(cx);
        let going = match (self.asked_for.take(), self.was.take()) {
            (Some(asked_for), _) => Going::to(self.valid(&asked_for(self.text()))),
            (None, Some(was)) => was.going(self.text()),
            (None, None) => Going::to(self.valid(&[])),
        };
        self.fill(going, window, cx);
        self.seen = self.places(cx);
        self.vim_looks(cx);
        self.dress(cx);
        self.live_reads(cx);
        self.parse(cx);
        self.breadcrumb = Breadcrumb::default();
        self.breadcrumb_asks(cx);
    }

    pub(crate) fn wants_wrap(&self, language: Option<&'static Language>) -> bool {
        match self.options.wraps {
            Wraps::Never => false,
            Wraps::Always => true,
            Wraps::Prose => language.is_none_or(|language| language.id == "markdown"),
        }
    }

    /// The view as the look has it, and as a screen reader is told of it.
    pub(crate) fn dress(&mut self, cx: &mut Context<Self>) {
        let look = &self.look;
        // Nearly: to the view no colour at all is one of its own.
        let caret = if self.hides_caret() { look.caret.opacity(0.001) } else { look.caret };
        let style = InputEditorStyle {
            foreground: look.text,
            muted_foreground: look.dim,
            background: look.background,
            border: look.border,
            selection: look.selection,
            caret,
            editor_active_line: (!self.is_line()).then_some(look.line),
            editor_gutter_background: Some(look.background),
            fold_icon_renderer: Some(self.arrow()),
            ..Default::default()
        };
        let stand_in = self.stand_in(cx);
        let mut name = self.name();
        if self.is_read_only() {
            name = format!("{name}, read only").into();
        }
        let role = if self.is_line() { Role::TextInput } else { Role::MultilineTextInput };
        let accessibility = InputAccessibility::new(Some(role)).with_label(Some(name));
        self.view.update(cx, |view, cx| {
            view.set_editor_style(style);
            view.set_accessibility(accessibility);
            view.set_fold_placeholder_renderer(Some(stand_in), cx);
            cx.notify();
        });
    }

    // What its owner asks and says

    pub fn text(&self) -> &Rope {
        self.document.buffer().text()
    }

    /// Another text in this one's place, as one step to undo. For a cluster's
    /// object that changed, an answer that came.
    pub fn set_text(&mut self, text: impl Into<Rope>, window: &mut Window, cx: &mut Context<Self>) {
        self.end_composing(window, cx);
        let selections = sorted(&self.standing(cx));
        let applied = self.document.buffer_mut().replace_all(&text.into(), &selections);
        self.follow(applied, window, cx);
    }

    /// In the text's order, in bytes.
    pub fn selections(&self, cx: &App) -> Vec<Selection> {
        sorted(&self.places(cx))
    }

    /// Selects these, the first of them the active one, and goes there; when
    /// the file isn't read yet, once it is.
    pub fn select(&mut self, selections: &[Selection], cx: &mut Context<Self>) {
        let selections = selections.to_vec();
        self.go_when_read(move |_| selections, cx);
    }

    pub(crate) fn go_when_read(
        &mut self,
        places: impl FnOnce(&Rope) -> Vec<Selection> + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.is_reading() || self.is_missing() {
            self.asked_for = Some(Box::new(places));
        } else {
            self.show(self.valid(&places(self.text())), cx);
        }
    }

    pub fn file(&self) -> Option<&Path> {
        self.document.file().map(|file| file.path()).or(self.opening.as_deref())
    }

    pub fn name(&self) -> SharedString {
        let name = self.file().and_then(Path::file_name);
        name.map_or(self.options.name.clone(), |name| name.to_string_lossy().into_owned().into())
    }

    pub fn language(&self) -> Option<&'static Language> {
        self.colors.language()
    }

    pub fn set_language(&mut self, language: Option<&'static Language>, cx: &mut Context<Self>) {
        self.options.language = language;
        self.colors.reset(language, self.document.buffer().text());
        self.parse(cx);
        self.breadcrumb_asks(cx);
        cx.notify();
    }

    pub fn is_read_only(&self) -> bool {
        self.options.read_only || self.document.read_only().is_some()
    }

    pub fn set_read_only(&mut self, read_only: bool, cx: &mut Context<Self>) {
        self.options.read_only = read_only;
        self.dress(cx);
        cx.notify();
    }

    /// Whether closing it would lose something. Never so without a file: what
    /// is typed there is its owner's to keep.
    pub fn is_unsaved(&self) -> bool {
        self.document.is_unsaved()
    }

    pub fn is_reading(&self) -> bool {
        matches!(self.stage, Stage::Reading)
    }

    pub fn look(&self) -> &Look {
        &self.look
    }

    pub fn set_look(&mut self, look: Look, cx: &mut Context<Self>) {
        if look != self.look {
            self.look = look;
            self.colors.repaint();
            if let Some(search) = &mut self.search {
                search.forget_marks();
            }
            self.forget_highlight_marks();
            if self.is_live_preview() {
                self.live_draws(cx);
            }
            self.dress(cx);
            cx.notify();
        }
    }

    // Among themselves

    /// As places in this text, whoever they are from.
    fn valid(&self, selections: &[Selection]) -> Vec<Place> {
        let text = self.document.buffer().text();
        let place = |one: &Selection| {
            let start = position::clamp(text, one.start);
            (start..position::clamp(text, one.end).max(start), false)
        };
        if selections.is_empty() {
            return vec![(0..0, false)];
        }
        selections.iter().map(place).collect()
    }

    /// A text that is a file, and not one that others embed.
    pub(crate) fn is_of_a_file(&self) -> bool {
        self.is_here() && self.document.file().is_some()
    }

    /// There is a text, and not something else in its place.
    pub(crate) fn is_here(&self) -> bool {
        matches!(self.stage, Stage::Ready)
    }

    pub(crate) fn can_edit(&self) -> bool {
        self.is_here() && !self.is_read_only() && !self.is_beside()
    }

    pub(crate) fn is_line(&self) -> bool {
        self.options.shape == Shape::Line
    }

    pub(crate) fn language_id(&self) -> Option<&'static str> {
        self.colors.language().map(|language| language.id)
    }

    pub(crate) fn tell_unsaved(&mut self, cx: &mut Context<Self>) {
        let is_unsaved = self.is_unsaved();
        if is_unsaved != self.was_unsaved {
            self.was_unsaved = is_unsaved;
            cx.emit(EditorEvent::Unsaved(is_unsaved));
        }
    }

    /// What is being composed stays, as if it had been typed.
    pub(crate) fn end_composing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.composing.take().is_some() {
            self.view.update(cx, |view, cx| {
                gpui::EntityInputHandler::unmark_text(view, window, cx);
            });
        }
    }

    pub(crate) fn set_wraps(&mut self, wraps: bool, window: &mut Window, cx: &mut Context<Self>) {
        let wraps = wraps && !self.has_long_lines && !self.is_line();
        if wraps != self.wraps {
            self.wraps = wraps;
            self.view.update(cx, |view, cx| view.set_soft_wrap(wraps, window, cx));
        }
    }

    fn line_height(&self) -> Pixels {
        px((self.look.font_size * self.look.line_height).round())
    }

    /// After a frame: whether what is seen now lacks its colours or marks.
    /// They are got when the frame is done.
    fn see(pane: &Entity<Self>, window: &mut Window, cx: &mut App) {
        let this = pane.read(cx);
        this.vim_was_drawn();
        if let Some(rows) = this.lacks_room(cx) {
            // Where it was to go is looked at when that is done.
            let pane = pane.clone();
            window.defer(cx, move |_, cx| pane.update(cx, |pane, cx| pane.make_room(rows, cx)));
        } else if let Some(aim) = this.missed(cx) {
            let pane = pane.clone();
            window.defer(cx, move |_, cx| pane.update(cx, |pane, cx| pane.aim_again(aim, cx)));
        } else if let Some(rows) = this.lacks_change_rows() {
            let pane = pane.clone();
            window.defer(cx, move |_, cx| {
                pane.update(cx, |pane, cx| pane.make_change_rows(rows, cx));
            });
        }
        let this = pane.read(cx);
        let Some(seen) = this.seen(cx) else { return };
        if this.lacks_colors(&seen)
            || this.lacks_marks(&seen)
            || this.lacks_strip(&seen)
            || this.lacks_arrows(&seen)
            || this.lacks_highlight(&seen)
            || this.lacks_blame(cx)
            || this.lacks_folds()
        {
            let pane = pane.clone();
            window.defer(cx, move |_, cx| {
                pane.update(cx, |pane, cx| {
                    pane.look_up_colors(seen.clone(), cx);
                    pane.mark(&seen, cx);
                    pane.draw_strip(&seen, cx);
                    pane.draw_arrows(&seen, cx);
                    pane.mark_highlight(&seen, cx);
                    pane.ask_who(cx);
                    pane.tell_folds(cx);
                });
            });
        }
    }

    fn text_area(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let pane = cx.entity();
        let typing = matches!(self.stage, Stage::Ready) && !self.is_read_only();
        // Vim's keys may be an input method's in a text that isn't written to.
        let takes_text = typing || self.vim.is_some();
        let popups = self.popups(cx);
        let view = self.view.clone();
        let over = canvas(
            |_, _, _| (),
            move |bounds, (), window, cx| {
                if takes_text {
                    let focus = view.focus_handle(cx);
                    let input = Typing::new(pane.clone(), bounds, view.clone());
                    window.handle_input(&focus, input, cx);
                }
                Self::see(&pane, window, cx);
                // Whoever scrolls wants to be there, not where it was going.
                let (by_wheel, by_bar) = (pane.clone(), pane.clone());
                window.on_mouse_event(move |event: &ScrollEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture && bounds.contains(&event.position) {
                        by_wheel.read(cx).aim_ends();
                    }
                });
                window.on_mouse_event(move |event: &MouseDownEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture && bounds.contains(&event.position) {
                        by_bar.read(cx).aim_ends();
                    }
                });
                if pane.read(cx).is_live_preview() {
                    let pane = pane.clone();
                    window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                        // After the view, which selects up to here.
                        if phase == DispatchPhase::Bubble {
                            pane.update(cx, |pane, cx| pane.live_released(cx));
                        }
                    });
                }
                Self::paint_problems(&pane, window, cx);
                Self::paint_live(&pane, window, cx);
                Self::paint_link(&pane, window, cx);
                Self::paint_cursors(&pane, window, cx);
                Self::mind_popups(&pane, window, cx);
            },
        );
        div()
            .id("text")
            .key_context(keys::TEXT)
            .size_full()
            .on_mouse_move(cx.listener(Self::pointer_moves))
            .on_hover(cx.listener(Self::pointer_enters))
            .capture_any_mouse_down(cx.listener(Self::pointer_presses))
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|pane, _, _, cx| pane.go_through(true, cx)),
            )
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Forward),
                cx.listener(|pane, _, _, cx| pane.go_through(false, cx)),
            )
            .on_modifiers_changed(cx.listener(Self::modifiers_change))
            .on_action(cx.listener(Self::show_menu))
            .when(typing, |area| {
                area.on_action(cx.listener(Self::undo))
                    .on_action(cx.listener(Self::redo))
                    .on_action(cx.listener(Self::cut))
                    .on_action(cx.listener(Self::paste))
                    .on_action(cx.listener(Self::enter))
                    .on_action(cx.listener(Self::backspace))
                    .on_action(cx.listener(Self::delete_forward))
                    .on_action(cx.listener(Self::delete_word_back))
                    .on_action(cx.listener(Self::delete_word_forward))
                    .on_action(cx.listener(Self::delete_to_line_start))
                    .on_action(cx.listener(Self::delete_to_line_end))
                    .on_action(cx.listener(Self::indent))
                    .on_action(cx.listener(Self::outdent))
                    .on_action(cx.listener(Self::insert_line_below))
                    .on_action(cx.listener(Self::insert_line_above))
                    .on_action(cx.listener(Self::toggle_comment))
                    .on_action(cx.listener(Self::bold))
                    .on_action(cx.listener(Self::italic))
                    .on_action(cx.listener(Self::toggle_task))
                    .on_action(cx.listener(Self::move_lines_up))
                    .on_action(cx.listener(Self::move_lines_down))
                    .on_action(cx.listener(Self::copy_lines_up))
                    .on_action(cx.listener(Self::copy_lines_down))
                    .on_action(cx.listener(Self::delete_lines))
                    .on_action(cx.listener(Self::join_lines))
                    .on_action(cx.listener(Self::revert_hunk))
                    .on_action(cx.listener(Self::accept_ours))
                    .on_action(cx.listener(Self::accept_theirs))
                    .on_action(cx.listener(Self::accept_both))
            })
            .when(!self.is_line(), |area| self.fold_keys(area, cx))
            // The view would take what it has for all there is.
            .capture_action(cx.listener(|pane, _: &SelectAll, window, cx| {
                pane.fill_whole(window, cx);
            }))
            .capture_action(cx.listener(|pane, _: &MoveToEnd, window, cx| {
                pane.fill_whole(window, cx);
            }))
            .capture_action(cx.listener(|pane, _: &SelectToEnd, window, cx| {
                pane.fill_whole(window, cx);
            }))
            // The list's, while there is one; else the text's.
            .capture_action(cx.listener(Self::completion_up))
            .capture_action(cx.listener(Self::completion_down))
            .capture_action(cx.listener(Self::completion_enter))
            .capture_action(cx.listener(Self::completion_tab))
            .capture_action(cx.listener(Self::escape_popups))
            .on_action(cx.listener(Self::show_completions))
            .on_action(cx.listener(Self::show_signature))
            .on_action(cx.listener(Self::show_hover))
            .on_action(cx.listener(Self::find_definition))
            .on_action(cx.listener(Self::find_references))
            .on_action(cx.listener(Self::rename_symbol))
            .on_action(cx.listener(Self::format_document))
            .on_action(cx.listener(Self::tab))
            .on_action(cx.listener(Self::back_tab))
            .on_action(cx.listener(Self::escape))
            .on_action(cx.listener(Self::select_next_match))
            .on_action(cx.listener(Self::select_all_matches))
            .on_action(cx.listener(Self::next_problem))
            .on_action(cx.listener(Self::previous_problem))
            .on_action(cx.listener(Self::show_old_lines))
            .on_action(cx.listener(|pane, _: &keys::ToggleWrap, window, cx| {
                pane.set_wraps(!pane.wraps, window, cx);
            }))
            .map(|area| {
                let editor = Editor::new(&self.view);
                if !self.options.relative_line_numbers {
                    return area.child(editor);
                }
                let caret = self.view.read(cx).cursor();
                let line = position::line(self.text(), caret) + 1;
                area.child(editor.with_line_number_renderer(Relative { line }))
            })
            .children(self.change_box(cx))
            // After the view: the last to take the keyboard has it.
            .child(over.absolute().top_0().left_0().size_full())
            .children(popups)
            .into_any_element()
    }
}

impl EventEmitter<EditorEvent> for EditorPane {}

impl Focusable for EditorPane {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.view.focus_handle(cx)
    }
}

impl Render for EditorPane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = &self.look;
        let pane = div()
            .key_context(keys::EDITOR)
            .flex()
            .flex_col()
            .w_full()
            .bg(look.background)
            .text_color(look.text)
            .font(look.font.clone())
            .text_size(px(look.font_size))
            .line_height(relative(look.line_height))
            .map(|it| self.edited(it, window, cx))
            // Grey in the menus while it would do nothing: a save formats too.
            .when(self.is_unsaved() || self.options.format_on_save, |it| {
                it.on_action(cx.listener(|pane, _: &keys::Save, window, cx| {
                    pane.save(window, cx).detach();
                }))
            })
            .on_action(cx.listener(|pane, _: &keys::Find, window, cx| pane.find(window, cx)))
            .on_action(cx.listener(|pane, _: &keys::FindNext, window, cx| {
                pane.choose(true, window, cx);
            }))
            .on_action(cx.listener(|pane, _: &keys::FindPrevious, window, cx| {
                pane.choose(false, window, cx);
            }))
            .on_action(cx.listener(Self::replace))
            .on_action(cx.listener(Self::next_change))
            .on_action(cx.listener(Self::previous_change))
            .on_action(cx.listener(Self::replace_all))
            .on_action(cx.listener(Self::next_conflict))
            .on_action(cx.listener(Self::previous_conflict))
            .on_action(cx.listener(Self::mark_resolved))
            .on_action(cx.listener(|pane, _: &keys::ListProblems, window, cx| {
                pane.list_problems(ProblemsOf::OpenFiles, window, cx);
            }))
            .on_action(cx.listener(|pane, _: &keys::FixProblems, _, cx| pane.fix_problems(cx)))
            .on_action(cx.listener(|pane, _: &keys::RestartServer, _, cx| pane.restart_server(cx)))
            .when(self.has_commit(cx), |it| {
                it.on_action(cx.listener(|pane, _: &keys::ShowCommit, window, cx| {
                    pane.show_commit(window, cx);
                }))
            })
            .when(self.is_helped(cx), |it| {
                it.on_action(cx.listener(|pane, _: &keys::Validate, window, cx| {
                    pane.validate(window, cx);
                }))
            })
            .on_action(cx.listener(Self::list_symbols))
            .on_action(cx.listener(Self::go_back))
            .on_action(cx.listener(Self::go_forward))
            .on_action(cx.listener(Self::go_to_line))
            .on_action(cx.listener(Self::go_to_file));
        // What can't be done now is nobody's, so that a menu of the app's is grey.
        let pane = pane
            .when(self.can_go_elsewhere(), |pane| {
                pane.on_action(cx.listener(|pane, _: &keys::SaveAs, window, cx| {
                    pane.save_as(window, cx).detach();
                }))
            })
            .when(self.is_of_a_file(), |pane| {
                pane.on_action(cx.listener(|_, _: &keys::OpenElsewhere, _, cx| {
                    cx.emit(EditorEvent::OpenElsewhere { asks: false });
                }))
                .on_action(cx.listener(|_, _: &keys::OpenWith, _, cx| {
                    cx.emit(EditorEvent::OpenElsewhere { asks: true });
                }))
                .on_action(cx.listener(|_, _: &keys::Run, _, cx| {
                    cx.emit(EditorEvent::OfferRunnables);
                }))
            })
            .when(self.is_named_in_notes(), |pane| {
                pane.on_action(cx.listener(|_, _: &keys::CopyNoteLink, _, cx| {
                    cx.emit(EditorEvent::CopyNoteLink);
                }))
                .on_action(cx.listener(|_, _: &keys::NotesMentioning, _, cx| {
                    cx.emit(EditorEvent::NotesMentioning);
                }))
            })
            .when(self.can_make_file(), |pane| {
                pane.on_action(cx.listener(|pane, _: &keys::CreateFile, window, cx| {
                    pane.make_file(window, cx);
                }))
            });
        if self.is_line() {
            let menu = self.menu_box(window, cx);
            let pane = pane.h(self.line_height()).child(self.text_area(cx));
            return pane.children(menu).into_any_element();
        }
        let no_text = self.no_text(cx);
        pane.size_full()
            // Without a text its keys, to go to another file say, are heard here.
            .when(no_text.is_some(), |pane| {
                pane.track_focus(&self.view.focus_handle(cx))
                    .on_key_down(cx.listener(Self::key_without_text))
            })
            .children(self.breadcrumb_line(cx))
            .children(self.notice(cx))
            .children(self.merge_bar(cx))
            .child(div().relative().flex_1().min_h_0().map(|area| {
                match no_text {
                    Some(no_text) => area.child(no_text).children(self.picker_box(cx)),
                    None => area
                        .child(self.text_area(cx))
                        .children(self.find_bar(cx))
                        .children(self.picker_box(cx))
                        .children(self.rename_box(cx)),
                }
            }))
            .children(self.foot(cx))
            .children(self.commit_card(cx))
            .children(self.menu_box(window, cx))
            .into_any_element()
    }
}
