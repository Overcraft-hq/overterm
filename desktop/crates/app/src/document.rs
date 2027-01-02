//! A file in the window: its text in the editor, what it shows in a preview,
//! or one of the two at a time where a file has both.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AnyElement, App, Bounds, Context, Entity, EventEmitter, FocusHandle, Focusable, KeyBinding,
    KeyBindingContextPredicate, Pixels, SharedString, Subscription, Task, Window, WindowHandle,
    actions, div, prelude::*,
};
use overterm_conflicts::ConflictPanes;
use overterm_editor::{EditorEvent, EditorPane, NoteLink, Options, Target, VimMemory, Whereabouts};
use overterm_field::edit::{Redo, Save, Undo};
use overterm_field::{chosen, here};
use overterm_git::conflict::Side;
use overterm_kubernetes::{Begins, Clusters, Manifest};
use overterm_layout::FilePlace;
use overterm_notes_view::{Goes, Inside, Notes, Picture, Reader, ReaderEvent, ReaderLook, Written};
use overterm_platform::process::Processes;
use overterm_platform::{Folder, checkout_of};
use overterm_preview::{Preview, PreviewPane, Readers, switch};
use overterm_terminal::{Launch, TerminalSettings};
use overterm_terraform_view::Terraform;
use overterm_window::{ChromeTheme, Node, Workspace, words_of_both};

use crate::editing::Editing;
use crate::settings::{Letters, Settings};
use crate::terraform::{Bar, Pressed, Terraforms};

actions!(overterm, [SwitchView]);

/// The name it has for the keyboard.
pub const CONTEXT: &str = "OvertermDocument";

/// The keys that turn from its text to its preview and back, when nobody chose
/// others.
pub const SWITCH: &str = if cfg!(target_os = "macos") { "cmd-shift-v" } else { "ctrl-shift-v" };
/// Its name in the file of a person's keys.
const SWITCHES: &str = "editor.markdownPreview";

/// How long after the last line a drawing is saved, as Obsidian does it: one has no Save to
/// forget.
const REST: Duration = Duration::from_secs(1);
const MEANWHILE: &str = "Another program changed this drawing while you drew. What is here is yours, and isn’t saved: Save keeps it, and Undo under Text brings the other’s back.";
const NOT_SAVED: &str =
    "The drawing isn’t saved: under Text it says why. What you drew stays there until it is.";
const ON_PAPER: &str = "A drawing isn’t printed: Export Drawing… makes a picture of it.";
const ONLY_READ: &str = "This file can only be read: what is drawn on it isn’t kept.";

pub fn bind_keys(cx: &mut App) {
    let place = KeyBindingContextPredicate::parse(CONTEXT).expect("a name");
    let place = Some(Rc::new(place));
    let keys = chosen::keys(SWITCHES, &[SWITCH], cx).into_iter().filter_map(|key| {
        let key = chosen::heard(&key, cx);
        KeyBinding::load(&key, Box::new(SwitchView), place.clone(), true, None, cx).ok()
    });
    let keys = keys.collect::<Vec<_>>();
    cx.bind_keys(keys);
}

/// What the editor says goes on to the owner.
pub struct Document {
    file: PathBuf,
    launch: Launch,
    /// The app's part of them; the person's is the settings'.
    options: Options,
    memory: VimMemory,
    preferred: Entity<Settings>,
    terraforms: Entity<Terraforms>,
    terraform: Entity<Terraform>,
    clusters: Entity<Clusters>,
    settings: TerminalSettings,
    /// How it can be shown, when that isn't its text alone.
    kind: Option<Preview>,
    preview: Option<Entity<PreviewPane>>,
    notes: Entity<Notes>,
    /// It is a note, a base, a canvas or a drawing of a vault that is open: it has a reading
    /// view.
    is_note: bool,
    /// The last of these, by its name or its text.
    is_drawing: bool,
    /// Somebody was sent to its text, which is what is shown then.
    is_text_asked: bool,
    /// What was drawn isn't saved by itself, until the person saves it: another program wrote
    /// the file too, or it couldn't be written.
    is_held: bool,
    /// Saves what was drawn, once nothing is for a while.
    keeping: Option<Task<()>>,
    _opened: Option<Subscription>,
    reader: Option<Entity<Reader>>,
    reads: Option<Subscription>,
    /// Once it was opened it stays, for what is written and undone in it.
    editor: Option<Entity<EditorPane>>,
    /// The editor, with a merge's sides beside it while asked; Mark Resolved told to git.
    conflicts: Option<Entity<ConflictPanes>>,
    /// Of YAML: what its checkout's cluster says of it. It draws the editor.
    manifest: Option<Entity<Manifest>>,
    /// Under its text, where that is Terraform's.
    terraform_bar: Option<Entity<Bar>>,
    shows_text: bool,
    /// Where to go in its text, once it is known what it is.
    awaited: Option<Target>,
    /// Where one was in it the last time, until its text is shown again.
    was: Option<FilePlace>,
    /// The same, read and not written, at a heading or a block of it.
    is_read: Option<Option<String>>,
    /// The same, to be written in.
    is_written: Option<Option<String>>,
    /// The heading or the block of its text to go to, once that is read.
    heading: Option<String>,
    /// Whether its text is drawn as what it says, as the person turned it here;
    /// the settings' where they didn't.
    is_live: Option<bool>,
    /// How the file it was saved to can be shown.
    looking: Option<Task<()>>,
    /// Of the vaults, another of which may be chosen.
    _vaults: Subscription,
    focus: FocusHandle,
}

impl EventEmitter<EditorEvent> for Document {}

impl Document {
    pub fn open(
        file: PathBuf,
        editing: &Editing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let kind = kind_of(&file, cx);
        cx.spawn_in(window, async move |document, cx| {
            let kind = kind.await;
            here::update(&document, cx, |document, window, cx| {
                document.kind = kind;
                document.is_note = document.notes.read(cx).is_note(&document.file, cx);
                document.show(!kind.is_some_and(|kind| kind.is_first()), window, cx);
                if document.notes.read(cx).is_drawn_first(&document.file, cx) {
                    // What it shows is made of its text, which is there then.
                    document.show(false, window, cx);
                }
                if let Some(was) = document.was.take() {
                    document.go_back_to(was, window, cx);
                }
                if let Some(target) = document.awaited.take() {
                    document.go_to(&target, window, cx);
                }
                if let Some(anchor) = document.is_read.take() {
                    document.read_at(anchor, window, cx);
                }
                if let Some(anchor) = document.is_written.take() {
                    document.write_at(anchor, window, cx);
                }
            });
        })
        .detach();
        let vaults = here::observe(&editing.notes, window, cx, |document, _, window, cx| {
            document.look_for_vault(window, cx);
        });
        Self {
            file,
            launch: editing.launch.clone(),
            options: editing.options.clone(),
            memory: editing.memory.clone(),
            preferred: editing.settings.clone(),
            terraforms: editing.terraforms.clone(),
            terraform: editing.terraform.clone(),
            clusters: editing.clusters.clone(),
            settings: editing.configuration.read(cx).settings().clone(),
            kind: None,
            preview: None,
            notes: editing.notes.clone(),
            is_note: false,
            is_drawing: false,
            is_text_asked: false,
            is_held: false,
            keeping: None,
            _opened: None,
            reader: None,
            reads: None,
            editor: None,
            conflicts: None,
            manifest: None,
            terraform_bar: None,
            shows_text: false,
            awaited: None,
            was: None,
            is_read: None,
            is_written: None,
            heading: None,
            is_live: None,
            looking: None,
            _vaults: vaults,
            focus: cx.focus_handle(),
        }
    }

