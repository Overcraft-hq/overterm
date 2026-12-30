//! Settings ▸ Themes: what the person does with themes of their own (Swift's
//! `ThemeEditorView` and the gallery's Import…, Edit… and Delete…). A theme
//! is a file in their folder, the one Ghostty reads: imported from iTerm2 or
//! VS Code, made from another with Duplicate and Edit…, one of theirs edited
//! in place — every line it had kept but the colours changed — or put in the
//! Trash, asked first.
//!
//! The editor's wells are each a colour typed as `#rrggbb`: the preview
//! follows every one taken.

use std::collections::BTreeMap;
use std::path::PathBuf;

use gpui::accesskit::Role;
use gpui::{
    Context, Div, Entity, Focusable as _, FontWeight, PathPromptOptions, SharedString, Stateful,
    Window, div, prelude::*, px,
};
use overterm_field::{Field, FieldEvent, here};
use overterm_themes::catalog::{Entry, Showing, Source};
use overterm_themes::color::ThemeColor;
use overterm_themes::gallery::{edited, editor_start};
use overterm_themes::{file, yours};

use crate::page::{SettingsPage, named};
use crate::picker::Target;

/// Each well: its key in the theme's file, and its words.
pub(crate) const WELLS: [(&str, &str); 4] = [
    ("background", "Background"),
    ("foreground", "Text"),
    ("cursor-color", "Cursor"),
    ("selection-background", "Selection"),
];

pub(crate) const ANSI: [&str; 8] =
    ["Black", "Red", "Green", "Yellow", "Blue", "Magenta", "Cyan", "White"];

/// A theme open in the editor.
pub(crate) struct ThemeEdit {
    pub entry: Entry,
    /// Saving makes a new theme; else it rewrites this one's file.
    pub duplicate: bool,
    pub name: Entity<Field>,
    pub colours: BTreeMap<String, ThemeColor>,
    /// The well whose colour is being typed, and its line.
    pub typing: Option<(String, Entity<Field>)>,
    pub error: Option<String>,
}

/// What the gallery asks or says of the person's own themes.
#[derive(Default)]
pub(crate) struct Yours {
    pub editing: Option<ThemeEdit>,
    /// The card whose verbs are listed.
    pub menu: Option<String>,
    /// The theme whose Delete waits for its answer.
    pub deleting: Option<Entry>,
    /// What an import, a save or a delete said went wrong.
    pub problem: Option<String>,
}

impl SettingsPage {
    fn reread_themes(&mut self, cx: &mut Context<Self>) {
        self.gallery.entries = None;
        self.read_themes(cx);
    }

    /// Duplicate and Edit… of any theme, or Edit… of one of the person's.
    pub(crate) fn edit_theme(
        &mut self,
        entry: Entry,
        duplicate: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let duplicate = duplicate || entry.source != Source::User;
        let (name, colours) = editor_start(&entry.theme, duplicate);
        let field = cx.new(|cx| Field::new("Name", cx));
        let colors = self.colors();
        field.update(cx, |it, cx| {
            it.colors = colors;
            it.set_text(&name, cx);
        });
        here::subscribe(&field, window, cx, |_, _, event, _, cx| {
            if matches!(event, FieldEvent::Changed) {
                cx.notify();
            }
        })
        .detach();
        let edit = ThemeEdit { entry, duplicate, name: field, colours, typing: None, error: None };
        self.yours.editing = Some(edit);
        self.yours.menu = None;
        cx.notify();
    }

    /// A well pressed: its colour typed.
    pub(crate) fn type_colour(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let colors = self.colors();
        let Some(edit) = &mut self.yours.editing else { return };
        let now = edit.colours.get(key).map(ThemeColor::hex).unwrap_or_default();
        let field = cx.new(|cx| Field::new("#rrggbb", cx));
        field.update(cx, |it, cx| {
            it.colors = colors;
            it.set_text(&now, cx);
            it.select_all(cx);
        });
        here::subscribe(&field, window, cx, |this, field, event, window, cx| match event {
            FieldEvent::Entered(_) => {
                let text = field.read(cx).text().to_owned();
                this.take_colour(&text, window, cx);
            }
            FieldEvent::Escaped => {
                if let Some(edit) = &mut this.yours.editing {
                    edit.typing = None;
                }
                this.picking = None;
                cx.notify();
            }
            _ => {}
        })
        .detach();
        window.focus(&field.focus_handle(cx), cx);
        let colour = edit.colours.get(key).copied();
        edit.typing = Some((key.to_owned(), field));
        edit.error = None;
        // Beside the line, its picker.
        let target = Target::Well(key.to_owned());
        if self.picking.as_ref().is_none_or(|it| it.target != target) {
            self.open_picker(target, colour, cx);
        }
        cx.notify();
    }

    /// The colour typed for the well, or why it isn't one.
    pub(crate) fn take_colour(&mut self, text: &str, _: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = &mut self.yours.editing else { return };
        let Some((key, _)) = &edit.typing else { return };
        match ThemeColor::parse(text.trim()) {
            Some(colour) => {
                edit.colours.insert(key.clone(), colour);
                edit.typing = None;
                edit.error = None;
                self.picking = None;
            }
            None => edit.error = Some(format!("“{}” isn't a colour: #rrggbb", text.trim())),
        }
        cx.notify();
    }

