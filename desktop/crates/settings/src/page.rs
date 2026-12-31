//! The page: the sections at the left with the search over them, the
//! settings of the one chosen — or every match — at the right.

use std::rc::Rc;

use gpui::accesskit::{Role, Toggled};
use gpui::{
    App, Context, Div, Entity, FocusHandle, Focusable, FontWeight, KeyDownEvent, MouseButton,
    Render, ScrollHandle, SharedString, Stateful, Subscription, WeakEntity, Window, div,
    prelude::*, px,
};
use overterm_field::{Field, FieldColors, FieldEvent, here};
use overterm_settings::keybindings::{COMMANDS, Command, System};
use overterm_settings::schema::{Choice, Kind, Section, Spec, spec};
use overterm_settings::search::{SearchIndex, SearchResults, SpecGroup};
use overterm_settings::value::Value;
use overterm_themes::ThemeColor;
use overterm_window::{ChromeTheme, Workspace};

use crate::gallery::Gallery;
use crate::json::{After, Draft, Mode};
use crate::picker::Target;
use crate::rows::{self, Control};
use crate::shortcuts::{Clash, Recording};
use crate::theme_editor::Yours;
use crate::{File, Hands};

const LIST: f32 = 220.0;

pub struct SettingsPage {
    pub(crate) hands: Rc<dyn Hands>,
    pub(crate) workspace: WeakEntity<Workspace>,
    pub(crate) theme: ChromeTheme,
    search: Entity<Field>,
    index: SearchIndex<'static>,
    pub(crate) section: Section,
    /// The choice whose values are listed.
    pub(crate) open_choice: Option<&'static str>,
    /// The setting typed in now, and its line.
    pub(crate) editing: Option<(&'static str, Entity<Field>)>,
    /// Why what was typed for it isn't taken.
    pub(crate) problem: Option<(&'static str, String)>,
    pub(crate) gallery: Gallery,
    is_shown: bool,
    following: Option<Subscription>,
    body: ScrollHandle,
    /// The command whose key is being recorded.
    pub(crate) recording: Option<Recording>,
    /// A key recorded that another command has, asked about.
    pub(crate) clash: Option<Clash>,
    /// The controls, or the section's file as text.
    pub(crate) mode: Mode,
    pub(crate) draft: Option<Draft>,
    /// What waits for the question about the draft's edits.
    pub(crate) asking: Option<After>,
    /// Why the JSON view's Save didn't write.
    pub(crate) json_said: Option<String>,
    /// The setting "Edit in settings.json" asked to be shown.
    pub(crate) wants_key: Option<&'static str>,
    /// Something changed since the draft last looked at its file.
    pub(crate) file_changed: bool,
    /// The person's own themes: the editor, a card's verbs, Delete's question.
    pub(crate) yours: Yours,
    /// The colour picker that is open, and where its colour goes.
    pub(crate) picking: Option<crate::picker::Picking>,
    /// The installed families, for a font row's list.
    pub(crate) fonts: crate::fonts::Fonts,
    /// General's history of the security settings, while it is on screen.
    pub(crate) history: crate::history::History,
}

impl Focusable for SettingsPage {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.search.focus_handle(cx)
    }
}

impl SettingsPage {
    pub(crate) fn new(
        hands: Rc<dyn Hands>,
        workspace: WeakEntity<Workspace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| Field::new("Search settings", cx));
        here::subscribe(&search, window, cx, |this, field, event, _, cx| match event {
            FieldEvent::Changed => {
                this.open_choice = None;
                this.body.scroll_to_item(0);
                if this.shows_history(cx) != this.history.reading.is_some() {
                    this.follow_history(cx);
                }
                cx.notify();
            }
            FieldEvent::Escaped => field.update(cx, |it, cx| it.set_text("", cx)),
            FieldEvent::Copied(_) | FieldEvent::Pasted => {
                let _ = this.workspace.update(cx, |it, cx| it.field_said(field, event, cx));
            }
            FieldEvent::Entered(_) => {}
        })
        .detach();
        // The window is being made, and says its colours with `apply`.
        let theme = ChromeTheme::default();
        let gallery = Gallery::new(window, cx);
        cx.observe_global::<crate::Asked>(|this, cx| {
            if this.is_shown {
                this.take_asked(cx);
            }
        })
        .detach();
        let mut this = Self {
            hands,
            workspace,
            theme,
            search,
            index: SearchIndex::standard(Vec::new()),
            section: Section::General,
            open_choice: None,
            editing: None,
            problem: None,
            gallery,
            is_shown: false,
            following: None,
            body: ScrollHandle::new(),
            recording: None,
            clash: None,
            mode: Mode::default(),
            draft: None,
            asking: None,
            json_said: None,
            wants_key: None,
            file_changed: false,
            yours: Yours::default(),
            picking: None,
            fonts: crate::fonts::Fonts::default(),
            history: crate::history::History::default(),
        };
        this.apply(&theme, cx);
        this
    }