    pub fn name(&self) -> SharedString {
        self.file.file_name().unwrap_or(self.file.as_os_str()).to_string_lossy().into_owned().into()
    }

    pub fn file(&self) -> &Path {
        &self.file
    }

    /// Its text at a place in it, also when what is shown is its preview. What
    /// has no text stays as it is.
    pub fn go_to(&mut self, target: &Target, window: &mut Window, cx: &mut Context<Self>) {
        // The file, and nowhere in it: it is shown as it is.
        if matches!(target, Target::File(_)) {
            return;
        }
        self.is_text_asked = true;
        if self.editor.is_none() && self.preview.is_none() {
            self.awaited = Some(target.clone());
            return;
        }
        if self.kind.is_some_and(|kind| !kind.is_text) {
            return;
        }
        if !self.shows_text {
            self.show(true, window, cx);
        }
        if let Some(editor) = &self.editor {
            editor.update(cx, |editor, cx| editor.go_to(target, cx));
            window.focus(&editor.focus_handle(cx), cx);
        }
    }

    /// Where one is in its text, while that is what is shown.
    pub fn place(&self, cx: &App) -> Option<FilePlace> {
        // Not read yet: it is still where it was.
        self.was.or_else(|| {
            self.editor
                .as_ref()
                .filter(|_| self.shows_text)?
                .read(cx)
                .place(cx)
                .map(|it| FilePlace { from: it.from, to: it.to, top: it.top })
        })
    }

    /// Its text as it was left, and the keyboard where it is.
    pub fn go_back_to(&mut self, was: FilePlace, window: &mut Window, cx: &mut Context<Self>) {
        self.is_text_asked = true;
        if self.editor.is_none() && self.preview.is_none() {
            self.was = Some(was);
            return;
        }
        if self.kind.is_some_and(|kind| !kind.is_text) {
            return;
        }
        if !self.shows_text {
            self.show(true, window, cx);
        }
        if let Some(editor) = &self.editor {
            let was = Whereabouts { from: was.from, to: was.to, top: was.top };
            editor.update(cx, |editor, cx| editor.go_back_to(was, cx));
        }
    }

    /// Its text can be seen, and something else of it.
    pub fn has_both(&self) -> bool {
        self.is_note || self.kind.is_some_and(|kind| kind.is_text)
    }

    /// Its reading view, at a heading or a block of it: a link in another note's
    /// was followed. A file that has none is shown as it is.
    pub fn read_at(&mut self, anchor: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        if self.editor.is_none() && self.preview.is_none() {
            self.is_read = Some(anchor);
            return;
        }
        if !self.is_note {
            return;
        }
        if self.shows_text {
            self.show(false, window, cx);
        }
        if let Some((reader, anchor)) = self.reader.as_ref().zip(anchor) {
            reader.update(cx, |reader, cx| reader.go_to(&anchor, cx));
        }
        window.focus(&self.focus_handle(cx), cx);
    }

    /// Its text, at a heading or a block of it: a link in another note's text was
    /// followed. A file that has none is shown as it is.
    pub fn write_at(
        &mut self,
        anchor: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // To a drawing, and nowhere in its text: the drawing is what is meant.
        if anchor.is_none() && self.is_drawing && !self.shows_text {
            return window.focus(&self.focus_handle(cx), cx);
        }
        self.is_text_asked |= anchor.is_some();
        if self.editor.is_none() && self.preview.is_none() {
            self.is_written = Some(anchor);
            return;
        }
        if self.kind.is_some_and(|kind| !kind.is_text) {
            return;
        }
        if !self.shows_text {
            self.show(true, window, cx);
        }
        self.heading = anchor;
        self.go_to_heading(cx);
        window.focus(&self.focus_handle(cx), cx);
    }

    fn go_to_heading(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = self.editor.clone().filter(|it| !it.read(cx).is_reading()) else {
            return;
        };
        let Some(anchor) = self.heading.take() else { return };
        let line = overterm_notes_view::line_of(&editor.read(cx).text().to_string(), &anchor);
        editor.update(cx, |editor, cx| match line {
            Some(line) => {
                let file = self.file.clone();
                editor.go_to(&Target::Line { file, line: line + 1, column: Some(1) }, cx);
            }
            None => editor.say(format!("“{anchor}” isn’t in the note."), cx),
        });
    }

    /// Where a link of its text goes.
    pub fn follow(&mut self, to: &NoteLink, window: &mut Window, cx: &mut Context<Self>) {
        let goes = self.notes.update(cx, |it, cx| it.follow(&self.file, to, cx));
        cx.spawn_in(window, async move |document, cx| {
            let goes = goes.await;
            here::update(&document, cx, |document, window, cx| document.go(goes, window, cx));
        })
        .detach();
    }

    fn go(&mut self, goes: Goes, window: &mut Window, cx: &mut Context<Self>) {
        let here = window.window_handle().downcast::<Workspace>();
        match goes {
            Goes::Here(anchor) => {
                self.heading = anchor;
                self.go_to_heading(cx);
            }
            Goes::Note { file, anchor } => {
                cx.defer(move |cx| crate::host::write_at(&file, anchor, here, cx));
            }
            Goes::Open(file) => {
                cx.defer(move |cx| crate::host::go_to(&Target::File(file), here, cx));
            }
            Goes::Code { file, line, column } => go_to_code(file, line, column, here, cx),
            Goes::Reveal(file) => cx.reveal_path(&file),
            Goes::Out(address) => cx.open_url(&address),
            Goes::Nowhere(why) => {
                if let Some(editor) = &self.editor {
                    editor.update(cx, |it, cx| {
                        it.go_to_pressed(cx);
                        it.say(why, cx);
                    });
                }
            }
        }
    }

    /// A note that somebody writes, not one that is a base, a canvas or a drawing.
    fn is_written_note(&self, cx: &App) -> bool {
        self.is_note && !self.is_drawing && !self.notes.read(cx).is_drawn_first(&self.file, cx)
    }

    /// Whether its text is drawn as what it says: a note's only.
    fn draws_live(&self, cx: &App) -> bool {
        self.is_written_note(cx)
            && self.is_live.unwrap_or_else(|| self.preferred.read(cx).is_on("notes.livePreview"))
    }

    fn tell_live(&self, window: &mut Window, cx: &mut Context<Self>) {
        let (is_live, is_written) = (self.draws_live(cx), self.is_written_note(cx));
        let has_notes = self.notes.read(cx).is_on();
        if let Some(editor) = &self.editor {
            editor.update(cx, |it, cx| {
                it.set_live_preview(is_live, window, cx);
                it.set_has_notes(has_notes);
                if it.is_note() != is_written {
                    it.set_note(is_written.then(|| Notes::help(&self.notes, &self.file)), cx);
                }
            });
        }
    }

    /// For this note, as long as it is open; its text is brought for it.
    pub fn turn_live(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.is_live = Some(!self.shows_text || !self.draws_live(cx));
        if !self.shows_text {
            self.show(true, window, cx);
        }
        self.tell_live(window, cx);
    }

