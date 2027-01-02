//! Context Settings: what a person set for the context that is looked at, and the menu of a
//! context in the list. It is written where all settings are, by whoever has them.

use std::rc::Rc;

use futures::channel::oneshot;
use gpui::{
    App, Context as Cx, Div, Entity, Focusable as _, FontWeight, Subscription, Task, Window,
};
use gpui::{div, prelude::*, px};
use overterm_field::Field;
use overterm_kube::settings::draft::{self, CONTEXTS, Draft, FAVOURITES, PINNED, Text};
use overterm_kube::settings::{Class, Metrics};
use overterm_settings::value::Value;
use overterm_window::{ChromeTheme, Entry, MenuItem, color, push, status};

use crate::page::{Over, Page};

/// What a setting becomes, by what the file has.
pub type Becomes = Box<dyn FnOnce(Option<&Value>) -> Result<Value, String> + Send>;
/// Writes one setting where all are, and tells how that went.
pub type Writes =
    Rc<dyn Fn(&'static str, Becomes, &mut App) -> oneshot::Receiver<Result<(), String>>>;

pub const NO_SETTINGS: &str =
    "Settings can't be written from here: a context's are kubernetes.contexts in settings.json.";
const UNWRITTEN: &str = "settings.json couldn't be written.";

pub struct Setting {
    pub draft: Draft,
    title: String,
    fields: Vec<(Text, Entity<Field>)>,
    /// The name, before production is made another.
    typed: Entity<Field>,
    pub asks_name: bool,
    pub why: Option<String>,
    _hears: Vec<Subscription>,
    writes: Option<Task<()>>,
}

impl Setting {
    pub fn all_fields(&self) -> impl Iterator<Item = &Entity<Field>> {
        self.fields.iter().map(|it| &it.1).chain([&self.typed])
    }

    fn taken(&self, cx: &App) -> Draft {
        let texts = self.fields.iter().map(|(of, it)| (*of, it.read(cx).text().to_owned()));
        let mut draft = self.draft.clone();
        draft.texts = texts.collect();
        draft
    }
}

impl Page {
    pub fn open_setting(&mut self, name: &str, window: &mut Window, cx: &mut Cx<Self>) {
        let clusters = self.clusters.read(cx);
        if clusters.writes.is_none() {
            return self.say(NO_SETTINGS, cx);
        }
        let Some(context) = clusters.contexts.get(name).cloned() else { return };
        let draft = Draft::new(name, &context.settings);
        let (typed, hears) = self.asks("The context's name", window, cx);
        let mut _hears = vec![hears];
        let mut fields = Vec::new();
        // The first has the keyboard: it is asked last.
        for of in Text::ALL.into_iter().rev() {
            let (field, hears) = self.asks(of.asks(), window, cx);
            let text = draft.texts.get(&of).cloned().unwrap_or_default();
            field.update(cx, |it, cx| it.set_text(&text, cx));
            fields.insert(0, (of, field));
            _hears.push(hears);
        }
        let title = context.title().to_owned();
        let (asks_name, why, writes) = (false, None, None);
        let setting = Setting { draft, title, fields, typed, asks_name, why, _hears, writes };
        self.over = Some(Over::Setting(Box::new(setting)));
        cx.notify();
    }

    /// Tab, from one field to the next.
    pub fn next_setting(&mut self, is_back: bool, window: &mut Window, cx: &mut Cx<Self>) {
        let Some(Over::Setting(it)) = &self.over else { return };
        let shown = it.fields.len() + usize::from(it.asks_name);
        let fields: Vec<_> = it.all_fields().take(shown).cloned().collect();
        let has = fields.iter().position(|it| it.focus_handle(cx).is_focused(window));
        let next = match (has, is_back) {
            (None, _) => 0,
            (Some(at), true) => (at + shown - 1) % shown,
            (Some(at), false) => (at + 1) % shown,
        };
        window.focus(&fields[next].focus_handle(cx), cx);
    }

    pub fn save_setting(&mut self, window: &mut Window, cx: &mut Cx<Self>) {
        let writes = self.clusters.read(cx).writes.clone();
        let Some(Over::Setting(it)) = &mut self.over else { return };
        let Some(writes) = writes.filter(|_| it.writes.is_none()) else { return };
        let draft = it.taken(cx);
        it.why = draft.problem();
        cx.notify();
        if it.why.is_some() {
            return;
        }
        let now = self.clusters.read(cx).contexts.get(&draft.context);
        let now = now.map(|it| it.settings.clone());
        if now.is_some_and(|now| draft.loosens(&now)) && !it.asks_name {
            it.asks_name = true;
            return window.focus(&it.typed.focus_handle(cx), cx);
        }
        let typed = it.typed.read(cx).text().to_owned();
        let becomes = move |file: Option<&Value>| draft.written(file, &typed);
        let written = writes(CONTEXTS, Box::new(becomes), cx);
        it.writes = Some(cx.spawn_in(window, async move |this, cx| {
            let written = written.await.unwrap_or_else(|_| Err(UNWRITTEN.into()));
            let _ = this.update_in(cx, |this, window, cx| {
                let Some(Over::Setting(it)) = &mut this.over else { return };
                it.writes = None;
                match written {
                    Ok(()) => this.close_over(window, cx),
                    Err(why) => it.why = Some(why),
                }
                cx.notify();
            });
        }));
    }

    /// One setting is written, and only a failure is said.
    fn sets(&mut self, key: &'static str, becomes: Becomes, cx: &mut Cx<Self>) {
        let Some(writes) = self.clusters.read(cx).writes.clone() else {
            return self.say(NO_SETTINGS, cx);
        };
        let written = writes(key, becomes, cx);
        cx.spawn(async move |this, cx| {
            if let Err(why) = written.await.unwrap_or_else(|_| Err(UNWRITTEN.into())) {
                let _ = this.update(cx, |this, cx| this.say(why, cx));
            }
        })
        .detach();
    }

    pub fn pin_context(&mut self, name: String, is_pinned: bool, cx: &mut Cx<Self>) {
        self.sets(PINNED, Box::new(move |it| draft::pinned(it, &name, is_pinned)), cx);
    }

    pub fn is_favourite(&self, kind: &str, cx: &App) -> bool {
        self.clusters.read(cx).options().favourites.iter().any(|it| it == kind)
    }

    /// By its full name, as the setting has them.
    pub fn favour(&mut self, kind: String, cx: &mut Cx<Self>) {
        let is_one = !self.is_favourite(&kind, cx);
        self.sets(FAVOURITES, Box::new(move |it| draft::favourite(it, &kind, is_one)), cx);
    }

    /// The menu of a kind in the list of them.
    pub fn kind_menu(&self, kind: &str, cx: &Cx<Self>) -> Vec<Entry> {
        let words = match self.is_favourite(kind, cx) {
            true => "Remove from Favourites",
            false => "Add to Favourites",
        };
        let (this, kind) = (cx.weak_entity(), kind.to_owned());
        let item = MenuItem::new(words, move |_, cx| {
            let _ = this.update(cx, |it, cx| it.favour(kind.clone(), cx));
        });
        let no = self.clusters.read(cx).writes.is_none().then(|| NO_SETTINGS.into());
        vec![item.refused(no).into()]
    }

    pub fn hide_context(&mut self, name: String, is_hidden: bool, cx: &mut Cx<Self>) {
        self.sets(CONTEXTS, Box::new(move |it| draft::hidden(it, &name, is_hidden)), cx);
    }

    /// What may be done with a context in the list.
    pub fn context_menu(&self, name: &str, cx: &Cx<Self>) -> Vec<Entry> {
        let clusters = self.clusters.read(cx);
        let Some(context) = clusters.contexts.get(name) else { return Vec::new() };
        let no = clusters.writes.is_none().then(|| NO_SETTINGS.into());
        type Does = fn(&mut Page, String, &mut Window, &mut Cx<Page>);
        let item = |label: &'static str, does: Does| {
            let (this, name) = (cx.weak_entity(), name.to_owned());
            MenuItem::new(label, move |window, cx| {
                let _ = this.update(cx, |it, cx| does(it, name.clone(), window, cx));
            })
        };
        let pin = match clusters.options().pinned.iter().any(|it| it == name) {
            true => item("Unpin", |it, name, _, cx| it.pin_context(name, false, cx)),
            false => item("Pin to the Top", |it, name, _, cx| it.pin_context(name, true, cx)),
        };
        let hide = match context.settings.is_hidden {
            true => item("Show in the List", |it, name, _, cx| it.hide_context(name, false, cx)),
            false => item("Hide from the List", |it, name, _, cx| it.hide_context(name, true, cx)),
        };
        let terminal = item("Terminal in This Context", |it, name, window, cx| {
            it.ask_for_terminal(&name, window, cx);
        });
        let settings =
            item("Context Settings…", |it, name, window, cx| it.open_setting(&name, window, cx));
        vec![
            terminal.into(),
            Entry::Line,
            pin.refused(no.clone()).into(),
            hide.refused(no.clone()).into(),
            settings.refused(no).into(),
        ]
    }

    pub fn setting_drawn(&self, it: &Setting, cx: &mut Cx<Self>) -> Div {
        let theme = self.theme;
        let label = |words: &str| {
            let label = div().flex_none().w(px(150.0)).text_color(theme.text2);
            label.child(words.to_owned())
        };
        let line =
            |words: &str| div().flex_none().flex().items_center().gap(px(6.0)).child(label(words));
        let of = &it.draft;
        let class = [
            ("By its name", None),
            ("Production", Some(Class::Production)),
            ("Remote", Some(Class::Remote)),
            ("Local", Some(Class::Local)),
        ];
        let class = class.map(|(words, value)| {
            one_of("class", words, of.class == value, &theme)
                .on_click(cx.listener(move |this, _, _, cx| this.draws(cx, |it| it.class = value)))
        });
        let writable = [("Yes", None), ("Read-only", Some(false))].map(|(words, value)| {
            let is_on = (of.writable == Some(false)) == value.is_some();
            one_of("writable", words, is_on, &theme).on_click(
                cx.listener(move |this, _, _, cx| this.draws(cx, |it| it.writable = value)),
            )
        });
        let metrics = [
            ("Unset", None),
            ("Auto", Some(Metrics::Auto)),
            ("metrics-server", Some(Metrics::Server)),
            ("Prometheus", Some(Metrics::Prometheus)),
            ("None", Some(Metrics::Nothing)),
        ];
        let metrics = metrics.map(|(words, value)| {
            one_of("metrics", words, of.metrics == value, &theme).on_click(
                cx.listener(move |this, _, _, cx| this.draws(cx, |it| it.metrics = value)),
            )
        });
        let texts = it.fields.iter().map(|(of, field)| {
            line(of.title()).child(div().flex_1().min_w_0().child(field.clone()))
        });
        let small = || div().flex_none().text_size(px(11.0)).text_color(theme.text3);
        let red = || small().text_color(color(status::FAILED));
        let name = it.asks_name.then(|| {
            let says = format!(
                "{0} is taken for production. As another its changes want no name any more, and \
                 its page loses the red. Type {0} to save it so.",
                of.context
            );
            div().flex().flex_col().gap(px(4.0)).child(red().child(says)).child(it.typed.clone())
        });
        let title = div().flex_none().font_weight(FontWeight::SEMIBOLD);
        let save = push("Save", true, &theme)
            .debug_selector(|| "save the settings".into())
            .on_click(cx.listener(|this, _, window, cx| this.save_setting(window, cx)));
        let says = "Written into settings.json, where the rest of kubernetes.contexts is. \
                    Production is marked here alone, never guessed.";
        // In a low window the rows scroll, and what saves them stays.
        let rows = div()
            .id("rows")
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(line("Class").children(class))
            .child(line("Overterm may change it").children(writable))
            .child(line("Usage from").children(metrics))
            .children(texts);
        let foot = div().flex_none().flex().items_center().gap(px(8.0));
        div()
            .debug_selector(|| "setting".into())
            .flex()
            .flex_col()
            .min_h_0()
            .gap(px(8.0))
            .p(px(14.0))
            .child(title.child(format!("Settings of {}", it.title)))
            .child(rows)
            .children(name)
            .children(it.why.as_ref().map(|why| red().child(why.clone())))
            .child(foot.child(small().flex_1().min_w_0().child(says)).child(save))
    }

    fn draws(&mut self, cx: &mut Cx<Self>, does: impl FnOnce(&mut Draft)) {
        if let Some(Over::Setting(it)) = &mut self.over {
            does(&mut it.draft);
            (it.why, it.asks_name) = (None, false);
            cx.notify();
        }
    }
}

fn one_of(
    of: &'static str,
    words: &'static str,
    is_on: bool,
    theme: &ChromeTheme,
) -> gpui::Stateful<Div> {
    push(words, is_on, theme).aria_selected(is_on).debug_selector(move || format!("{of} {words}"))
}