    pub(crate) fn colors(&self) -> FieldColors {
        let theme = self.theme;
        FieldColors { text: theme.text, dim: theme.text3, selection: theme.accent.opacity(0.4) }
    }

    pub(crate) fn apply(&mut self, theme: &ChromeTheme, cx: &mut Context<Self>) {
        self.theme = *theme;
        let colors = self.colors();
        self.search.update(cx, |it, _| it.colors = colors);
        self.gallery.color(colors, cx);
        cx.notify();
    }

    /// On screen it follows the settings; off it, nothing.
    pub(crate) fn set_shown(&mut self, shown: bool, _: &mut Window, cx: &mut Context<Self>) {
        self.is_shown = shown;
        if shown {
            let this = cx.weak_entity();
            let changed = Box::new(move |cx: &mut App| {
                let _ = this.update(cx, |this, cx| {
                    this.file_may_have_changed();
                    this.follow_history(cx);
                    cx.notify();
                });
            });
            self.following = Some(self.hands.follow(changed, cx));
            self.take_asked(cx);
            if self.section == Section::Themes {
                self.read_themes(cx);
            }
        } else {
            (self.following, self.editing, self.open_choice) = (None, None, None);
            (self.recording, self.clash, self.picking) = (None, None, None);
        }
        self.follow_history(cx);
        cx.notify();
    }

    /// A setting somebody asked to be shown: its section, it found there.
    fn take_asked(&mut self, cx: &mut Context<Self>) {
        let Some(asked) = cx.try_global::<crate::Asked>().and_then(|it| it.0) else { return };
        cx.set_global(crate::Asked(None));
        match asked {
            crate::Ask::Setting(key) => {
                if let Some(spec) = spec(key) {
                    self.go(spec.section, cx);
                    self.search(spec.title, cx);
                }
            }
            crate::Ask::Section(section) => {
                self.search("", cx);
                self.go(section, cx);
            }
        }
    }

    pub fn go(&mut self, section: Section, cx: &mut Context<Self>) {
        if self.holds_going(section, cx) {
            return;
        }
        (self.section, self.open_choice, self.editing, self.problem) = (section, None, None, None);
        (self.recording, self.clash, self.picking) = (None, None, None);
        self.body.scroll_to_item(0);
        if section == Section::Themes && self.is_shown {
            self.read_themes(cx);
        }
        self.follow_history(cx);
        cx.notify();
    }

    pub(crate) fn is_shown(&self) -> bool {
        self.is_shown
    }