    /// Another vault may have been opened, or this one closed.
    fn look_for_vault(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (is_note, has_notes) = {
            let notes = self.notes.read(cx);
            (notes.is_note(&self.file, cx), notes.is_on())
        };
        if let Some(editor) = &self.editor {
            editor.update(cx, |it, _| it.set_has_notes(has_notes));
        }
        if self.is_note == is_note || self.editor.is_none() {
            return;
        }
        self.is_note = is_note;
        self.look_for_drawing(window, cx);
        if !is_note {
            if !self.shows_text && self.kind.is_none() {
                self.show(true, window, cx);
            }
            self.reader = None;
        }
        self.tell_live(window, cx);
        cx.notify();
    }

    /// Whether it is a drawing its text says, once that is read. One whose name says a note
    /// is shown as what it is then, unless somebody was sent to its text.
    fn look_for_drawing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.editor.as_ref().map(|it| it.read(cx)) else { return };
        if editor.is_reading() {
            return;
        }
        let was = self.is_drawing;
        let notes = self.notes.read(cx);
        self.is_drawing = self.is_note
            && self.preview.is_none()
            && notes.is_drawing(&self.file, &editor.text().to_string(), cx);
        if self.is_drawing == was || !self.is_drawing || notes.is_drawn_first(&self.file, cx) {
            return;
        }
        (self.reader, self.reads) = (None, None);
        let shows_text = self.is_text_asked || !overterm_notes_view::can_draw();
        self.show(shows_text, window, cx);
        self.tell_live(window, cx);
    }

    /// Where somebody types, of what is shown.
    pub fn typing_places(&self, cx: &App) -> Vec<Bounds<Pixels>> {
        match (self.shows_text, &self.editor, &self.preview) {
            (true, Some(editor), _) => editor.read(cx).typing_places(cx),
            (false, _, Some(preview)) => preview.read(cx).typing_places(cx),
            _ => Vec::new(),
        }
    }

    /// Why it can't go to another window just now.
    pub fn stays(&self, cx: &App) -> Option<&'static str> {
        if self.editor.is_none() && self.preview.is_none() || self.looking.is_some() {
            return Some("is still being read");
        }
        if let Some(why) = self.manifest.as_ref().and_then(|it| it.read(cx).stays()) {
            return Some(why);
        }
        self.editor.as_ref().and_then(|editor| editor.read(cx).stays())
    }

    /// It is about to be another window's.
    pub fn leave_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(editor) = &self.editor {
            editor.update(cx, |editor, cx| editor.leave_window(window, cx));
        }
        if let Some(preview) = &self.preview {
            preview.update(cx, |preview, cx| preview.leave_window(window, cx));
        }
        if let Some(reader) = &self.reader {
            reader.update(cx, |reader, _| reader.leave_window());
        }
    }

    pub fn enter_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(editor) = &self.editor {
            editor.update(cx, |editor, cx| editor.enter_window(window, cx));
        }
        if let Some(preview) = &self.preview {
            preview.update(cx, |preview, cx| preview.enter_window(window, cx));
        }
        if let Some(reader) = &self.reader {
            reader.update(cx, |reader, cx| reader.enter_window(window, cx));
        }
        // What it says is heard in the window it is in.
        self._vaults = here::observe(&self.notes.clone(), window, cx, |document, _, window, cx| {
            document.look_for_vault(window, cx);
        });
        self.hear_reader(window, cx);
    }

    pub fn editor(&self) -> Option<&Entity<EditorPane>> {
        self.editor.as_ref()
    }

    #[cfg(test)]
    pub fn shows_text(&self) -> bool {
        self.shows_text
    }

    #[cfg(feature = "diagnose")]
    pub fn preview(&self) -> Option<&Entity<PreviewPane>> {
        self.preview.as_ref()
    }

    pub fn set_settings(&mut self, settings: TerminalSettings, cx: &mut Context<Self>) {
        self.settings = settings;
        if let Some(editor) = &self.editor {
            let look = editor_look(&self.settings, &self.preferred.read(cx).letters());
            editor.update(cx, |editor, cx| editor.set_look(look, cx));
        }
        if let Some(manifest) = &self.manifest {
            let theme = ChromeTheme::of_terminal(&self.settings);
            manifest.update(cx, |it, cx| it.set_theme(theme, cx));
        }
        if let Some(bar) = &self.terraform_bar {
            let theme = ChromeTheme::of_terminal(&self.settings);
            bar.update(cx, |it, cx| it.set_theme(theme, cx));
        }
        if let Some(preview) = &self.preview {
            preview.update(cx, |preview, cx| preview.set_look(preview_look(&self.settings), cx));
        }
        if let Some(reader) = &self.reader {
            let look =
                reader_look(&editor_look(&self.settings, &self.preferred.read(cx).letters()));
            reader.update(cx, |reader, cx| reader.set_look(look, cx));
        }
        cx.notify();
    }

    /// The person set something else.
    pub fn prefer(
        &mut self,
        settings: &Entity<Settings>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = &self.editor else { return };
        let settings = settings.read(cx);
        let options = settings.editor(&self.options, &self.memory);
        let look = editor_look(&self.settings, &settings.letters());
        editor.update(cx, |editor, cx| {
            editor.prefer(&options, window, cx);
            editor.set_look(look, cx);
        });
        self.tell_live(window, cx);
    }

    fn show(&mut self, text: bool, window: &mut Window, cx: &mut Context<Self>) {
        let had_focus = self.focus_handle(cx).is_focused(window);
        self.shows_text = text;
        match self.kind {
            _ if text => {
                if self.editor.is_none() {
                    self.open_editor(window, cx);
                }
            }
            Some(kind) if self.preview.is_none() => self.open_preview(kind, window, cx),
            None if self.is_note && self.reader.is_none() => self.open_reader(window, cx),
            _ => {}
        }
        if let Some(reader) = &self.reader {
            reader.update(cx, |reader, cx| reader.set_hidden(text, window, cx));
        }
        self.tell_reader(cx);
        if let Some(preview) = &self.preview {
            preview.update(cx, |preview, cx| preview.set_hidden(text, cx));
        }
        self.tell_unsaved(cx);
        if had_focus {
            window.focus(&self.focus_handle(cx), cx);
        }
        cx.notify();
    }

    /// The preview shows what is written and not saved, or says that it doesn't.
    /// Hidden, it needn't know of every letter.
    fn tell_unsaved(&self, cx: &mut Context<Self>) {
        let Some(preview) = self.preview.as_ref().filter(|_| !self.shows_text) else { return };
        let editor = self.editor.as_ref().map(|editor| editor.read(cx));
        let text = editor.filter(|editor| editor.is_unsaved()).map(|editor| editor.text().clone());
        preview.update(cx, |preview, cx| preview.set_unsaved(text.as_ref(), cx));
    }

    /// The reading view is of the text as it is here, saved or not.
    fn tell_reader(&self, cx: &mut Context<Self>) {
        let Some(reader) = self.reader.as_ref().filter(|_| !self.shows_text) else { return };
        let Some(editor) = self.editor.as_ref().map(|editor| editor.read(cx)) else { return };
        if !editor.is_reading() {
            let text = editor.text().to_string();
            reader.update(cx, |reader, cx| reader.set_text(text, cx));
        }
    }

    fn open_reader(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let look = reader_look(&editor_look(&self.settings, &self.preferred.read(cx).letters()));
        let (notes, file) = (self.notes.clone(), self.file.clone());
        self.reader = Some(cx.new(|cx| {
            let reader = Reader::new(notes, file, look, window, cx);
            if self.is_drawing { reader.of_drawing() } else { reader }
        }));
        self.hear_reader(window, cx);
    }

    fn hear_reader(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reads = self.reader.clone().map(|reader| {
            here::subscribe(&reader, window, cx, |document, _, said, window, cx| {
                document.follow_reader(said, window, cx);
            })
        });
    }

    fn follow_reader(&mut self, said: &ReaderEvent, window: &mut Window, cx: &mut Context<Self>) {
        let here = window.window_handle().downcast::<Workspace>();
        match said {
            ReaderEvent::Tick { line, words } => self.tick(*line, words, window, cx),
            ReaderEvent::Drawn { over, text } => self.is_drawn_on(over, text, window, cx),
            ReaderEvent::Read { file, anchor } => {
                let (file, anchor) = (file.clone(), anchor.clone());
                cx.defer(move |cx| crate::host::read_at(&file, anchor, here, cx));
            }
            ReaderEvent::Open(file) => {
                let target = Target::File(file.clone());
                cx.defer(move |cx| crate::host::go_to(&target, here, cx));
            }
            ReaderEvent::Code { file, line, column } => {
                go_to_code(file.clone(), *line, *column, here, cx);
            }
            ReaderEvent::Run(command) => self.ask_to_run(command.clone(), window, cx),
            ReaderEvent::Tag(tag) => {
                let (tag, notes) = (tag.clone(), self.notes.clone());
                let id = window.window_handle().window_id();
                window.defer(cx, move |window, cx| {
                    if let Some(workspace) = window.root::<Workspace>().flatten() {
                        workspace.update(cx, |it, cx| {
                            let notes = overterm_notes_view::NOTES.id;
                            if it.shown_panel().is_none_or(|it| it.about().id != notes) {
                                it.show_panel(notes, window, cx);
                            }
                        });
                    }
                    notes.update(cx, |it, cx| it.show_tag(tag, id, cx));
                });
            }
        }
    }

    /// Its vaults and its file, where it is a note that is written.
    pub fn note(&self, cx: &App) -> Option<(Entity<Notes>, PathBuf)> {
        self.is_written_note(cx).then(|| (self.notes.clone(), self.file.clone()))
    }

    /// The checkout it is in, or its folder.
    fn root(&self) -> PathBuf {
        let home = self.launch.platform.folders().path(Folder::Home);
        checkout_of(self.file.parent().unwrap_or(&self.file), Some(home))
    }

    /// The lines that are selected, or the caret's, as a note names them. A selection that
    /// ends where a line begins hasn't that line.
    pub fn code_link(&self, cx: &App) -> Option<String> {
        let editor = self.editor.as_ref()?.read(cx);
        let (text, at) = (editor.text(), editor.selections(cx).into_iter().next()?);
        let line = |byte| text.slice(0..byte).to_string().matches('\n').count() + 1;
        let first = line(at.start.min(at.end));
        let last = if at.is_empty() { first } else { line(at.end.max(at.start) - 1).max(first) };
        overterm_notes_view::code_link(&self.file, &self.root(), first..=last)
    }

    /// What the notes are looked through for that name this file, and what it is done with.
    pub fn named_in_notes(&self, cx: &App) -> (Option<Inside>, String, Launch) {
        let root = self.root();
        let path = self.file.strip_prefix(&root).unwrap_or(&self.file);
        let path = path.to_string_lossy().replace('\\', "/");
        (self.notes.read(cx).inside(), path, self.launch.clone())
    }

    /// Puts a template of the note's vault in at the caret, in the text.
    pub fn insert_template(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        if !self.shows_text {
            self.show(true, window, cx);
        }
        let filled = self.notes.update(cx, |it, cx| it.filled(&self.file, path.to_owned(), cx));
        cx.spawn_in(window, async move |document, cx| {
            let filled = filled.await;
            here::update(&document, cx, |document, window, cx| {
                let Some(editor) = &document.editor else { return };
                editor.update(cx, |it, cx| match filled {
                    Ok(text) => it.insert(&text, window, cx),
                    Err(why) => it.say(why, cx),
                });
            });
        })
        .detach();
    }

    /// The command of the shell's block that the caret is in, in a note.
    pub fn block_at_caret(&self, cx: &App) -> Option<String> {
        let editor = self.editor.as_ref().filter(|_| self.is_written_note(cx))?.read(cx);
        let (text, caret) = (editor.text().to_string(), editor.selections(cx).first()?.end);
        let line = text.get(..caret)?.matches('\n').count();
        overterm_notes_view::command_around(&text, line)
    }

    /// Has the window ask about it and run it in a terminal.
    pub fn ask_to_run(&self, command: String, window: &mut Window, cx: &mut Context<Self>) {
        let (notes, file) = (self.notes.clone(), self.file.clone());
        window.defer(cx, move |window, cx| {
            if let Some(workspace) = window.root::<Workspace>().flatten() {
                let run = |_: &mut Workspace, cx: &mut Context<Workspace>| {
                    crate::noted::ask_to_run(&notes, &file, command, window, cx);
                };
                workspace.update(cx, run);
            }
        });
    }

    /// An edit of the text like any other: undone, and saved when the person
    /// saves it.
    fn tick(&mut self, line: usize, words: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.editor.clone() else { return };
        let mut text = editor.read(cx).text().to_string();
        match overterm_notes_view::tick(&text, line, words) {
            Some((range, mark)) => {
                text.replace_range(range, &mark);
                editor.update(cx, |editor, cx| editor.set_text(text, window, cx));
                self.tell_reader(cx);
            }
            None => {
                if let Some(reader) = &self.reader {
                    reader.update(cx, |reader, cx| reader.task_moved(Some(words), cx));
                }
            }
        }
    }

    /// Undo and Redo over a note that is read are its text's: a tick is an edit of that.
    fn take_back(&mut self, redo: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(editor) = &self.editor {
            editor.update(cx, |it, cx| it.take_back(redo, window, cx));
            self.tell_reader(cx);
        }
    }

    fn takes_back(&self, redo: bool, cx: &App) -> bool {
        let is_page = !self.shows_text && self.reader.is_some() && !self.is_drawing;
        is_page && self.editor.as_ref().is_some_and(|it| it.read(cx).takes_back(redo))
    }

    /// What was drawn is an edit of the text like any other, and saved by itself. Where it was
    /// drawn on another text than there is by now, both are kept: ours in the editor, the
    /// other's in the file until the person says.
    fn is_drawn_on(&mut self, over: &str, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let editor = self.editor.clone().filter(|it| !it.read(cx).is_reading());
        let Some(editor) = editor else { return };
        if editor.read(cx).is_read_only() {
            return self.tell_drawing(ONLY_READ, cx);
        }
        let is_over = *editor.read(cx).text() == *over;
        editor.update(cx, |editor, cx| editor.set_text(text, window, cx));
        if !is_over {
            self.is_held = true;
            self.tell_drawing(MEANWHILE, cx);
        }
        if self.is_held {
            self.keeping = None;
            return;
        }
        self.keeping = Some(cx.spawn_in(window, async move |document, cx| {
            cx.background_executor().timer(REST).await;
            let saves = here::update(&document, cx, |document, window, cx| {
                let editor = document.editor.clone().filter(|it| it.read(cx).is_unsaved())?;
                Some(editor.update(cx, |it, cx| it.save(window, cx)))
            });
            if let Some(Some(saved)) = saves
                && !saved.await
            {
                let _ = document.update(cx, |document, cx| {
                    document.is_held = true;
                    document.tell_drawing(NOT_SAVED, cx);
                });
            }
        }));
    }

    fn tell_drawing(&self, words: &'static str, cx: &mut Context<Self>) {
        if let Some(reader) = &self.reader {
            reader.update(cx, |reader, cx| reader.say(words, cx));
        }
    }

    /// The person saves it as it is on the canvas, the last line too.
    fn save_drawing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(reader) = &self.reader else { return };
        let told = reader.update(cx, |it, cx| it.flush(cx));
        self.keeping = Some(cx.spawn_in(window, async move |document, cx| {
            told.await;
            let saves = here::update(&document, cx, |document, window, cx| {
                let editor = document.editor.clone()?;
                Some(editor.update(cx, |it, cx| it.save(window, cx)))
            });
            if let Some(Some(saved)) = saves
                && !saved.await
            {
                let _ = document.update(cx, |it, cx| it.tell_drawing(NOT_SAVED, cx));
            }
        }));
    }

    /// Something is put into its text from elsewhere, as an edit like any other. False
    /// where there is no text to edit yet: it is the file's to be changed.
    pub fn change(
        &mut self,
        change: &dyn Fn(&str) -> String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(editor) = self.editor.clone().filter(|it| !it.read(cx).is_reading()) else {
            return false;
        };
        let before = editor.read(cx).text().to_string();
        let after = change(&before);
        if after != before {
            editor.update(cx, |editor, cx| editor.set_text(after, window, cx));
            self.tell_reader(cx);
        }
        true
    }

    /// Prints its reading view, brought first where the text is what is seen.
    pub fn print(&mut self, to: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_drawing {
            return self.tell_drawing(ON_PAPER, cx);
        }
        if !self.is_note {
            return;
        }
        if self.shows_text {
            self.show(false, window, cx);
        }
        if let Some(reader) = &self.reader {
            reader.update(cx, |reader, cx| reader.print(to, cx));
        }
    }

    /// A picture of the drawing it is, from its canvas, which is brought for it.
    pub fn picture(&mut self, to: Picture, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_drawing {
            return;
        }
        if self.shows_text {
            self.show(false, window, cx);
        }
        if let Some(reader) = &self.reader {
            reader.update(cx, |reader, cx| reader.picture(to, cx));
        }
    }

    /// Its text as it is now, and what is selected of it where that is what is seen. None
    /// where there is none, or not yet.
    pub fn written(&self, cx: &App) -> Option<Written> {
        let editor = self.editor.as_ref()?.read(cx);
        if editor.is_reading() {
            return None;
        }
        let text = editor.text();
        let mut selections = editor.selections(cx);
        selections.retain(|it| self.shows_text && !it.is_empty());
        let selected: Vec<_> =
            selections.into_iter().map(|it| text.slice(it).to_string()).collect();
        Some(Written { text: text.to_string(), selected: selected.join("\n") })
    }

    fn open_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let preferred = self.preferred.read(cx);
        let look = editor_look(&self.settings, &preferred.letters());
        let mut options = preferred.editor(&self.options, &self.memory);
        let begins = Begins::of(&self.file, &self.clusters);
        options.knower = begins.as_ref().map(|it| it.knower.clone());
        let editor = cx.new(|cx| {
            EditorPane::open(self.file.clone(), &self.launch.platform, options, look, window, cx)
        });
        // Of no window: it may go to another.
        cx.subscribe(&editor, |document, _, event, cx| {
            if matches!(event, EditorEvent::Unsaved(_)) {
                document.tell_unsaved(cx);
            }
            if matches!(event, EditorEvent::Unsaved(false)) {
                document.is_held = false;
            }
            if matches!(event, EditorEvent::Opened | EditorEvent::Changed) {
                document.tell_reader(cx);
            }
            if matches!(event, EditorEvent::Opened) {
                document.go_to_heading(cx);
            }
            cx.emit(event.clone());
        })
        .detach();
        self._opened =
            Some(here::subscribe(&editor, window, cx, |document, _, event, window, cx| {
                if matches!(event, EditorEvent::Opened) {
                    document.look_for_drawing(window, cx);
                }
            }));
        Terraforms::follow(&self.terraforms, &editor, cx);
        let theme = ChromeTheme::of_terminal(&self.settings);
        self.manifest = begins.map(|it| it.with(&editor, theme, cx));
        let (terraforms, terraform) = (&self.terraforms, &self.terraform);
        self.terraform_bar = Some(cx.new(|cx| Bar::new(&editor, terraforms, terraform, theme, cx)));
        let (processes, environment) = (&self.launch.processes, self.launch.platform.environment());
        self.conflicts =
            Some(cx.new(|cx| ConflictPanes::new(editor.clone(), processes, &environment, cx)));
        self.editor = Some(editor);
        self.tell_live(window, cx);
    }

    /// What a scenario reads of a file with conflicts left in it, or just resolved: the
    /// strip's words, its switch, each side's title and Accept while the sides show, and
    /// Mark Resolved while git holds the file unmerged (`conflicts…`).
    pub fn conflict_nodes(&self, cx: &App) -> Vec<Node> {
        let Some(panes) = self.conflicts.as_ref().map(|it| it.read(cx)) else { return Vec::new() };
        let left = panes.left();
        if left == 0 && !panes.offers_resolved() {
            return Vec::new();
        }
        let words = match (panes.said(), left) {
            (Some(said), _) => said.to_string(),
            (None, 0) => "no conflict left".to_owned(),
            (None, 1) => "1 conflict left".to_owned(),
            (None, many) => format!("{many} conflicts left"),
        };
        let mut node = Node::new("group").id("conflicts").text(&words);
        if left > 0 {
            let name = if panes.shows_sides() { "File Alone" } else { "Three Panes" };
            node = node.child(Node::new("button").id("conflicts.panes").text(name));
        }
        if let Some(sides) = panes.sides().filter(|_| panes.shows_sides()) {
            for (side, id) in [(Side::Ours, "ours"), (Side::Theirs, "theirs")] {
                let text = sides.side(side);
                let lines: Vec<&str> = text.lines.iter().map(|it| it.as_ref()).collect();
                let mut pane = Node::new("pane").id(&format!("conflicts.{id}")).text(&format!(
                    "{}\n{}",
                    text.title(side),
                    lines.join("\n")
                ));
                if panes.current().is_some() {
                    let accept = format!("conflicts.{id}.accept");
                    pane = pane.child(Node::new("button").id(&accept).text("Accept"));
                }
                node = node.child(pane);
            }
        }
        if panes.offers_resolved() {
            node = node.child(Node::new("button").id("conflicts.resolve").text("Mark Resolved"));
        }
        vec![node]
    }

    /// The panes over its editor that its conflicts are shown in.
    pub fn conflict_panes(&self) -> Option<Entity<ConflictPanes>> {
        self.conflicts.clone()
    }

    /// For a press on how it stands with the program beside the file's server.
    pub fn press(&self, cx: &App) -> Option<Pressed> {
        Some(self.terraforms.read(cx).press(self.editor.as_ref()?.read(cx)))
    }

    /// Its text was saved to another file, which is this one from now on, and
    /// may have another preview, or none. Whatever it is by its name, it is the
    /// text that is open.
    pub fn is_elsewhere(&mut self, file: &Path, window: &mut Window, cx: &mut Context<Self>) {
        self.file = file.to_owned();
        if let Some(editor) = &self.editor {
            editor.update(cx, |it, cx| it.set_note(None, cx));
        }
        if let Some(manifest) = &self.manifest {
            manifest.update(cx, |it, cx| it.is_elsewhere(file, cx));
        }
        let kind = kind_of(file, cx);
        self.looking = Some(cx.spawn_in(window, async move |document, cx| {
            let kind = kind.await.filter(|kind| kind.is_text);
            here::update(&document, cx, |document, window, cx| {
                (document.kind, document.preview, document.looking) = (kind, None, None);
                (document.reader, document.reads) = (None, None);
                document.is_note = document.notes.read(cx).is_note(&document.file, cx);
                document.is_drawing = false;
                document.look_for_drawing(window, cx);
                let is_text = kind.is_none() && !document.is_note;
                document.show(document.shows_text || is_text, window, cx);
                document.tell_live(window, cx);
            });
        }));
    }

    fn open_preview(&mut self, kind: Preview, window: &mut Window, cx: &mut Context<Self>) {
        let look = preview_look(&self.settings);
        let readers = readers(&self.launch.processes);
        let (file, platform) = (self.file.clone(), &self.launch.platform);
        self.preview =
            Some(cx.new(|cx| PreviewPane::open(file, kind, platform, readers, look, window, cx)));
    }

    fn switch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.has_both() {
            self.show(!self.shows_text, window, cx);
        }
    }

    fn shown(&self) -> Option<AnyElement> {
        match self.shows_text {
            true => Some(match &self.manifest {
                Some(it) => it.clone().into_any_element(),
                None => match &self.conflicts {
                    Some(it) => it.clone().into_any_element(),
                    None => self.editor.clone()?.into_any_element(),
                },
            }),
            false if self.preview.is_none() => Some(self.reader.clone()?.into_any_element()),
            false => Some(self.preview.clone()?.into_any_element()),
        }
    }
}

