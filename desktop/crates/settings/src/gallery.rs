//! Settings ▸ Themes' gallery: every theme drawn as a little window in its
//! own colours (Swift's `ThemePreview`), filtered by name and by dark or
//! light, picked with a press; Back to the one before, this session only.
//! The catalogue is read beside the interface, once the section is shown.

use gpui::accesskit::Role;
use gpui::{
    Context, Entity, ExternalPaths, FontWeight, Hsla, Rgba, SharedString, Stateful, Task, Window,
    div, prelude::*, px,
};
use overterm_field::{Field, FieldColors, FieldEvent, here};
use overterm_settings::value::Value;
use overterm_themes::TerminalTheme;
use overterm_themes::catalog::{self, Entry, Showing, Source};
use overterm_themes::color::ThemeColor;
use overterm_themes::gallery::{ThemeHistory, ThemeSlot, spoken_label};

use crate::page::SettingsPage;

const CARD: f32 = 196.0;
const FOLLOWS: &str = "appearance.followSystemAppearance";

pub(crate) struct Gallery {
    /// None until read.
    pub entries: Option<Vec<Entry>>,
    reading: Option<Task<()>>,
    pub field: Entity<Field>,
    pub showing: Showing,
    pub slot: ThemeSlot,
    pub history: ThemeHistory,
}

impl Gallery {
    pub fn new(window: &mut Window, cx: &mut Context<SettingsPage>) -> Self {
        let field = cx.new(|cx| Field::new("Filter themes", cx));
        here::subscribe(&field, window, cx, |_, _, event, _, cx| {
            if matches!(event, FieldEvent::Changed) {
                cx.notify();
            }
        })
        .detach();
        Self {
            entries: None,
            reading: None,
            field,
            showing: Showing::Popular,
            slot: ThemeSlot::Dark,
            history: ThemeHistory::default(),
        }
    }

    pub fn color(&self, colors: FieldColors, cx: &mut Context<SettingsPage>) {
        self.field.update(cx, |it, _| it.colors = colors);
    }
}

pub(crate) fn rgb(color: ThemeColor) -> Hsla {
    Rgba { r: color.red as f32, g: color.green as f32, b: color.blue as f32, a: 1.0 }.into()
}

impl SettingsPage {
    /// The catalogue, read once beside the interface while Themes shows.
    pub(crate) fn read_themes(&mut self, cx: &mut Context<Self>) {
        if self.gallery.entries.is_some() || self.gallery.reading.is_some() {
            return;
        }
        let user = self.hands.themes_folder(cx);
        let read = cx.background_spawn(async move { catalog::scan(user.as_deref()) });
        self.gallery.reading = Some(cx.spawn(async move |this, cx| {
            let entries = read.await;
            let _ = this.update(cx, |this, cx| {
                (this.gallery.entries, this.gallery.reading) = (Some(entries), None);
                cx.notify();
            });
        }));
    }

