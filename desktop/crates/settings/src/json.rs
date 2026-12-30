//! The JSON view: a section's file as text in the app's editor, checked as it
//! is typed, saved with ⌘S or Save (Swift's `SettingsJSONView` and the
//! page model's draft). settings.json for every section but Keyboard
//! Shortcuts, whose file is keybindings.json.
//!
//! - **The draft follows its file until it is edited** (`draft::reconcile`);
//!   edited, a change to the file under it is said, and Save waits for Reload
//!   or Keep Mine.
//! - **Saved with problems, the good parts apply** and the rest is said, as
//!   VS Code does: the store reads it as any change. A security setting is
//!   the person's own only where the text changes it.
//! - **Edits are never lost unasked**: another file, or the controls, asks
//!   Save / Discard / Cancel first; the page put away keeps the draft.

use gpui::{App, Context, Div, Entity, FontWeight, Subscription, Window, div, prelude::*, px};
use overterm_editor::{EditorEvent, EditorPane, Look, Options};
use overterm_settings::draft::{self, Reconciled};
use overterm_settings::read;
use overterm_settings::schema::Section;

use crate::File;
use crate::page::SettingsPage;

/// The page's two views of a section.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Controls,
    Json,
}

/// What waits for the question about unsaved edits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum After {
    /// Another section, whose file is the other one.
    Go(Section),
    /// The controls.
    Controls,
}

/// The question's answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Answer {
    Save,
    Discard,
    Cancel,
}

/// The file's text being typed into.
pub(crate) struct Draft {
    pub file: File,
    /// The file's text it began from.
    pub base: String,
    /// The file changed under an edited draft.
    pub conflict: bool,
    pub editor: Entity<EditorPane>,
    /// Each change of its text redraws the page: Save, Revert, the dot.
    _hears: Subscription,
}

/// A section's file.
pub(crate) fn file_of(section: Section) -> File {
    match section {
        Section::Shortcuts => File::Keys,
        _ => File::Settings,
    }
}

pub(crate) fn file_name(file: File) -> &'static str {
    match file {
        File::Settings => "settings.json",
        File::Keys => "keybindings.json",
    }
}

/// Where `"key"` stands in a settings file's text: what is selected for it.
pub(crate) fn place_of(text: &str, key: &str) -> Option<std::ops::Range<usize>> {
    let quoted = format!("\"{key}\"");
    let at = text.find(&quoted)?;
    Some(at..at + quoted.len())
}

/// Why the text as typed doesn't parse, before it is saved.
pub(crate) fn typing_error(file: File, text: &str) -> Option<String> {
    match file {
        File::Settings => read::object(text).err().map(|it| it.to_string()),
        File::Keys => read::array(text).err().map(|it| it.to_string()),
    }
}

impl Draft {
    pub(crate) fn text(&self, cx: &App) -> String {
        self.editor.read(cx).text().to_string()
    }

    /// Typed into since it began, or since it was saved.
    pub(crate) fn is_edited(&self, cx: &App) -> bool {
        self.text(cx) != self.base
    }
}

impl SettingsPage {
    /// The JSON view, its draft made as it is first drawn.
    pub fn show_json(&mut self, cx: &mut Context<Self>) {
        self.mode = Mode::Json;
        self.open_choice = None;
        cx.notify();
    }

    /// The controls, once edits in the JSON view are saved or dropped.
    pub fn show_controls(&mut self, cx: &mut Context<Self>) {
        if self.mode == Mode::Controls {
            return;
        }
        if self.draft.as_ref().is_some_and(|it| it.is_edited(cx)) {
            self.asking = Some(After::Controls);
            return cx.notify();
        }
        self.draft = None;
        self.mode = Mode::Controls;
        cx.notify();
    }

    /// Whether going to `section` waits for the question first: the JSON view
    /// has edits of the other file.
    pub(crate) fn holds_going(&mut self, section: Section, cx: &mut Context<Self>) -> bool {
        let Some(draft) = &self.draft else { return false };
        if self.mode != Mode::Json || draft.file == file_of(section) {
            return false;
        }
        if draft.is_edited(cx) {
            self.asking = Some(After::Go(section));
            cx.notify();
            return true;
        }
        self.draft = None;
        false
    }

    /// "Edit in settings.json": the JSON view, at the setting.
    pub(crate) fn edit_in_json(&mut self, key: &'static str, cx: &mut Context<Self>) {
        self.wants_key = Some(key);
        self.show_json(cx);
        self.select_wanted(cx);
    }

    fn select_wanted(&mut self, cx: &mut Context<Self>) {
        let Some(draft) = self.draft.as_ref().filter(|it| it.file == File::Settings) else {
            return;
        };
        let Some(key) = self.wants_key.take() else { return };
        if let Some(place) = place_of(&draft.text(cx), key) {
            draft.editor.update(cx, |it, cx| it.select(&[place], cx));
        }
    }