/// One of [`Document::conflict_nodes`] pressed by a scenario, on `panes`.
pub fn press_conflict(
    panes: Entity<ConflictPanes>,
    id: &str,
    window: &mut Window,
    cx: &mut App,
) -> Option<Result<(), String>> {
    let side = match id {
        "conflicts.panes" => None,
        "conflicts.ours.accept" => Some(Some(Side::Ours)),
        "conflicts.theirs.accept" => Some(Some(Side::Theirs)),
        "conflicts.resolve" => Some(None),
        _ => return None,
    };
    window.defer(cx, move |window, cx| {
        panes.update(cx, |it, cx| match side {
            None => it.toggle_sides(cx),
            Some(None) => it.mark_resolved(window, cx),
            Some(side) => it.accept(side, window, cx),
        });
    });
    Some(Ok(()))
}

/// To a place in a checkout's code that a note names, or to the file where it names none.
fn go_to_code(
    file: PathBuf,
    line: Option<usize>,
    column: Option<usize>,
    here: Option<WindowHandle<Workspace>>,
    cx: &mut App,
) {
    let target = match line {
        Some(line) => Target::Line { file, line, column: Some(column.unwrap_or(1)) },
        None => Target::File(file),
    };
    cx.defer(move |cx| crate::host::go_to(&target, here, cx));
}