    /// Its section, and what is looked for in it.
    pub fn place<'a>(&self, cx: &'a App) -> (Section, &'a str) {
        (self.section, self.search.read(cx).text())
    }

    pub fn search(&mut self, text: &str, cx: &mut Context<Self>) {
        self.search.update(cx, |it, cx| it.set_text(text, cx));
    }

    pub(crate) fn searching(&self, cx: &App) -> bool {
        self.results(cx).searching()
    }

    pub(crate) fn results(&self, cx: &App) -> SearchResults<'static> {
        self.index.results(self.search.read(cx).text())
    }

    pub(crate) fn value(&self, key: &str, cx: &App) -> Option<Value> {
        self.hands.value(key, cx)
    }

    fn is_on(&self, key: &str, cx: &App) -> bool {
        self.value(key, cx).and_then(|it| it.as_bool()).unwrap_or(false)
    }

    /// Whether what it needs is in effect.
    fn is_enabled(&self, spec: &Spec, cx: &App) -> bool {
        spec.requires.is_none_or(|it| match self.value(it, cx) {
            Some(Value::Bool(on)) => on,
            Some(Value::String(text)) => !text.is_empty(),
            Some(_) => true,
            None => false,
        })
    }

    pub(crate) fn toggle(&mut self, key: &'static str, cx: &mut Context<Self>) {
        let on = self.is_on(key, cx);
        self.hands.set(key, Some(Value::Bool(!on)), cx);
        cx.notify();
    }

    pub(crate) fn choose(&mut self, key: &'static str, value: &str, cx: &mut Context<Self>) {
        self.open_choice = None;
        self.hands.set(key, Some(Value::String(value.to_owned())), cx);
        cx.notify();
    }

    pub(crate) fn reset(&mut self, key: &'static str, cx: &mut Context<Self>) {
        self.hands.set(key, None, cx);
        if self.problem.as_ref().is_some_and(|it| it.0 == key) {
            self.problem = None;
        }
        cx.notify();
    }

    pub(crate) fn begin_edit(
        &mut self,
        key: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let start = rows::typed(self.value(key, cx).as_ref());
        let placeholder = spec(key).map_or("", |it| it.title);
        let field = cx.new(|cx| Field::new(placeholder, cx));
        let colors = self.colors();
        field.update(cx, |it, cx| {
            it.colors = colors;
            it.set_text(&start, cx);
            it.select_all(cx);
        });
        here::subscribe(&field, window, cx, |this, field, event, window, cx| match event {
            FieldEvent::Entered(_) => this.commit_edit(window, cx),
            FieldEvent::Escaped => this.end_edit(window, cx),
            FieldEvent::Copied(_) | FieldEvent::Pasted => {
                let _ = this.workspace.update(cx, |it, cx| it.field_said(field, event, cx));
            }
            // A font row's list is searched by it.
            FieldEvent::Changed => cx.notify(),
        })
        .detach();
        window.focus(&field.focus_handle(cx), cx);
        if spec(key).is_some_and(crate::fonts::is_font) {
            self.read_fonts(cx);
        }
        self.editing = Some((key, field));
        self.problem = None;
        cx.notify();
    }

    /// What was typed taken, or why not said beside it.
    pub(crate) fn commit_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((key, field)) = self.editing.clone() else { return };
        let Some(spec) = spec(key) else { return };
        let text = field.read(cx).text().to_owned();
        let read = if crate::fonts::is_font(spec) {
            self.read_font(&text)
        } else {
            rows::read(spec, &text)
        };
        match read {
            Ok(value) => {
                self.hands.set(key, value, cx);
                self.end_edit(window, cx);
            }
            Err(problem) => {
                self.problem = Some((key, problem));
                cx.notify();
            }
        }
    }

    pub(crate) fn end_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editing = None;
        self.problem = None;
        window.focus(&self.search.focus_handle(cx), cx);
        cx.notify();
    }

    /// The file in a tab of the window, which puts the page away.
    pub(crate) fn open(&self, which: File, window: &mut Window, cx: &mut Context<Self>) {
        let file = self.hands.file(which, cx);
        let workspace = self.workspace.clone();
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| it.open_file(&file, window, cx));
        });
    }

    /// What a scenario reads (`Panel::nodes`): the section shown and, on About,
    /// the app's version, its update, its buttons and what's new.
    pub(crate) fn nodes(&self, cx: &App) -> Vec<overterm_window::Node> {
        use overterm_window::Node;
        let results = self.results(cx);
        let mut all = vec![Node::new("list").id("settings.section").text(self.section.title())];
        all.extend(self.described(&results, cx));
        if self.section != Section::About || results.searching() {
            return all;
        }
        let Some(part) = self.hands.about(cx) else { return all };
        all.push(Node::new("text").id("about.version").text(&part.version));
        all.push(Node::new("text").id("about.said").text(&part.said));
        for button in &part.buttons {
            let id = format!("about.{}", button.words);
            all.push(Node::new("button").id(&id).text(button.words));
        }
        for (version, lines) in &part.changes {
            let id = format!("about.changes.{version}");
            all.push(Node::new("text").id(&id).text(&lines.join("\n")));
        }
        all
    }

    /// What the test reads: the sections listed, with how many it finds.
    #[cfg(test)]
    pub(crate) fn listed(&self, cx: &App) -> Vec<(Section, usize)> {
        let results = self.results(cx);
        let sections = results.sections().into_iter();
        sections.map(|it| (it, self.count(&results, it))).collect()
    }

    /// The settings shown, by key.
    #[cfg(test)]
    pub(crate) fn shown(&self, cx: &App) -> Vec<&'static str> {
        let results = self.results(cx);
        let sections = if results.searching() { results.sections() } else { vec![self.section] };
        let groups = sections.into_iter().flat_map(|it| results.section(it).groups.clone());
        groups.flat_map(|it| it.specs).map(|it| it.key).collect()
    }

    #[cfg(test)]
    pub(crate) fn problem(&self) -> Option<&str> {
        self.problem.as_ref().map(|it| it.1.as_str())
    }

    #[cfg(test)]
    pub(crate) fn editing(&self) -> Option<Entity<Field>> {
        self.editing.as_ref().map(|it| it.1.clone())
    }

    fn count(&self, results: &SearchResults, section: Section) -> usize {
        match section {
            Section::Shortcuts => results.section(section).count + results.commands.len(),
            _ => results.section(section).count,
        }
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.editing.is_some() || self.search.read(cx).is_composing() {
            return;
        }
        let results = self.results(cx);
        let sections: Vec<Section> = results.sections().into_iter().collect();
        let at = sections.iter().position(|it| *it == self.section);
        let next = match event.keystroke.key.as_str() {
            "down" => at.map_or(0, |it| (it + 1).min(sections.len().saturating_sub(1))),
            "up" => at.map_or(0, |it| it.saturating_sub(1)),
            _ => return,
        };
        if let Some(section) = sections.get(next) {
            self.go(*section, cx);
        }
        window.prevent_default();
        cx.stop_propagation();
    }

    // Drawing.

    pub(crate) fn small(&self, words: impl Into<SharedString>) -> Div {
        div().text_size(px(11.0)).text_color(self.theme.text3).child(words.into())
    }

    pub(crate) fn button(
        &self,
        id: impl Into<gpui::ElementId>,
        words: impl Into<SharedString>,
    ) -> Stateful<Div> {
        let (theme, words) = (self.theme, words.into());
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(words.clone())
            .flex_none()
            .px(px(9.0))
            .py(px(3.0))
            .rounded(px(5.0))
            .border_1()
            .border_color(theme.border)
            .text_size(px(11.5))
            .hover(move |it| it.bg(theme.row_hovered))
            .child(words)
    }

    fn list(&self, results: &SearchResults, cx: &Context<Self>) -> Div {
        let theme = self.theme;
        let searching = results.searching();
        let sections = results.sections().into_iter();
        let rows = sections.map(|section| {
            let is_it = section == self.section && !searching;
            let count = searching.then(|| self.count(results, section));
            div()
                .id(section.id())
                .role(Role::ListBoxOption)
                .aria_label(section.title())
                .aria_selected(is_it)
                .flex()
                .items_center()
                .h(px(28.0))
                .px(px(10.0))
                .rounded(px(6.0))
                .when(is_it, |it| it.bg(theme.row_selected))
                .child(div().flex_1().truncate().child(section.title()))
                .children(count.map(|it| self.small(it.to_string())))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.search(" ", cx);
                    this.search("", cx);
                    this.go(section, cx);
                }))
        });
        let field = div()
            .flex_none()
            .mx(px(4.0))
            .mb(px(8.0))
            .px(px(8.0))
            .py(px(5.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(theme.border)
            .child(self.search.clone());
        let files =
            div().flex().flex_col().gap(px(4.0)).p(px(6.0)).child(
                self.button("settings.json", "Open settings.json").on_click(
                    cx.listener(|this, _, window, cx| this.open(File::Settings, window, cx)),
                ),
            );
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(LIST))
            .h_full()
            .p(px(8.0))
            .border_r_1()
            .border_color(theme.border)
            .child(field)
            .child(
                div()
                    .id("sections")
                    .role(Role::ListBox)
                    .aria_label("Sections")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(rows),
            )
            .child(files)
    }

    fn header(&self, words: &str) -> Div {
        let header = div().pt(px(14.0)).pb(px(6.0)).text_size(px(15.0));
        header.font_weight(FontWeight::SEMIBOLD).child(words.to_owned())
    }

    fn group(&self, group: &SpecGroup<'static>, cx: &Context<Self>) -> Div {
        let theme = self.theme;
        let title = div().pt(px(10.0)).pb(px(4.0)).text_size(px(11.0)).text_color(theme.text2);
        let title = title.font_weight(FontWeight::SEMIBOLD).child(group.title.to_uppercase());
        let rows = group.specs.iter().map(|spec| self.row(spec, cx));
        div().flex().flex_col().child(title).children(rows)
    }

    fn row(&self, spec: &'static Spec, cx: &Context<Self>) -> Stateful<Div> {
        let theme = self.theme;
        let key = spec.key;
        let is_enabled = self.is_enabled(spec, cx);
        let needs = (!is_enabled).then(|| {
            let other = spec.requires.and_then(spec_title).unwrap_or("another setting");
            self.small(format!("Needs “{other}”"))
        });
        let help = spec.help.map(|it| self.small(it));
        let follows = self.follow_line(spec, cx).map(|it| self.small(it));
        let problem =
            self.problem.as_ref().filter(|it| it.0 == key).map(|it| {
                div().text_size(px(11.0)).text_color(theme.orange_text).child(it.1.clone())
            });
        let words = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(px(2.0))
            .child(div().child(spec.title))
            .children(help)
            .children(follows)
            .children(needs)
            .children(problem);
        let reset = self.hands.is_set(key, cx).then(|| {
            self.button(named("reset", key), "Reset")
                .on_click(cx.listener(move |this, _, _, cx| this.reset(key, cx)))
        });
        div()
            .id(gpui::ElementId::Name(key.into()))
            .flex()
            .items_start()
            .gap(px(14.0))
            .py(px(8.0))
            .border_b_1()
            .border_color(theme.border)
            .when(!is_enabled, |it| it.opacity(0.55))
            .child(words)
            .child(self.control(spec, cx))
            .children(reset)
    }

    fn control(&self, spec: &'static Spec, cx: &Context<Self>) -> gpui::AnyElement {
        let theme = self.theme;
        let key = spec.key;
        let value = self.value(key, cx);
        match rows::control(spec) {
            Control::Toggle => {
                let on = value.as_ref().and_then(Value::as_bool).unwrap_or(false);
                let knob = div().size(px(16.0)).rounded_full().bg(gpui::white());
                div()
                    .id(named("switch", key))
                    .role(Role::Switch)
                    .aria_label(spec.title)
                    .aria_toggled(if on { Toggled::True } else { Toggled::False })
                    .flex()
                    .flex_none()
                    .items_center()
                    .w(px(36.0))
                    .h(px(20.0))
                    .px(px(2.0))
                    .rounded_full()
                    .bg(if on { theme.accent } else { theme.icon })
                    .when(on, |it| it.justify_end())
                    .child(knob)
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle(key, cx)))
                    .into_any_element()
            }
            Control::Choice(choices) if self.open_choice == Some(key) => {
                self.choices(key, choices, value.as_ref(), cx).into_any_element()
            }
            Control::Choice(_) => {
                let said = rows::said(spec, value.as_ref());
                self.button(named("choice", key), format!("{said} ▾"))
                    .aria_expanded(false)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open_choice = Some(key);
                        cx.notify();
                    }))
                    .into_any_element()
            }
            Control::Typed => match &self.editing {
                Some((editing, field)) if *editing == key => div()
                    .flex()
                    .flex_col()
                    .gap(px(3.0))
                    .w(px(240.0))
                    .child(
                        div()
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded(px(6.0))
                            .border_1()
                            .border_color(theme.accent)
                            .child(field.clone()),
                    )
                    .when(crate::fonts::is_font(spec), |it| {
                        it.child(self.font_list(key, field, cx))
                    })
                    .child(self.small(if cfg!(target_os = "macos") {
                        "↩ to set it, esc to leave it"
                    } else {
                        "Enter to set it, Esc to leave it"
                    }))
                    .into_any_element(),
                _ => {
                    let said = rows::said(spec, value.as_ref());
                    let typed =
                        self.button(named("edit", key), said).max_w(px(260.0)).truncate().on_click(
                            cx.listener(move |this, _, window, cx| {
                                this.begin_edit(key, window, cx);
                            }),
                        );
                    match spec.kind {
                        Kind::Color => self.colour_control(key, value.as_ref(), typed, cx),
                        _ => typed.into_any_element(),
                    }
                }
            },
            Control::Theme => {
                let said = rows::said(spec, value.as_ref());
                let said = if said == "—" { "Your Ghostty config's".to_owned() } else { said };
                div()
                    .flex()
                    .flex_col()
                    .items_end()
                    .child(div().child(said))
                    .child(self.small("Picked in the gallery"))
                    .into_any_element()
            }
            Control::InFile => {
                let said = rows::said(spec, value.as_ref());
                div()
                    .flex()
                    .flex_col()
                    .items_end()
                    .gap(px(3.0))
                    .child(div().child(said))
                    .child(
                        self.button(named("in file", key), "Edit in settings.json").on_click(
                            cx.listener(move |this, _, _, cx| this.edit_in_json(key, cx)),
                        ),
                    )
                    .into_any_element()
            }
        }
    }

    /// A colour's row: a well that opens the picker, beside the typed line.
    fn colour_control(
        &self,
        key: &'static str,
        value: Option<&Value>,
        typed: Stateful<Div>,
        cx: &Context<Self>,
    ) -> gpui::AnyElement {
        let theme = self.theme;
        let colour = value.and_then(Value::as_str).and_then(ThemeColor::parse);
        let title = spec_title(key).unwrap_or(key);
        let well = div()
            .id(named("colour", key))
            .role(Role::ColorWell)
            .aria_label(SharedString::from(format!("{title}: pick a colour")))
            .flex_none()
            .size(px(22.0))
            .rounded(px(5.0))
            .border_1()
            .border_color(theme.border)
            .when_some(colour, |it, colour| it.bg(crate::gallery::rgb(colour)))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.open_picker(Target::Setting(key), colour, cx);
            }));
        div()
            .flex()
            .flex_col()
            .items_end()
            .gap(px(6.0))
            .child(div().flex().items_center().gap(px(6.0)).child(well).child(typed))
            .children(self.picker(&Target::Setting(key), cx))
            .into_any_element()
    }

    /// Under a row that follows the system with `system`: what it says now.
    pub(crate) fn follow_line(&self, spec: &Spec, cx: &App) -> Option<String> {
        let follows = self.value(spec.key, cx).is_some_and(|it| it.as_str() == Some("system"));
        if !follows {
            return None;
        }
        let says = self.hands.follows(spec.key, cx);
        overterm_settings::follow::line(spec.key, System::current(), says)
    }

    fn choices(
        &self,
        key: &'static str,
        choices: &'static [Choice],
        now: Option<&Value>,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let theme = self.theme;
        let now = now.and_then(Value::as_str);
        let spec = spec(key);
        let rows = choices.iter().map(|choice| {
            let label = spec.map_or(choice.label, |it| rows::label(it, choice));
            let is_it = now == Some(choice.value);
            let value = choice.value;
            div()
                .id(named("option", &format!("{key}={value}")))
                .role(Role::MenuItemRadio)
                .aria_label(label)
                .aria_selected(is_it)
                .px(px(8.0))
                .py(px(3.0))
                .rounded(px(4.0))
                .when(is_it, |it| it.bg(theme.row_selected))
                .hover(move |it| it.bg(theme.row_hovered))
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| this.choose(key, value, cx)))
        });
        div()
            .id(named("options", key))
            .role(Role::Menu)
            .flex()
            .flex_col()
            .min_w(px(180.0))
            .p(px(4.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(theme.border)
            .bg(theme.menu)
            .children(rows)
    }

    /// The app's version and its update, over About's settings.
    fn about(&self, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let part = self.hands.about(cx)?;
        let buttons = part.buttons.into_iter().map(|button| {
            let press = button.press.clone();
            self.button(named("about", button.words), button.words)
                .debug_selector(move || format!("about {}", button.words))
                .on_click(move |_, window, cx| press(window, cx))
        });
        Some(
            div()
                .id("about")
                .flex()
                .flex_col()
                .gap(px(6.0))
                .py(px(8.0))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(part.version))
                .child(div().id("about said").child(part.said))
                .child(div().flex().gap(px(8.0)).children(buttons))
                .children(self.changes(part.changes)),
        )
    }

    /// What's new: the versions an update brought, each with its lines.
    fn changes(&self, changes: Vec<(String, Vec<String>)>) -> Option<Div> {
        if changes.is_empty() {
            return None;
        }
        let theme = self.theme;
        let versions = changes.into_iter().map(|(version, lines)| {
            let title = div().pt(px(6.0)).text_size(px(11.0)).text_color(theme.text2);
            let title = title.font_weight(FontWeight::SEMIBOLD).child(version);
            let lines = lines.into_iter().map(|it| div().pl(px(10.0)).child(format!("• {it}")));
            div().flex().flex_col().gap(px(2.0)).child(title).children(lines)
        });
        let header = div().pt(px(10.0)).font_weight(FontWeight::SEMIBOLD).child("What’s new");
        Some(div().flex().flex_col().child(header).children(versions))
    }

    fn body(&self, results: &SearchResults<'static>, cx: &Context<Self>) -> Stateful<Div> {
        let mut parts: Vec<gpui::AnyElement> = Vec::new();
        let sections: Vec<Section> = if results.searching() {
            results.sections().into_iter().collect()
        } else {
            vec![self.section]
        };
        let json = self.mode == Mode::Json && !results.searching() && self.draft.is_some();
        for section in &sections {
            parts.push(self.header(section.title()).into_any_element());
            if *section != Section::About && !results.searching() {
                parts.push(self.modes(cx).into_any_element());
            }
            if json && *section != Section::About {
                parts.push(self.json_view(cx).into_any_element());
                continue;
            }
            if *section == Section::Themes && !results.searching() {
                parts.push(self.gallery(cx).into_any_element());
            }
            if *section == Section::About && !results.searching() {
                parts.extend(self.about(cx).map(IntoElement::into_any_element));
            }
            for group in &results.section(*section).groups {
                parts.push(self.group(group, cx).into_any_element());
            }
            if !results.searching() {
                parts.extend(self.hands.part(*section, cx).map(IntoElement::into_any_element));
            }
            if *section == Section::General && !results.searching() {
                parts.push(self.history_part(cx).into_any_element());
            }
            if *section == Section::Agents && !results.searching() {
                parts.push(self.agent_table(cx).into_any_element());
            }
            if *section == Section::Shortcuts {
                let all: Vec<&'static Command> = if results.searching() {
                    results.commands.clone()
                } else {
                    COMMANDS.iter().collect()
                };
                parts.push(self.shortcuts(&all, cx).into_any_element());
            }
        }
        if sections.is_empty() {
            let query = results.query.clone();
            parts.push(self.small(format!("No setting matches “{query}”")).into_any_element());
        }
        div()
            .id("settings")
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .px(px(24.0))
            .pb(px(24.0))
            .overflow_y_scroll()
            .track_scroll(&self.body)
            .children(parts)
    }
}

/// An element's name by what it is for and the setting's key.
pub(crate) fn named(what: &str, key: &str) -> gpui::ElementId {
    gpui::ElementId::Name(format!("{what} {key}").into())
}

fn spec_title(key: &str) -> Option<&'static str> {
    spec(key).map(|it| it.title)
}

impl Render for SettingsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.prepare_json(window, cx);
        let theme = self.theme;
        let results = self.results(cx);
        let cx: &Context<Self> = cx;
        div()
            .id("settings page")
            .key_context("SettingsPage")
            .capture_key_down(cx.listener(Self::key))
            .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, _| {}))
            .size_full()
            .flex()
            .bg(theme.card)
            .text_size(px(12.5))
            .text_color(theme.text)
            .child(self.list(&results, cx))
            .child(self.body(&results, cx))
    }
}
