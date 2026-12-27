//! `:` over a page whose sections have names: a section by its name, then a
//! filter. `:images` goes to Images, `:containers status:running` there
//! filtered, `:/web` filters the section that is shown. What the filter says is
//! the page's own.

use gpui::accesskit::Role;
use gpui::{
    BoxShadow, Context, Entity, EventEmitter, FocusHandle, Focusable, FontWeight, KeyDownEvent,
    MouseDownEvent, Subscription, Window, black, div, font, prelude::*, px,
};
use overterm_field::{Field, FieldColors, FieldEvent};
use overterm_window::ChromeTheme;

/// One that can be gone to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place<S> {
    pub id: S,
    /// In small letters, one word.
    pub name: &'static str,
    pub title: &'static str,
    /// Other words for it. A name's singular is known without one.
    pub aliases: &'static [&'static str],
}

impl<S> Place<S> {
    fn words(&self) -> impl Iterator<Item = &'static str> {
        let one = self.name.strip_suffix('s').filter(|it| it.len() > 1);
        std::iter::once(self.name).chain(one).chain(self.aliases.iter().copied())
    }
}

/// What was asked for: a section (none: the one shown), a filter (none: as it is).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command<S> {
    pub section: Option<S>,
    pub filter: Option<String>,
}

fn line(text: &str) -> &str {
    let text = text.trim();
    text.strip_prefix(':').unwrap_or(text).trim_start()
}

/// The section's word while it is typed, and no more once something follows it.
fn word(text: &str) -> Option<String> {
    let typed = text.strip_prefix(':').unwrap_or(text);
    let is_word = !typed.starts_with('/') && !typed.contains(char::is_whitespace);
    is_word.then(|| typed.to_lowercase())
}

/// Which sections the word may become: those it names, those it begins, those
/// that have it somewhere.
fn found<S>(places: &[Place<S>], text: &str) -> Vec<usize> {
    let Some(word) = word(text) else { return Vec::new() };
    let rank = |place: &Place<S>| {
        let of = |has: &dyn Fn(&str) -> bool| place.words().any(has);
        [of(&|it| it == word), of(&|it| it.starts_with(&word)), of(&|it| it.contains(&word))]
            .into_iter()
            .position(|it| it)
            .map(|it| if word.is_empty() { 0 } else { it })
    };
    let ranks = places.iter().enumerate().filter_map(|(at, it)| Some((rank(it)?, at)));
    let mut ranks: Vec<_> = ranks.collect();
    ranks.sort_unstable();
    ranks.into_iter().map(|(_, at)| at).collect()
}

/// What it says; `Err` with the word that names no section, or with none.
fn read<S: Copy>(places: &[Place<S>], text: &str) -> Result<Command<S>, Option<String>> {
    let line = line(text);
    if let Some(filter) = line.strip_prefix('/') {
        return Ok(Command { section: None, filter: Some(filter.trim().to_owned()) });
    }
    let (first, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
    if first.is_empty() {
        return Err(None);
    }
    let name = first.to_lowercase();
    let place = places.iter().find(|it| it.words().any(|word| word == name));
    let place = place.ok_or_else(|| Some(first.to_owned()))?;
    let rest = rest.trim_start();
    let filter = rest.strip_prefix('/').unwrap_or(rest).trim();
    let filter = (!filter.is_empty()).then(|| filter.to_owned());
    Ok(Command { section: Some(place.id), filter })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BarEvent<S> {
    Asked(Command<S>),
    Closed,
    /// The clipboard is the page's to see to, for [`Bar::field`].
    Field(FieldEvent),
}

/// The card with the line and the sections it may name. The page draws it over
/// itself, and closes it on both of the first two events.
pub struct Bar<S: 'static> {
    places: &'static [Place<S>],
    theme: ChromeTheme,
    field: Entity<Field>,
    /// Which of those found Tab and Return take.
    at: usize,
    /// Why the last Return did nothing.
    problem: Option<String>,
    _hearing: Subscription,
}

impl<S: Copy + 'static> EventEmitter<BarEvent<S>> for Bar<S> {}

impl<S: Copy + 'static> Focusable for Bar<S> {
    fn focus_handle(&self, cx: &gpui::App) -> FocusHandle {
        self.field.focus_handle(cx)
    }
}

