//! Finding words, with the bar for it, and going to a page by its number.

use gpui::{Context, Entity, Role, SharedString, Window, div, prelude::*, px};
use gpui_base::input::{Enter, Escape, Input, InputAccessibility, InputEvent, InputState};
use overterm_text::Query;

use super::search::Search;
use super::view::PagesView;
use super::words::Letter;
use crate::look::{control, edited, field_style};

pub(super) struct Finding {
    pub(super) field: Entity<InputState>,
    pub(super) search: Search,
    pub(super) _events: gpui::Subscription,
}

impl PagesView {
    // For the pictures of whole panes, which Windows' tests don't have.
    #[cfg(all(test, unix))]
    pub(crate) fn find_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.find(window, cx);
        let field = self.find.as_ref().map(|find| find.field.clone());
        if let Some(field) = field {
            field.update(cx, |field, cx| field.set_value(text.to_owned(), window, cx));
        }
        self.typed(cx);
    }

    pub(crate) fn find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.find.is_none() {
            let field = field("Find", Role::SearchInput, window, cx);
            let events = cx.subscribe(&field, |view, _, event, cx| {
                if let InputEvent::Change = event {
                    view.typed(cx);
                }
            });
            let search = Search::new(Query::default(), self.pages.len(), self.first_letter());
            self.find = Some(Finding { field, search, _events: events });
        }
        // A word or some; not what somebody chose to copy.
        let wanted = self.chosen_words().filter(|text| (1..=200).contains(&text.len()));
        let first = self.first_letter();
        let Some(find) = &self.find else { return };
        let text = find.field.update(cx, |field, cx| {
            if let Some(text) = wanted {
                field.set_value(text.replace('\n', " "), window, cx);
            }
            let end = field.text().len();
            field.set_selections(vec![(0..end, false)], cx);
            field.focus(window, cx);
            field.text().to_string()
        });
        let query = Query { text, ..find.search.query().clone() };
        self.look_for(query, Some(first), cx);
    }

    /// Looks for what is in the field by now.
    fn typed(&mut self, cx: &mut Context<Self>) {
        let Some(find) = &self.find else { return };
        let text = find.field.read(cx).text().to_string();
        let query = find.search.query();
        if query.text != text {
            self.look_for(Query { text, ..query.clone() }, None, cx);
        }
    }

    /// From a letter on, or from where it was looked for until now: letter after
    /// letter that somebody types, it is the same place.
    pub(super) fn look_for(&mut self, query: Query, from: Option<Letter>, cx: &mut Context<Self>) {
        let first = self.first_letter();
        let Some(find) = &mut self.find else { return };
        let origin = from.unwrap_or(find.search.origin);
        let origin = if origin.page < self.pages.len() { origin } else { first };
        find.search = Search::new(query, self.pages.len(), origin);
        self.advance(cx);
        cx.notify();
    }

    /// The first letter that is seen, or that is chosen.
    pub(super) fn first_letter(&self) -> Letter {
        match self.chosen {
            Some((from, to)) => from.min(to),
            None => Letter { page: self.place().spot([0.0, 0.0]).page, at: 0 },
        }
    }

    pub(super) fn toggle(&mut self, option: fn(&mut Query) -> &mut bool, cx: &mut Context<Self>) {
        let Some(find) = &self.find else { return };
        let mut query = find.search.query().clone();
        let option = option(&mut query);
        *option = !*option;
        self.look_for(query, None, cx);
    }

    pub(super) fn step(&mut self, is_next: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(find) = &mut self.find else { return self.find(window, cx) };
        find.search.step(is_next);
        self.show_match(cx);
    }

    pub(super) fn show_match(&mut self, cx: &mut Context<Self>) {
        let Some((page, letters)) = self.find.as_ref().and_then(|find| find.search.chosen()) else {
            return;
        };
        // One mark over another is neither.
        self.chosen = None;
        match self.library.get(page) {
            Some(words) => {
                if let Some(bar) = words.bars(&letters).first() {
                    self.change(|place| place.show(page, *bar), cx);
                }
            }
            // It went to make room for others, and is read again as it is seen.
            None => self.change(|place| place.go(page), cx),
        }
    }

    /// Its fields, where somebody types.
    pub fn typing_places(&self, cx: &gpui::App) -> Vec<gpui::Bounds<gpui::Pixels>> {
        let fields = self.find.as_ref().map(|find| &find.field).into_iter().chain(&self.number);
        fields.map(|field| field.read(cx).input_bounds()).collect()
    }

    /// Whether there was a bar to close. The match somebody is at is chosen
    /// then, to be copied.
    pub(super) fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let find = self.find.take();
        if let Some((page, letters)) = find.as_ref().and_then(|find| find.search.chosen()) {
            self.choose(page, letters);
        }
        let was_there = find.is_some() | self.number.take().is_some();
        if was_there {
            window.focus(&self.focus, cx);
            cx.notify();
        }
        was_there
    }

    pub(super) fn ask_number(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let number = field("Page", Role::TextInput, window, cx);
        number.update(cx, |field, cx| field.focus(window, cx));
        self.number = Some(number);
        cx.notify();
    }

    pub(super) fn go_to_number(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(field) = self.number.take() else { return };
        let page = field.read(cx).text().to_string().trim().parse::<usize>();
        window.focus(&self.focus, cx);
        if let Ok(page) = page {
            self.change(|place| place.go(page.saturating_sub(1)), cx);
        }
        cx.notify();
    }

    /// A row of its own: over the pages it would cover what was found in their
    /// first lines, which can't be moved down.
    pub(super) fn find_bar(&self, find: &Finding, cx: &mut Context<Self>) -> impl IntoElement {
        let look = self.look;
        find.field.update(cx, |field, _| field.set_editor_style(field_style(&look)));
        let search = &find.search;
        let count: SharedString = search.words().into();
        let one = |id: &'static str, title: &'static str, help: &'static str| {
            control(id, title).help(help)
        };
        let query = search.query();
        div()
            .id("find")
            .role(Role::Search)
            .flex_none()
            .flex()
            .items_center()
            .gap(px(4.))
            .px(px(12.))
            .py(px(5.))
            .border_b_1()
            .border_color(look.border)
            .bg(look.raised)
            .text_size(px(12.))
            .line_height(px(18.))
            .capture_action(cx.listener(|view, enter: &Enter, window, cx| {
                cx.stop_propagation();
                view.step(!enter.shift, window, cx);
            }))
            .capture_action(cx.listener(|view, _: &Escape, window, cx| {
                cx.stop_propagation();
                view.close_find(window, cx);
            }))
            .child(
                div()
                    .flex_1()
                    .min_w(px(80.))
                    .max_w(px(320.))
                    .overflow_hidden()
                    .map(|it| edited(it, false))
                    .child(Input::new(&find.field)),
            )
            .child(
                div()
                    .id("found")
                    .role(Role::Status)
                    .aria_label(count.clone())
                    .min_w(px(64.))
                    .text_color(if search.is_wrong() { look.text } else { look.dim })
                    .child(count),
            )
            .child(one("case", "Aa", "Match Case").on(query.match_case).press(
                &look,
                cx.listener(|view, _, _, cx| view.toggle(|query| &mut query.match_case, cx)),
            ))
            .child(one("pattern", ".*", "Regular Expression").on(query.regex).press(
                &look,
                cx.listener(|view, _, _, cx| view.toggle(|query| &mut query.regex, cx)),
            ))
            .child(
                one("previous", "↑", "Previous Match")
                    .press(&look, cx.listener(|view, _, window, cx| view.step(false, window, cx))),
            )
            .child(
                one("next", "↓", "Next Match")
                    .press(&look, cx.listener(|view, _, window, cx| view.step(true, window, cx))),
            )
            .child(one("close", "×", "Close").press(
                &look,
                cx.listener(|view, _, window, cx| {
                    view.close_find(window, cx);
                }),
            ))
    }
}

/// A field of one line, as the look has it once it is drawn.
fn field(
    label: &'static str,
    role: Role,
    window: &mut Window,
    cx: &mut Context<PagesView>,
) -> Entity<InputState> {
    cx.new(|cx| {
        let mut field = InputState::new(window, cx).placeholder(label).context_menu(false);
        field.set_accessibility(InputAccessibility::new(Some(role)).with_label(Some(label.into())));
        field
    })
}