fn kind_of(file: &Path, cx: &App) -> Task<Option<Preview>> {
    let file = file.to_owned();
    cx.background_executor().spawn(async move { Preview::of_file(&file) })
}

/// What reads files lies beside this program, wherever that is.
fn readers(processes: &Processes) -> Readers {
    let own = std::env::current_exe().unwrap_or_default();
    Readers::in_folder(own.parent().unwrap_or(&own), processes)
}

/// The terminal's colours, until the app has a look of its own.
fn colors(settings: &TerminalSettings) -> (gpui::Hsla, gpui::Hsla, [gpui::Hsla; 8]) {
    let color = |r, g, b| gpui::Hsla::from(gpui::rgb(u32::from_be_bytes([0, r, g, b])));
    let colors = &settings.colors;
    let (behind, text) = (colors.background, colors.foreground);
    let palette = std::array::from_fn(|index| {
        let one = colors.palette[index];
        color(one.r, one.g, one.b)
    });
    (color(behind.r, behind.g, behind.b), color(text.r, text.g, text.b), palette)
}

fn editor_look(settings: &TerminalSettings, letters: &Letters) -> overterm_editor::Look {
    let (background, text, palette) = colors(settings);
    let mut look = overterm_editor::Look::of_terminal(background, text, palette);
    if let Some(family) = &letters.family {
        look.font.family = family.clone();
    }
    (look.font_size, look.line_height) = (letters.size, letters.line_height);
    look
}