impl<S: Copy + 'static> Bar<S> {
    /// `hint`: what it is for, as long as nothing is typed.
    pub fn new(
        places: &'static [Place<S>],
        hint: &'static str,
        theme: &ChromeTheme,
        cx: &mut Context<Self>,
    ) -> Self {
        let field = cx.new(|cx| Field::new(hint, cx));
        let hearing = cx.subscribe(&field, |this, _, event, cx| match event {
            FieldEvent::Changed => {
                (this.at, this.problem) = (0, None);
                cx.notify();
            }
            FieldEvent::Entered(_) => this.run(cx),
            FieldEvent::Escaped => cx.emit(BarEvent::Closed),
            FieldEvent::Copied(_) | FieldEvent::Pasted => cx.emit(BarEvent::Field(event.clone())),
        });
        let mut this =
            Self { places, theme: *theme, field, at: 0, problem: None, _hearing: hearing };
        this.apply(theme, cx);
        this
    }

    pub fn apply(&mut self, theme: &ChromeTheme, cx: &mut Context<Self>) {
        self.theme = *theme;
        let selection = theme.accent.opacity(0.4);
        let colors = FieldColors { text: theme.text, dim: theme.text3, selection };
        self.field.update(cx, |it, _| it.colors = colors);
        cx.notify();
    }

    pub fn field(&self) -> &Entity<Field> {
        &self.field
    }

    /// Why it did nothing.
    pub fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    fn found(&self, cx: &Context<Self>) -> Vec<usize> {
        found(self.places, self.field.read(cx).text())
    }

    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let count = self.found(cx).len().cast_signed();
        if count > 0 {
            self.at = (self.at.cast_signed() + by).rem_euclid(count).cast_unsigned();
            cx.notify();
        }
    }

    /// The word becomes the section's name, with room for a filter.
    fn complete(&mut self, cx: &mut Context<Self>) {
        let Some(at) = self.found(cx).get(self.at).copied() else { return };
        let text = format!("{} ", self.places[at].name);
        self.field.update(cx, |it, cx| it.set_text(&text, cx));
        (self.at, self.problem) = (0, None);
        cx.notify();
    }

    fn run(&mut self, cx: &mut Context<Self>) {
        let text = self.field.read(cx).text().to_owned();
        // One that isn't whole yet is the one that is marked.
        if word(&text).is_some_and(|it| !it.is_empty()) && read(self.places, &text).is_err() {
            self.complete(cx);
        }
        match read(self.places, self.field.read(cx).text()) {
            Ok(command) => cx.emit(BarEvent::Asked(command)),
            Err(first) => {
                let names: Vec<_> = self.places.iter().map(|it| it.name).collect();
                let names = names.join(", ");
                self.problem = first.map(|it| format!("No section called {it} — {names}"));
                cx.notify();
            }
        }
    }

    /// Before the field, whose arrows would walk in what is typed.
    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // An input method has its own list to walk.
        if self.field.read(cx).is_composing() {
            return;
        }
        match event.keystroke.key.as_str() {
            "up" => self.step(-1, cx),
            "down" => self.step(1, cx),
            "tab" => self.complete(cx),
            _ => return,
        }
        window.prevent_default();
        cx.stop_propagation();
    }
}