    /// Before the page is drawn: the draft of the file shown made, and brought
    /// up to the file when that changed.
    pub(crate) fn prepare_json(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let showing = self.mode == Mode::Json && self.section != Section::About;
        if !showing || self.searching(cx) {
            return;
        }
        let file = file_of(self.section);
        if self.draft.as_ref().is_none_or(|it| it.file != file) {
            self.draft = Some(self.new_draft(file, window, cx));
            self.select_wanted(cx);
            return;
        }
        if std::mem::take(&mut self.file_changed) {
            self.follow_file(window, cx);
        }
    }

    fn new_draft(&mut self, file: File, window: &mut Window, cx: &mut Context<Self>) -> Draft {
        let text = self.hands.text(file, cx);
        let options = Options {
            name: format!("{} in Settings", file_name(file)).into(),
            language: overterm_syntax::Language::named("json"),
            line_numbers: true,
            ..Options::default()
        };
        let base = text.clone();
        let editor = cx.new(|cx| EditorPane::with_text(text, options, Look::default(), window, cx));
        let hears = cx.subscribe(&editor, |_, _, event, cx| {
            if *event == EditorEvent::Changed {
                cx.notify();
            }
        });
        Draft { file, base, conflict: false, editor, _hears: hears }
    }

    /// The file as it is now: an untouched draft follows it, an edited one asks.
    fn follow_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(draft) = &mut self.draft else { return };
        let saved = self.hands.text(draft.file, cx);
        let text = draft.editor.read(cx).text().to_string();
        let Reconciled { draft: now, base, conflict } =
            draft::reconcile(Some(&text), Some(&draft.base), &saved);
        if now != text {
            draft.editor.update(cx, |it, cx| it.set_text(now, window, cx));
        }
        (draft.base, draft.conflict) = (base, conflict);
        cx.notify();
    }

    /// Revert, and Reload: the file's text taken, what was typed gone.
    pub(crate) fn revert_json(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(draft) = &mut self.draft else { return };
        let saved = self.hands.text(draft.file, cx);
        draft.editor.update(cx, |it, cx| it.set_text(saved.clone(), window, cx));
        (draft.base, draft.conflict) = (saved, false);
        self.json_said = None;
        cx.notify();
    }

    /// Keep Mine: what was typed stays; Save writes it over the change.
    pub(crate) fn keep_mine(&mut self, cx: &mut Context<Self>) {
        let Some(draft) = &mut self.draft else { return };
        draft.base = self.hands.text(draft.file, cx);
        draft.conflict = false;
        cx.notify();
    }

    /// Save: the draft written to its file, refused while the file changed
    /// under it and nobody chose yet. What is written is the base then.
    pub(crate) fn save_json(&mut self, then: Option<After>, cx: &mut Context<Self>) {
        let Some(draft) = &self.draft else { return };
        if draft.conflict {
            return;
        }
        let (file, text) = (draft.file, draft.text(cx));
        let saving = self.hands.save(file, text.clone(), cx);
        self.json_said = None;
        cx.spawn(async move |this, cx| {
            let written = saving.await;
            let _ = this.update(cx, |this, cx| {
                if !written {
                    let said =
                        format!("{} couldn't be written; your text is kept.", file_name(file));
                    this.json_said = Some(said);
                    return cx.notify();
                }
                if let Some(draft) = this.draft.as_mut().filter(|it| it.file == file) {
                    draft.base = text;
                    draft.conflict = false;
                }
                if let Some(then) = then {
                    this.carry_out(then, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The answer to the question about unsaved edits.
    pub(crate) fn answer_draft(&mut self, answer: Answer, cx: &mut Context<Self>) {
        let Some(after) = self.asking.take() else { return };
        match answer {
            Answer::Cancel => {}
            Answer::Discard => {
                self.draft = None;
                self.carry_out(after, cx);
            }
            Answer::Save => {
                // Asked knowing of the change: Save writes over it.
                if let Some(draft) = &mut self.draft {
                    draft.conflict = false;
                }
                self.save_json(Some(after), cx);
            }
        }
        cx.notify();
    }

    fn carry_out(&mut self, after: After, cx: &mut Context<Self>) {
        match after {
            After::Go(section) => {
                self.draft = None;
                self.go(section, cx);
            }
            After::Controls => {
                self.draft = None;
                self.mode = Mode::Controls;
            }
        }
        cx.notify();
    }

    /// The JSON view's file was saved, edited elsewhere, or anything else
    /// changed: looked at before the next drawing.
    pub(crate) fn file_may_have_changed(&mut self) {
        self.file_changed = true;
    }

    // Drawing.

    /// UI and JSON, over the section.
    pub(crate) fn modes(&self, cx: &Context<Self>) -> Div {
        let theme = self.theme;
        let edited = self.draft.as_ref().is_some_and(|it| it.is_edited(cx));
        let tab = |id: &'static str, words: &'static str, mode: Mode| {
            let is_it = self.mode == mode;
            self.button(id, words)
                .role(gpui::accesskit::Role::Tab)
                .aria_selected(is_it)
                .when(is_it, |it| it.bg(theme.row_selected))
                .on_click(cx.listener(move |this, _, _, cx| match mode {
                    Mode::Controls => this.show_controls(cx),
                    Mode::Json => this.show_json(cx),
                }))
        };
        let dot = edited.then(|| self.small("● unsaved"));
        div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .pt(px(12.0))
            .child(tab("mode ui", "UI", Mode::Controls))
            .child(tab("mode json", "JSON", Mode::Json))
            .children(dot)
            .child(div().flex_1())
            .children(self.section_reset_button(cx))
    }

    pub(crate) fn json_view(&self, cx: &Context<Self>) -> Div {
        let theme = self.theme;
        let Some(draft) = &self.draft else { return div() };
        let file = draft.file;
        let path = self.hands.file(file, cx);
        let saved = self.hands.text(file, cx);
        let text = draft.text(cx);
        let unchanged = text == saved;
        let revert = self
            .button("json revert", "Revert")
            .when(unchanged, |it| it.opacity(0.5))
            .when(!unchanged, |it| {
                it.on_click(cx.listener(|this, _, window, cx| this.revert_json(window, cx)))
            });
        let can_save = !unchanged && !draft.conflict;
        let save = self
            .button("json save", "Save")
            .when(!can_save, |it| it.opacity(0.5))
            .when(can_save, |it| {
                it.on_click(cx.listener(|this, _, _, cx| this.save_json(None, cx)))
            });
        let top = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .py(px(8.0))
            .child(
                div().flex_1().min_w_0().truncate().child(self.small(path.display().to_string())),
            )
            .child(revert)
            .child(save);
        let name = file_name(file);
        let conflict = draft.conflict.then(|| {
            div()
                .id("json changed")
                .flex()
                .items_center()
                .gap(px(8.0))
                .pb(px(6.0))
                .child(
                    div()
                        .flex_1()
                        .text_color(theme.orange_text)
                        .child(format!("⚠ {name} changed since you began typing.")),
                )
                .child(
                    self.button("json reload", "Reload")
                        .on_click(cx.listener(|this, _, window, cx| this.revert_json(window, cx))),
                )
                .child(
                    self.button("json keep mine", "Keep Mine")
                        .on_click(cx.listener(|this, _, _, cx| this.keep_mine(cx))),
                )
        });
        let question = self.asking.map(|_| {
            let (message, detail) = draft::question(name, draft.conflict);
            let answer = |words: &'static str, answer: Answer| {
                self.button(gpui::ElementId::Name(format!("draft {words}").into()), words)
                    .on_click(cx.listener(move |this, _, _, cx| this.answer_draft(answer, cx)))
            };
            div()
                .id("json question")
                .flex()
                .flex_col()
                .gap(px(4.0))
                .p(px(10.0))
                .mb(px(8.0))
                .rounded(px(6.0))
                .border_1()
                .border_color(theme.orange_text)
                .child(div().font_weight(FontWeight::SEMIBOLD).child(message))
                .child(self.small(detail))
                .child(
                    div()
                        .flex()
                        .gap(px(8.0))
                        .child(answer("Save", Answer::Save))
                        .child(answer("Discard", Answer::Discard))
                        .child(answer("Cancel", Answer::Cancel)),
                )
        });
        let error = typing_error(file, &text);
        let problems: Vec<String> = match (&error, file) {
            (Some(_), _) | (None, File::Settings) => Vec::new(),
            (None, File::Keys) => crate::shortcuts::bindings(Some(text)).problems().to_vec(),
        };
        let said = error
            .map(|it| div().text_color(theme.orange_text).child(format!("✕ {it}")))
            .into_iter()
            .chain(problems.into_iter().map(|it| div().text_color(theme.orange_text).child(it)))
            .chain(self.json_said.clone().map(|it| div().text_color(theme.orange_text).child(it)));
        let note = match file {
            File::Keys => {
                "Command ids are in the UI view, under each name. Comments (//) are fine."
            }
            File::Settings => {
                "Only what differs from the defaults is here. Comments (//) are fine."
            }
        };
        let editor = div()
            .id("json editor")
            .h(px(460.0))
            .rounded(px(8.0))
            .overflow_hidden()
            .border_1()
            .border_color(theme.border)
            .on_action(cx.listener(|this, _: &overterm_field::edit::Save, _, cx| {
                this.save_json(None, cx);
            }))
            .child(draft.editor.clone());
        div()
            .flex()
            .flex_col()
            .children(question)
            .child(top)
            .children(conflict)
            .child(editor)
            .child(
                div().flex().flex_col().gap(px(3.0)).pt(px(6.0)).text_size(px(11.0)).children(said),
            )
            .child(self.small(note))
    }
}