    /// Which setting a pick writes: the one theme, or the half of it the
    /// slot says while the terminal follows the system.
    fn slot_key(&self, cx: &gpui::App) -> &'static str {
        let follows = self.hands.value(FOLLOWS, cx).and_then(|it| it.as_bool()).unwrap_or(false);
        if follows { self.gallery.slot.key() } else { ThemeSlot::Dark.key() }
    }

    pub(crate) fn theme_now(&self, cx: &gpui::App) -> String {
        let value = self.hands.value(self.slot_key(cx), cx);
        value.and_then(|it| it.as_str().map(str::to_owned)).unwrap_or_default()
    }

    pub(crate) fn pick_theme(&mut self, name: &str, cx: &mut Context<Self>) {
        let (key, old) = (self.slot_key(cx), self.theme_now(cx));
        let slot = if key == ThemeSlot::Light.key() { ThemeSlot::Light } else { ThemeSlot::Dark };
        self.gallery.history.picked(name, &old, slot);
        let value = (!name.is_empty()).then(|| Value::String(name.to_owned()));
        self.hands.set(key, value, cx);
        cx.notify();
    }

    /// Where Back goes for the slot a pick writes now.
    pub(crate) fn back_to(&self, cx: &gpui::App) -> Option<String> {
        let slot = if self.slot_key(cx) == ThemeSlot::Light.key() {
            ThemeSlot::Light
        } else {
            ThemeSlot::Dark
        };
        self.gallery.history.previous(slot).map(str::to_owned)
    }

    /// What is shown, by name.
    #[cfg(test)]
    pub(crate) fn shown_themes(&self, cx: &gpui::App) -> Vec<String> {
        let Some(entries) = &self.gallery.entries else { return Vec::new() };
        let search = self.gallery.field.read(cx).text();
        let found = catalog::filter(entries, search, self.gallery.showing);
        found.into_iter().map(|it| it.theme.name.clone()).collect()
    }

    pub(crate) fn gallery(&self, cx: &Context<Self>) -> gpui::Div {
        let theme = self.theme;
        let now = self.theme_now(cx);
        let follows = self.hands.value(FOLLOWS, cx).and_then(|it| it.as_bool()).unwrap_or(false);
        let chip = |id: &'static str, words: &'static str, is_it: bool| {
            div()
                .id(id)
                .role(Role::RadioButton)
                .aria_label(words)
                .aria_selected(is_it)
                .px(px(9.0))
                .py(px(3.0))
                .rounded(px(5.0))
                .text_size(px(11.5))
                .border_1()
                .border_color(theme.border)
                .when(is_it, |it| it.bg(theme.row_selected).font_weight(FontWeight::SEMIBOLD))
                .child(words)
        };
        let showing = Showing::ALL.into_iter().map(|showing| {
            chip(showing.id(), showing.title(), self.gallery.showing == showing).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.gallery.showing = showing;
                    cx.notify();
                }),
            )
        });
        let slots = follows.then(|| {
            let slots = ThemeSlot::ALL.into_iter().map(|slot| {
                chip(slot.id(), slot.title(), self.gallery.slot == slot).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.gallery.slot = slot;
                        cx.notify();
                    },
                ))
            });
            div().flex().gap(px(4.0)).child(self.small("For macOS's")).children(slots)
        });
        let slot = if self.slot_key(cx) == ThemeSlot::Light.key() {
            ThemeSlot::Light
        } else {
            ThemeSlot::Dark
        };
        let back = self.gallery.history.previous(slot).map(|previous| {
            let previous = previous.to_owned();
            div()
                .id("back")
                .role(Role::Button)
                .px(px(9.0))
                .py(px(3.0))
                .rounded(px(5.0))
                .text_size(px(11.5))
                .border_1()
                .border_color(theme.border)
                .child(ThemeHistory::back_title(&previous))
                .on_click(cx.listener(move |this, _, _, cx| this.pick_theme(&previous, cx)))
        });
        let field = div()
            .w(px(220.0))
            .px(px(8.0))
            .py(px(4.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(theme.border)
            .child(self.gallery.field.clone());
        let import = self
            .button("import themes", "Import…")
            .on_click(cx.listener(|this, _, _, cx| this.choose_import(cx)));
        let bar = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.0))
            .child(field)
            .children(showing)
            .children(slots)
            .children(back)
            .child(import)
            .child(self.small("or drop theme files on the gallery"));
        let problem = self
            .yours
            .problem
            .clone()
            .map(|it| div().text_size(px(11.0)).text_color(theme.orange_text).child(it));
        if let Some(editor) = self.theme_editor(cx) {
            return div().flex().flex_col().gap(px(12.0)).pb(px(16.0)).child(editor);
        }
        let cards: Vec<Stateful<gpui::Div>> = match &self.gallery.entries {
            None => Vec::new(),
            Some(entries) => {
                let search = self.gallery.field.read(cx).text();
                let found = catalog::filter(entries, search, self.gallery.showing);
                found.into_iter().map(|it| self.card(it, it.theme.name == now, cx)).collect()
            }
        };
        let empty = match &self.gallery.entries {
            None => Some("Reading the themes…".to_owned()),
            Some(_) if cards.is_empty() => Some("No theme is called so.".to_owned()),
            Some(_) => None,
        };
        let grid = div()
            .id("themes")
            .debug_selector(|| "themes".into())
            .role(Role::ListBox)
            .aria_label("Themes")
            .flex()
            .flex_wrap()
            .gap(px(14.0))
            .rounded(px(8.0))
            .border_1()
            .border_color(gpui::transparent_black())
            .children(cards)
            .children(empty.map(|it| self.small(it)))
            // A theme file dropped on the gallery is imported, as Import… does.
            .drag_over::<ExternalPaths>(move |style, _, _, _| style.border_color(theme.accent))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                this.import_themes(paths.paths().to_vec(), cx);
            }));
        div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .pb(px(16.0))
            .child(bar)
            .children(problem)
            .children(self.delete_question(cx))
            .child(grid)
    }

    /// A theme as a little window in its own colours.
    pub(crate) fn preview(&self, it: &TerminalTheme) -> gpui::Div {
        let (ground, ink) = (rgb(it.background), rgb(it.foreground));
        let swatch = |index: usize| div().size(px(12.0)).rounded(px(3.0)).bg(rgb(it.ansi(index)));
        let line = |parts: Vec<(String, Hsla)>| {
            let parts =
                parts.into_iter().map(|(words, color)| div().text_color(color).child(words));
            div().flex().gap(px(5.0)).children(parts)
        };
        div()
            .flex()
            .flex_col()
            .gap(px(3.0))
            .p(px(10.0))
            .h(px(92.0))
            .rounded(px(8.0))
            .bg(ground)
            .text_size(px(11.0))
            .font_family("monospace")
            .child(line(vec![("$".into(), rgb(it.ansi(2))), ("git status".into(), ink)]))
            .child(line(vec![("modified:".into(), rgb(it.ansi(1))), ("main.rs".into(), ink)]))
            .child(line(vec![("✓".into(), rgb(it.ansi(4))), ("12 passed".into(), rgb(it.ansi(3)))]))
            .child(div().flex().gap(px(3.0)).children((0..8).map(swatch)))
            .child(div().flex().gap(px(3.0)).children((8..16).map(swatch)))
    }

    fn card(&self, entry: &Entry, is_it: bool, cx: &Context<Self>) -> Stateful<gpui::Div> {
        let chrome = self.theme;
        let it = &entry.theme;
        let says = spoken_label(&it.name, it.is_dark(), is_it, entry.source == Source::User);
        let window = self.preview(it);
        let name = it.name.clone();
        let verbs_of = it.name.clone();
        let verbs = div()
            .id(gpui::ElementId::Name(format!("verbs {}", it.name).into()))
            .role(Role::Button)
            .aria_label(SharedString::from(format!("{}: Duplicate, edit or delete", it.name)))
            .px(px(5.0))
            .rounded(px(4.0))
            .text_color(chrome.text3)
            .hover(move |it| it.bg(chrome.row_hovered))
            .child("⋯")
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                let open = this.yours.menu.as_deref() == Some(verbs_of.as_str());
                this.yours.menu = (!open).then(|| verbs_of.clone());
                cx.notify();
            }));
        let menu = (self.yours.menu.as_deref() == Some(it.name.as_str()))
            .then(|| self.theme_menu(entry, cx));
        let name_line = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(div().flex_1().truncate().text_size(px(11.5)).child(it.name.clone()))
            .when(entry.source == Source::User, |row| row.child(self.small("Yours")))
            .child(verbs);
        div()
            .id(gpui::ElementId::Name(format!("theme {}", it.name).into()))
            .role(Role::ListBoxOption)
            .aria_label(says)
            .aria_selected(is_it)
            .flex()
            .flex_col()
            .gap(px(6.0))
            .w(px(CARD))
            .p(px(4.0))
            .rounded(px(10.0))
            .border_2()
            .border_color(if is_it { chrome.accent } else { gpui::transparent_black() })
            .child(window)
            .child(name_line)
            .children(menu)
            .on_click(cx.listener(move |this, _, _, cx| this.pick_theme(&name, cx)))
    }
}