impl<S: Copy + 'static> Render for Bar<S> {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let found = self.found(cx);
        let rows = found.iter().enumerate().map(|(at, place)| {
            let (place, is_it) = (&self.places[*place], at == self.at);
            div()
                .id(place.name)
                .role(Role::ListBoxOption)
                .aria_label(format!("{}, {}", place.name, place.title))
                .aria_selected(is_it)
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .h(px(26.0))
                .px(px(10.0))
                .rounded(px(7.0))
                .when(is_it, |it| it.bg(theme.row_selected))
                .child(div().font(font(overterm_fonts::TEXT)).child(place.name))
                .child(div().text_size(px(11.0)).text_color(theme.text3).child(place.title))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.at = at;
                    this.complete(cx);
                }))
        });
        let rows: Vec<_> = rows.collect();
        let part = || div().flex_none().border_t_1().border_color(theme.border);
        let sign = div()
            .font(font(overterm_fonts::TEXT))
            .font_weight(FontWeight::SEMIBOLD)
            .text_size(px(15.0))
            .text_color(theme.accent_text)
            .child(":");
        let typed = div().flex().flex_none().items_center().gap(px(6.0)).h(px(42.0)).px(px(14.0));
        let typed = typed.child(sign).child(div().flex_1().min_w_0().child(self.field.clone()));
        let problem = self.problem.clone().map(|it| {
            let said = part().px(px(14.0)).py(px(6.0)).text_size(px(11.5));
            said.text_color(theme.orange_text).child(it)
        });
        let list = (!rows.is_empty()).then(|| {
            let list = part().id("sections").role(Role::ListBox).p(px(6.0));
            list.flex().flex_col().gap(px(1.0)).children(rows)
        });
        let shadow = BoxShadow::new(px(0.), px(8.), black().opacity(0.35)).blur_radius(px(20.));
        let card = div()
            .id("command")
            .role(Role::Dialog)
            .aria_label("Go to a section")
            .occlude()
            .flex()
            .flex_col()
            .w(px(440.0))
            .max_w_full()
            .rounded(px(12.0))
            .overflow_hidden()
            .bg(theme.menu)
            .border_1()
            .border_color(theme.menu_edge)
            .shadow(vec![shadow])
            .text_color(theme.text)
            .text_size(px(12.5))
            .child(typed)
            .children(problem)
            .children(list)
            .on_any_mouse_down(|_, _, cx| cx.stop_propagation());
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .flex()
            .flex_col()
            .items_center()
            .pt(px(60.0))
            .px(px(20.0))
            .capture_key_down(cx.listener(Self::key))
            .on_any_mouse_down(cx.listener(|_, _: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                cx.emit(BarEvent::Closed);
            }))
            .child(card)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLACES: [Place<u8>; 3] = [
        Place { id: 1, name: "processes", title: "Processes", aliases: &["process"] },
        Place { id: 2, name: "volumes", title: "Volumes", aliases: &[] },
        Place { id: 3, name: "leftbehind", title: "Left Behind", aliases: &["left"] },
    ];

    #[test]
    fn a_word_finds_the_sections_it_may_become() {
        let names = |text: &str| {
            found(&PLACES, text).into_iter().map(|it| PLACES[it].name).collect::<Vec<_>>()
        };
        assert_eq!(names(""), ["processes", "volumes", "leftbehind"]);
        assert_eq!(names(":VOL"), ["volumes"]);
        assert_eq!(names("e"), ["processes", "volumes", "leftbehind"]);
        assert_eq!(names("le"), ["leftbehind"]);
        // One that begins with it comes before one that has it inside.
        assert_eq!(names("l"), ["leftbehind", "volumes"]);
        for none in ["left ", "/left", "nothing"] {
            assert_eq!(names(none), [""; 0], "{none:?}");
        }
    }

    #[test]
    fn a_line_names_a_section_and_a_filter() {
        let said = |text: &str| {
            let read = read(&PLACES, text).unwrap();
            (read.section, read.filter)
        };
        let filter = |it: &str| Some(it.to_owned());
        assert_eq!(said("volumes"), (Some(2), None));
        assert_eq!(said(": Volume  name:a b "), (Some(2), filter("name:a b")));
        assert_eq!(said("left /node"), (Some(3), filter("node")));
        assert_eq!(said(":/ node"), (None, filter("node")));
        // An empty one takes the filter away.
        assert_eq!(said("/"), (None, filter("")));
        assert_eq!(read(&PLACES, "pods x"), Err(Some("pods".into())));
        assert_eq!(read(&PLACES, " : "), Err(None));
    }
}