fn preview_look(settings: &TerminalSettings) -> overterm_preview::Look {
    let (background, text, palette) = colors(settings);
    overterm_preview::Look::of_terminal(background, text, palette)
}

/// The editor's colours by the names the reading view's page has for them.
fn reader_look(look: &overterm_editor::Look) -> ReaderLook {
    let syntax = |name| look.syntax.get(name).and_then(|it| it.color).unwrap_or(look.text);
    let shown = [
        ("bg", look.background),
        ("fg", look.text),
        ("muted", look.dim),
        ("accent", look.note),
        ("border", look.border),
        ("surface", look.raised),
        ("error", look.error),
        ("mark", look.caution.opacity(0.3)),
        ("kw", syntax("keyword")),
        ("str", syntax("string")),
        ("num", syntax("constant.numeric")),
        ("fn", syntax("function")),
        ("type", syntax("type")),
        ("comment", syntax("comment")),
        ("prop", syntax("variable.other.member")),
    ];
    ReaderLook { is_dark: look.background.l < 0.5, shown: shown.into_iter().collect() }
}

impl Focusable for Document {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match (self.shows_text, &self.editor, &self.preview) {
            (true, Some(editor), _) => editor.focus_handle(cx),
            (false, _, Some(preview)) => preview.focus_handle(cx),
            (false, _, None) if self.reader.is_some() => {
                self.reader.as_ref().map_or_else(|| self.focus.clone(), |it| it.focus_handle(cx))
            }
            _ => self.focus.clone(),
        }
    }
}