    pub(crate) fn cancel_theme_edit(&mut self, cx: &mut Context<Self>) {
        self.yours.editing = None;
        self.picking = None;
        cx.notify();
    }

    /// Save: a copy written under a free name, or the person's file rewritten
    /// in place — only the colours' lines changed. The theme saved is used.
    pub(crate) fn save_theme(&mut self, cx: &mut Context<Self>) {
        let folder = self.hands.themes_folder(cx);
        let Some(edit) = &mut self.yours.editing else { return };
        let Some(folder) = folder else {
            edit.error = Some("No themes folder to write to.".into());
            return cx.notify();
        };
        let name = edit.name.read(cx).text().trim().to_owned();
        if edit.duplicate && name.is_empty() {
            edit.error = Some("A theme needs a name.".into());
            return cx.notify();
        }
        let (entry, duplicate, colours) =
            (edit.entry.clone(), edit.duplicate, edit.colours.clone());
        let writing = cx.background_spawn(async move {
            let text = file::set(&colours, &yours::original(&entry));
            if duplicate {
                yours::save_new(&folder, &name, &text)
            } else {
                let path = entry.path.clone().unwrap_or_default();
                yours::rewrite(&folder, &path, &text).map(|()| entry.theme.name.clone())
            }
        });
        cx.spawn(async move |this, cx| {
            let written = writing.await;
            let _ = this.update(cx, |this, cx| {
                match written {
                    Ok(saved) => {
                        this.yours.editing = None;
                        this.picking = None;
                        this.reread_themes(cx);
                        this.pick_theme(&saved, cx);
                    }
                    Err(error) => {
                        if let Some(edit) = &mut this.yours.editing {
                            edit.error = Some(format!("It couldn't be saved: {error}"));
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Import…: iTerm2's `.itermcolors` or VS Code themes, chosen.
    pub(crate) fn choose_import(&mut self, cx: &mut Context<Self>) {
        let options = PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Import".into()),
        };
        let asks = cx.prompt_for_paths(options);
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(chosen))) = asks.await else { return };
            let _ = this.update(cx, |this, cx| this.import_themes(chosen, cx));
        })
        .detach();
    }

    /// Each written into the person's folder as a theme file; the last one
    /// used, and every theme listed to show it.
    pub(crate) fn import_themes(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let Some(folder) = self.hands.themes_folder(cx) else {
            self.yours.problem = Some("No themes folder to write to.".into());
            return cx.notify();
        };
        let importing = cx.background_spawn(async move { yours::import_all(&folder, &paths) });
        cx.spawn(async move |this, cx| {
            let (saved, problem) = importing.await;
            let _ = this.update(cx, |this, cx| {
                this.yours.problem = problem;
                if let Some(last) = saved.last() {
                    this.reread_themes(cx);
                    this.pick_theme(last, cx);
                    this.gallery.showing = Showing::All;
                    this.gallery.field.update(cx, |it, cx| it.set_text("", cx));
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Delete…'s answer: the file to the Trash. The theme in force stays named,
    /// and Ghostty says it can't find it until another is picked.
    pub(crate) fn delete_theme(&mut self, cx: &mut Context<Self>) {
        let Some(entry) = self.yours.deleting.take() else { return };
        let Some(path) = entry.path else { return };
        if let Err(why) = self.hands.trash(&path, cx) {
            self.yours.problem = Some(why);
        }
        self.reread_themes(cx);
        cx.notify();
    }

    // Drawing.

    /// A card's verbs: Duplicate and Edit for every theme; Edit and Delete only
    /// for one of the person's.
    pub(crate) fn theme_menu(&self, entry: &Entry, cx: &Context<Self>) -> Stateful<Div> {
        let theme = self.theme;
        let item = |id: &str, words: &'static str| {
            div()
                .id(named(id, &entry.theme.name))
                .role(Role::MenuItem)
                .aria_label(words)
                .px(px(8.0))
                .py(px(3.0))
                .rounded(px(4.0))
                .hover(move |it| it.bg(theme.row_hovered))
                .child(words)
        };
        let copy = entry.clone();
        let duplicate = item("duplicate theme", "Duplicate and Edit…").on_click(
            cx.listener(move |this, _, window, cx| this.edit_theme(copy.clone(), true, window, cx)),
        );
        let yours = entry.source == Source::User;
        let (edit_entry, delete_entry) = (entry.clone(), entry.clone());
        let edit = yours.then(|| {
            item("edit theme", "Edit…").on_click(cx.listener(move |this, _, window, cx| {
                this.edit_theme(edit_entry.clone(), false, window, cx);
            }))
        });
        let delete = yours.then(|| {
            item("delete theme", "Delete…").on_click(cx.listener(move |this, _, _, cx| {
                this.yours.deleting = Some(delete_entry.clone());
                this.yours.menu = None;
                cx.notify();
            }))
        });
        div()
            .id(named("theme verbs", &entry.theme.name))
            .role(Role::Menu)
            .flex()
            .flex_col()
            .p(px(4.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(theme.border)
            .bg(theme.menu)
            .text_size(px(11.5))
            .child(duplicate)
            .children(edit)
            .children(delete)
    }

    /// Delete…'s question.
    pub(crate) fn delete_question(&self, cx: &Context<Self>) -> Option<Div> {
        let entry = self.yours.deleting.as_ref()?;
        let name = entry.theme.name.clone();
        Some(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .p(px(10.0))
                .rounded(px(6.0))
                .border_1()
                .border_color(self.theme.orange_text)
                .child(
                    div()
                        .flex_1()
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(format!("Delete the theme {name}?")),
                        )
                        .child(self.small("Its file goes to the Trash.")),
                )
                .child(self.button("cancel delete theme", "Cancel").on_click(cx.listener(
                    |this, _, _, cx| {
                        this.yours.deleting = None;
                        cx.notify();
                    },
                )))
                .child(
                    self.button("confirm delete theme", "Delete")
                        .text_color(self.theme.orange_text)
                        .on_click(cx.listener(|this, _, _, cx| this.delete_theme(cx))),
                ),
        )
    }

    /// The editor, in the gallery's place.
    pub(crate) fn theme_editor(&self, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let edit = self.yours.editing.as_ref()?;
        let theme = self.theme;
        let base = &edit.entry.theme;
        let title = if edit.duplicate {
            format!("New Theme from {}", base.name)
        } else {
            format!("Edit {}", base.name)
        };
        let well = |key: String, words: SharedString| {
            let colour = edit.colours.get(&key).copied();
            let is_typing = edit.typing.as_ref().is_some_and(|it| it.0 == key);
            let swatch = div()
                .size(px(18.0))
                .rounded(px(4.0))
                .border_1()
                .border_color(theme.border)
                .when_some(colour, |it, colour| it.bg(crate::gallery::rgb(colour)));
            let typed = edit.typing.as_ref().filter(|_| is_typing).map(|(_, field)| {
                div()
                    .w(px(90.0))
                    .px(px(6.0))
                    .py(px(2.0))
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(theme.accent)
                    .child(field.clone())
            });
            let hex = colour.map(|it| it.hex()).unwrap_or_default();
            let press = key.clone();
            div()
                .id(named("well", &key))
                .role(Role::Button)
                .aria_label(SharedString::from(format!("{words}: {hex}")))
                .flex()
                .items_center()
                .gap(px(6.0))
                .w(px(150.0))
                .child(swatch)
                .children(typed)
                .when(!is_typing, |it| it.child(self.small(words)))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.type_colour(&press, window, cx);
                }))
        };
        let wells =
            div().flex().flex_wrap().gap(px(8.0)).w(px(320.0)).children(
                WELLS.iter().map(|(key, words)| well((*key).to_owned(), (*words).into())),
            );
        let rows = [("Normal", 0), ("Bright", 8)].map(|(words, from)| {
            let wells = (0..8).map(|column| {
                let key = format!("palette {}", from + column);
                let label = format!("{words} {}", ANSI[column].to_lowercase());
                well(key, label.into()).w(px(26.0))
            });
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(div().w(px(50.0)).child(self.small(words)))
                .children(wells)
        });
        let names = div()
            .flex()
            .gap(px(6.0))
            .pl(px(56.0))
            .children(ANSI.iter().map(|it| div().w(px(26.0)).child(self.small(*it))));
        let preview = self.preview(&edited(base, &edit.colours));
        let typing = edit.typing.as_ref().map(|it| Target::Well(it.0.clone()));
        let picker = typing.and_then(|it| self.picker(&it, cx));
        let name = edit.duplicate.then(|| {
            div()
                .w(px(280.0))
                .px(px(8.0))
                .py(px(4.0))
                .rounded(px(6.0))
                .border_1()
                .border_color(theme.border)
                .child(edit.name.clone())
        });
        let error = edit.error.clone().map(|it| div().text_color(theme.orange_text).child(it));
        Some(
            div()
                .id("theme editor")
                .flex()
                .flex_col()
                .gap(px(12.0))
                .p(px(16.0))
                .mb(px(16.0))
                .rounded(px(10.0))
                .border_1()
                .border_color(theme.border)
                .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                .children(name)
                .child(div().flex().gap(px(20.0)).child(div().w(px(240.0)).child(preview)).child(
                    div().flex().flex_col().gap(px(8.0)).child(wells).child(names).children(rows),
                ))
                .children(picker)
                .children(error)
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(8.0))
                        .child(
                            self.button("cancel theme", "Cancel")
                                .on_click(cx.listener(|this, _, _, cx| this.cancel_theme_edit(cx))),
                        )
                        .child(
                            self.button("save theme", "Save")
                                .on_click(cx.listener(|this, _, _, cx| this.save_theme(cx))),
                        ),
                ),
        )
    }
}