impl Render for Document {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shown = self.shown();
        let has_both = self.has_both();
        div()
            .key_context(CONTEXT)
            .when(shown.is_none(), |document| document.track_focus(&self.focus))
            .on_action(cx.listener(|document, _: &SwitchView, window, cx| {
                document.switch(window, cx);
            }))
            .when(self.takes_back(false, cx), |document| {
                document.on_action(cx.listener(|it, _: &Undo, window, cx| {
                    it.take_back(false, window, cx);
                }))
            })
            .when(self.takes_back(true, cx), |document| {
                document.on_action(cx.listener(|it, _: &Redo, window, cx| {
                    it.take_back(true, window, cx);
                }))
            })
            .when(self.is_drawing && !self.shows_text, |document| {
                document.on_action(cx.listener(|document, _: &Save, window, cx| {
                    document.save_drawing(window, cx);
                }))
            })
            .size_full()
            .flex()
            .flex_col()
            .when(has_both, |document| {
                let look = preview_look(&self.settings);
                let press = cx.listener(|document, text, window, cx| {
                    if document.shows_text != *text {
                        document.show(*text, window, cx);
                    }
                });
                let keys = chosen::keys(SWITCHES, &[SWITCH], cx);
                let words = keys.first().map(|it| words_of_both(it)).unwrap_or_default();
                document.child(switch(&look, self.shows_text, &words, press))
            })
            .child(div().flex_1().min_h_0().children(shown))
            .children(self.terraform_bar.clone().filter(|_| self.shows_text))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{TestAppContext, VisualTestContext};

    const DRAWING: &str = "<svg xmlns='http://www.w3.org/2000/svg' width='30' height='20'/>";

    fn open(file: PathBuf, cx: &mut TestAppContext) -> (Entity<Document>, &mut VisualTestContext) {
        // Reading a file is a thread's, which a test's clock doesn't know.
        cx.executor().allow_parking();
        cx.update(|cx| {
            overterm_editor::init(cx);
            overterm_preview::bind_keys(cx);
            overterm_notes_view::bind_keys(cx);
            bind_keys(cx);
        });
        let window = cx.add_window(|window, cx| {
            let editing = Editing::isolated(cx);
            Document::open(file, &editing, window, cx)
        });
        let document = window.root(cx).unwrap();
        let cx = VisualTestContext::from_window(window.into(), cx).into_mut();
        cx.update(|window, cx| window.focus(&document.focus_handle(cx), cx));
        cx.run_until_parked();
        (document, cx)
    }

    fn is_shown(document: &Entity<Document>, cx: &mut VisualTestContext) -> (bool, bool, bool) {
        document.read_with(cx, |document, _| {
            (document.shows_text, document.editor.is_some(), document.preview.is_some())
        })
    }

    #[gpui::test]
    fn text_opens_in_the_editor_and_a_picture_does_not(cx: &mut TestAppContext) {
        let folder = tempfile::tempdir().unwrap();
        let text = folder.path().join("a.rs");
        std::fs::write(&text, "one\n").unwrap();
        let (document, inside) = open(text, cx);
        assert_eq!(is_shown(&document, inside), (true, true, false));
        // There is nothing else to see of it.
        inside.simulate_keystrokes(SWITCH);
        assert_eq!(is_shown(&document, inside), (true, true, false));

        let picture = folder.path().join("a.png");
        std::fs::write(&picture, b"\x89PNG\r\n\x1a\n\0\0").unwrap();
        let (document, inside) = open(picture, cx);
        assert_eq!(is_shown(&document, inside), (false, false, true));
        inside.simulate_keystrokes(SWITCH);
        assert_eq!(is_shown(&document, inside), (false, false, true));
    }

    #[gpui::test]
    fn a_drawing_is_its_text_and_its_picture_in_turns(cx: &mut TestAppContext) {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("a.svg");
        std::fs::write(&file, DRAWING).unwrap();
        let (document, cx) = open(file.clone(), cx);
        assert_eq!(is_shown(&document, cx), (true, true, false));
        cx.simulate_input("x");
        cx.simulate_keystrokes(SWITCH);
        assert_eq!(is_shown(&document, cx), (false, true, true));
        let editor = document.read_with(cx, |document, _| document.editor.clone().unwrap());
        assert!(editor.read_with(cx, |editor, _| editor.is_unsaved()));
        // The keyboard went with it: a letter is no text there.
        cx.simulate_input("y");
        cx.simulate_keystrokes(SWITCH);
        assert_eq!(is_shown(&document, cx), (true, true, true));
        cx.simulate_input("z");
        let save = if cfg!(target_os = "macos") { "cmd-s" } else { "ctrl-s" };
        cx.simulate_keystrokes(save);
        cx.run_until_parked();
        let written = std::fs::read_to_string(&file).unwrap();
        assert_eq!(written, format!("xz{DRAWING}"));
    }

    /// A note is its text and its reading view in turns; a file of no vault is
    /// its text alone. A task ticked while it is read is an edit of the text.
    #[gpui::test]
    fn a_note_is_read_and_a_task_in_it_is_ticked(cx: &mut TestAppContext) {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("a.md");
        std::fs::write(&file, "# A\n\n- [ ] one\n").unwrap();
        let (document, cx) = open(file.clone(), cx);
        let is_read = |cx: &mut VisualTestContext| {
            document.read_with(cx, |it, _| (it.shows_text, it.reader.is_some()))
        };
        cx.simulate_keystrokes(SWITCH);
        assert_eq!(is_read(cx), (true, false));

        // Its folder becomes the vault while it is open.
        let notes = document.read_with(cx, |it, _| it.notes.clone());
        let vault = folder.path().to_string_lossy().into_owned();
        let wishes = overterm_notes_view::Wishes { is_on: true, vault, ..Default::default() };
        notes.update(cx, |it, cx| it.set(wishes, cx));
        cx.run_until_parked();
        cx.simulate_keystrokes(SWITCH);
        assert_eq!(is_read(cx), (false, true));
        // The keyboard went with it: a letter is no text there.
        cx.simulate_input("y");

        let tick = |line, words: &str, cx: &mut VisualTestContext| {
            let said = ReaderEvent::Tick { line, words: words.into() };
            document.update_in(cx, |it, window, cx| it.follow_reader(&said, window, cx));
            let editor = document.read_with(cx, |it, _| it.editor.clone().unwrap());
            editor.read_with(cx, |it, _| (it.text().to_string(), it.is_unsaved()))
        };
        assert_eq!(tick(2, "one", cx), ("# A\n\n- [x] one\n".to_owned(), true));
        assert_eq!(tick(2, "gone", cx).0, "# A\n\n- [x] one\n");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "# A\n\n- [ ] one\n");
        // It is taken back where it was ticked, and again in the text.
        let editor = document.read_with(cx, |it, _| it.editor.clone().unwrap());
        let is_ticked = |cx: &mut VisualTestContext| {
            editor.read_with(cx, |it, _| (it.text().to_string().contains("[x]"), it.is_unsaved()))
        };
        let [undo, redo] = match cfg!(target_os = "macos") {
            true => ["cmd-z", "cmd-shift-z"],
            false => ["ctrl-z", "ctrl-y"],
        };
        cx.run_until_parked();
        cx.simulate_keystrokes(undo);
        assert_eq!((is_ticked(cx), is_read(cx)), ((false, false), (false, true)));
        cx.simulate_keystrokes(redo);
        assert_eq!((is_ticked(cx), is_read(cx)), ((true, true), (false, true)));
        cx.simulate_keystrokes(SWITCH);
        cx.simulate_keystrokes(undo);
        assert_eq!(is_ticked(cx), (false, false));

        // A link in another note's reading view: read, not written.
        document.update_in(cx, |it, window, cx| it.read_at(Some("A".into()), window, cx));
        assert_eq!(is_read(cx), (false, true));
        // No vault any more: the text again.
        notes.update(cx, |it, cx| it.set(overterm_notes_view::Wishes::default(), cx));
        cx.run_until_parked();
        assert_eq!(is_read(cx), (true, false));
    }

    /// A drawing in a vault, and what is drawn on it as its page would tell it.
    struct Drawn<'a> {
        file: PathBuf,
        document: Entity<Document>,
        cx: &'a mut VisualTestContext,
        _folder: tempfile::TempDir,
    }

    impl<'a> Drawn<'a> {
        fn new(name: &str, text: &str, cx: &'a mut TestAppContext) -> Self {
            let folder = tempfile::tempdir().unwrap();
            let file = folder.path().join(name);
            std::fs::write(&file, text).unwrap();
            let (document, cx) = open(file.clone(), cx);
            let notes = document.read_with(cx, |it, _| it.notes.clone());
            let vault = folder.path().to_string_lossy().into_owned();
            let wishes = overterm_notes_view::Wishes { is_on: true, vault, ..Default::default() };
            notes.update(cx, |it, cx| it.set(wishes, cx));
            cx.run_until_parked();
            Self { file, document, cx, _folder: folder }
        }

        fn editor(&self) -> Entity<EditorPane> {
            self.document.read_with(self.cx, |it, _| it.editor.clone().unwrap())
        }

        fn draw(&mut self, over: &str, text: &str) {
            let said = ReaderEvent::Drawn { over: over.into(), text: text.into() };
            self.document.update_in(self.cx, |it, window, cx| it.follow_reader(&said, window, cx));
        }

        fn rest(&mut self) {
            self.cx.executor().advance_clock(REST);
            self.cx.run_until_parked();
        }

        fn text(&self) -> (String, bool) {
            self.editor().read_with(self.cx, |it, _| (it.text().to_string(), it.is_unsaved()))
        }

        fn on_disk(&self) -> String {
            std::fs::read_to_string(&self.file).unwrap()
        }
    }

    fn a_scene(words: &str) -> String {
        format!("{{\"elements\": [], \"mine\": \"{words}\"}}")
    }

    /// Saved by itself, once nothing more is drawn for a while; and undone like any edit.
    #[gpui::test]
    fn what_is_drawn_is_saved(cx: &mut TestAppContext) {
        let [one, two, three] = ["one", "two", "three"].map(a_scene);
        let mut it = Drawn::new("a.excalidraw", &one, cx);
        it.document.update_in(it.cx, |it, window, cx| it.show(false, window, cx));
        assert!(it.document.read_with(it.cx, |it, _| it.is_drawing && !it.shows_text));
        it.draw(&one, &two);
        assert_eq!((it.text(), it.on_disk()), ((two.clone(), true), one.clone()));
        it.draw(&two, &three);
        it.rest();
        assert_eq!((it.text(), it.on_disk()), ((three.clone(), false), three));
        let undo = overterm_field::edit::Undo;
        it.document.update_in(it.cx, |it, window, cx| it.show(true, window, cx));
        it.cx.dispatch_action(undo);
        assert_eq!(it.text().0, two);
    }

    /// Another program's text and ours are both there, until the person says which.
    #[gpui::test]
    fn nothing_is_drawn_over_anothers(cx: &mut TestAppContext) {
        let [one, ours, theirs, more] = ["one", "ours", "theirs", "more"].map(a_scene);
        let mut it = Drawn::new("a.excalidraw", &one, cx);
        it.document.update_in(it.cx, |it, window, cx| it.show(false, window, cx));
        // It was seen already: the text is theirs, and what comes was drawn on the old one.
        let editor = it.editor();
        editor.update_in(it.cx, |it, window, cx| it.set_text(&*theirs, window, cx));
        let saved = editor.update_in(it.cx, |it, window, cx| it.save(window, cx));
        it.cx.run_until_parked();
        drop(saved);
        assert_eq!(it.on_disk(), theirs);
        it.draw(&one, &ours);
        it.rest();
        assert_eq!((it.text(), it.on_disk()), ((ours.clone(), true), theirs.clone()));
        // Nor with what is drawn next.
        it.draw(&ours, &more);
        it.rest();
        assert_eq!(it.on_disk(), theirs);
        // Save says ours; from then on it is saved by itself again.
        it.document.update_in(it.cx, |it, window, cx| it.save_drawing(window, cx));
        it.cx.run_until_parked();
        assert_eq!((it.text(), it.on_disk()), ((more.clone(), false), more.clone()));
        it.draw(&more, &ours);
        it.rest();
        assert_eq!(it.on_disk(), ours);

        // It wasn't seen yet: the file is looked at before it is written.
        std::fs::write(&it.file, &theirs).unwrap();
        it.draw(&ours, &more);
        it.rest();
        assert_eq!((it.text(), it.on_disk()), ((more, true), theirs));
        assert!(it.document.read_with(it.cx, |it, _| it.is_held));
    }

    /// By the plugin's property, whatever it is called; the text is shown where nothing draws.
    #[gpui::test]
    fn a_note_that_is_a_drawing_is_shown_as_one(cx: &mut TestAppContext) {
        let text = "---\nexcalidraw-plugin: parsed\n---\n\n# Excalidraw Data\n\n## Text Elements\n%%\n## Drawing\n```json\n{\"elements\": []}\n```\n%%";
        let it = Drawn::new("Board.md", text, cx);
        let is = it
            .document
            .read_with(it.cx, |it, cx| (it.is_drawing, it.shows_text, it.draws_live(cx)));
        assert_eq!(is, (true, !overterm_notes_view::can_draw(), false));
        assert_eq!((it.text(), it.on_disk()), ((text.to_owned(), false), text.to_owned()));
    }

    #[gpui::test]
    fn a_table_is_of_the_text_as_it_is_by_now(cx: &mut TestAppContext) {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("a.csv");
        std::fs::write(&file, "a,b\n1,2\n").unwrap();
        let (document, cx) = open(file.clone(), cx);
        assert_eq!(is_shown(&document, cx), (false, false, true));
        let has_rows = |cx: &mut VisualTestContext, rows: u64| {
            for _ in 0..2000 {
                let preview = document.read_with(cx, |document, _| document.preview.clone());
                if preview.unwrap().read_with(cx, |preview, cx| preview.rows(cx)) == Some(rows) {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
                cx.executor().advance_clock(std::time::Duration::from_millis(50));
                cx.run_until_parked();
            }
            panic!("never {rows} rows");
        };
        has_rows(cx, 1);
        cx.simulate_keystrokes(SWITCH);
        assert_eq!(is_shown(&document, cx), (true, true, true));
        // Above the names, so that those are a row now.
        cx.simulate_input("c,d");
        cx.simulate_keystrokes("enter");
        cx.simulate_keystrokes(SWITCH);
        has_rows(cx, 2);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "a,b\n1,2\n");
        cx.simulate_keystrokes(SWITCH);
        let undo = if cfg!(target_os = "macos") { "cmd-z" } else { "ctrl-z" };
        for _ in 0..8 {
            cx.simulate_keystrokes(undo);
        }
        cx.simulate_keystrokes(SWITCH);
        has_rows(cx, 1);
    }
}
