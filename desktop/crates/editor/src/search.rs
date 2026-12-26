//! Finding in the text: the bar, the matches marked, and the way from one to
//! the next. The text is searched beside the interface, all of it, and what
//! was asked is let go of at the next key.

use std::ops::Range;
use std::time::Duration;

use gpui::{
    AnyElement, App, AppContext as _, BoxShadow, Context, Div, Entity, Focusable as _, MouseButton,
    Role, SharedString, Stateful, Subscription, Task, Window, div, point, prelude::*, px,
};
use gpui_base::input::{
    Enter, Input, InputAccessibility, InputEditorStyle, InputEvent, InputState, RangeDecoration,
    RangeDecorationCollection, RangeDecorationStyle,
};
use overterm_text::{Cancel, Finder, Query, Selection, Splice, position};

use crate::bridge::{Moved, moved};
use crate::pane::EditorPane;

/// More are counted as "100000+" and still gone through one by one.
const LIMIT: usize = 100_000;
/// The most that are marked at once: a screen has no room for more.
const MARKED: usize = 2_000;
/// After an edit, for the next key to come first.
const SETTLE: Duration = Duration::from_millis(120);

pub(crate) struct Search {
    field: Entity<InputState>,
    query: Query,
    /// What the pattern has wrong with it.
    error: Option<String>,
    finder: Option<Finder>,
    matches: Vec<Selection>,
    /// There are more than `matches`, past the last of them.
    more: bool,
    chosen: Option<Selection>,
    /// Where the looking began: the first match is the one after it, however
    /// the query changes.
    origin: usize,
    looking: Option<Task<()>>,
    cancel: Cancel,
    marks: RangeDecorationCollection,
    /// What of `matches` is marked in the view, and which is another colour.
    marked: Option<(Range<usize>, Option<Selection>)>,
    _events: Subscription,
}

impl Drop for Search {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

impl Search {
    #[cfg(test)]
    pub fn places(&self) -> &[Selection] {
        &self.matches
    }

    #[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
    pub fn is_looking(&self) -> bool {
        self.looking.is_some()
    }

    /// Another look: they are drawn again.
    pub fn forget_marks(&mut self) {
        self.marked = None;
    }

    /// "3/12", "–/12" when none is chosen, "3/100000+" when there are more.
    pub fn count(&self) -> String {
        if self.query.text.is_empty() {
            return String::new();
        }
        if self.error.is_some() {
            return "Not a pattern".into();
        }
        let chosen = self.chosen.as_ref().and_then(|chosen| {
            self.matches.binary_search_by_key(&chosen.start, |one| one.start).ok()
        });
        let found = self.matches.len();
        match (chosen, found) {
            (None, 0) if self.looking.is_some() => "…".into(),
            (None, 0) => "No results".into(),
            (chosen, _) => {
                let chosen = chosen.map_or("–".into(), |index| (index + 1).to_string());
                format!("{chosen}/{found}{}", if self.more { "+" } else { "" })
            }
        }
    }

    /// The matches in `seen`, by their places in the list.
    fn within(&self, seen: &Range<usize>) -> Range<usize> {
        let first = self.matches.partition_point(|one| one.end <= seen.start);
        let last = self.matches.partition_point(|one| one.start < seen.end);
        first..last.clamp(first, first + MARKED)
    }
}

impl EditorPane {
    /// Opens the bar, or goes back to it, with what is selected to look for.
    pub fn find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_line() {
            return;
        }
        if self.search.is_none() {
            let field = cx.new(|cx| {
                let mut field = InputState::new(window, cx).placeholder("Find").context_menu(false);
                let label = Some("Find".into());
                field.set_accessibility(
                    InputAccessibility::new(Some(Role::SearchInput)).with_label(label),
                );
                field
            });
            let events = cx.subscribe(&field, |pane, _, event, cx| match event {
                InputEvent::Change => pane.query_changed(cx),
                // Enter comes as the action: once, however often it is
                // bound.
                InputEvent::PressEnter { .. } | InputEvent::Focus | InputEvent::Blur => {}
            });
            let marks = self
                .view
                .update(cx, |view, cx| view.create_range_decorations_collection(vec![], cx));
            self.search = Some(Search {
                field,
                query: Query::default(),
                error: None,
                finder: None,
                matches: Vec::new(),
                more: false,
                chosen: None,
                origin: 0,
                looking: None,
                cancel: Cancel::default(),
                marks,
                marked: None,
                _events: events,
            });
        }
        let selected = self.places(cx).swap_remove(0).0;
        let text = self.text().slice(selected.clone());
        // A word or some; not what somebody selected to look at.
        let wanted = (1..=200).contains(&text.len()) && !text.chars().any(char::is_control);
        let wanted = wanted.then(|| text.to_string());
        let Some(search) = &mut self.search else { return };
        search.origin = selected.start;
        search.field.update(cx, |field, cx| {
            if let Some(text) = wanted {
                field.set_value(text, window, cx);
            }
            let end = field.text().len();
            field.set_selections(vec![(0..end, false)], cx);
            field.focus(window, cx);
        });
        self.query_changed(cx);
        cx.notify();
    }

    #[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
    pub(crate) fn look_for(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(search) = &self.search else { return };
        search.field.clone().update(cx, |field, cx| field.set_value(text.to_owned(), window, cx));
        self.query_changed(cx);
    }

    /// Whether there was a bar to close.
    pub(crate) fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(search) = self.search.take() else { return false };
        search.marks.dispose(cx);
        window.focus(&self.view.focus_handle(cx), cx);
        cx.notify();
        true
    }

    fn query_changed(&mut self, cx: &mut Context<Self>) {
        let Some(search) = &mut self.search else { return };
        let text = search.field.read(cx).text().to_string();
        if text != search.query.text || search.finder.is_none() {
            search.query.text = text;
            self.search_again(Duration::ZERO, true, cx);
        }
    }

    pub(crate) fn toggle(&mut self, option: fn(&mut Query) -> &mut bool, cx: &mut Context<Self>) {
        let Some(search) = &mut self.search else { return };
        let option = option(&mut search.query);
        *option = !*option;
        self.search_again(Duration::ZERO, true, cx);
    }

    /// Searches the whole text. `goes` to the first match from where the
    /// looking began, or only counts them again.
    fn search_again(&mut self, after: Duration, goes: bool, cx: &mut Context<Self>) {
        let text = self.document.buffer().text().clone();
        let Some(search) = &mut self.search else { return };
        search.cancel.cancel();
        search.cancel = Cancel::default();
        let (query, cancel) = (search.query.clone(), search.cancel.clone());
        let executor = cx.background_executor().clone();
        let found = cx.background_executor().spawn(async move {
            if !after.is_zero() {
                executor.timer(after).await;
            }
            if cancel.is_cancelled() {
                return None;
            }
            let found = match Finder::new(&query) {
                Ok(Some(finder)) => {
                    let found = finder.find_all(&text, 0..text.len(), LIMIT, &cancel);
                    Ok(Some((finder, found)))
                }
                Ok(None) => Ok(None),
                Err(error) => Err(error),
            };
            (!cancel.is_cancelled()).then_some(found)
        });
        search.looking = Some(cx.spawn(async move |pane, cx| {
            let Some(found) = found.await else { return };
            let _ = pane.update(cx, |pane, cx| {
                let Some(search) = &mut pane.search else { return };
                (search.looking, search.error, search.finder) = (None, None, None);
                (search.matches, search.more, search.marked) = (Vec::new(), false, None);
                match found {
                    Ok(Some((finder, found))) => {
                        search.finder = Some(finder);
                        (search.matches, search.more) = (found.matches, found.stopped);
                    }
                    Ok(None) => search.chosen = None,
                    Err(error) => search.error = Some(error),
                }
                if goes {
                    let origin = search.origin;
                    let next = search.matches.partition_point(|one| one.start < origin);
                    let place = search.matches.get(next).or(search.matches.first()).cloned();
                    pane.go_to_match(place, cx);
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn go_to_match(&mut self, place: Option<Selection>, cx: &mut Context<Self>) {
        let Some(search) = &mut self.search else { return };
        search.chosen.clone_from(&place);
        search.marked = None;
        if let Some(place) = place {
            self.go(vec![(place, false)], cx);
        }
        cx.notify();
    }

    /// The next match from what is selected, or the one before it; round the
    /// end of the text.
    pub(crate) fn choose(&mut self, next: bool, _: &mut Window, cx: &mut Context<Self>) {
        let active = self.places(cx).swap_remove(0).0;
        let text = self.document.buffer().text().clone();
        let Some(search) = &mut self.search else { return };
        let matches = &search.matches;
        let at = if next {
            // Past the one that is selected, or the one that starts here.
            let is_match = matches.binary_search_by_key(&active.start, |one| one.start).is_ok();
            let from = if is_match && !active.is_empty() { active.start + 1 } else { active.start };
            matches.partition_point(|one| one.start < from)
        } else {
            matches.partition_point(|one| one.start < active.start).wrapping_sub(1)
        };
        let known = match (matches.get(at), next, search.more) {
            (Some(place), ..) => Some(place.clone()),
            (None, true, false) => matches.first().cloned(),
            (None, false, false) => matches.last().cloned(),
            // Before the first of more than were counted: the last counted.
            (None, false, true) => matches.last().cloned(),
            (None, true, true) => None,
        };
        if known.is_some() || matches.is_empty() {
            search.origin = known.as_ref().map_or(search.origin, |place| place.start);
            self.go_to_match(known, cx);
            return;
        }
        // Further than was counted: this one is looked for by itself.
        let Some(finder) = search.finder.clone() else { return };
        let cancel = search.cancel.clone();
        let from = active.end.max(active.start + 1);
        let found =
            cx.background_executor().spawn(async move { finder.find_next(&text, from, &cancel) });
        search.looking = Some(cx.spawn(async move |pane, cx| {
            let found = found.await;
            let _ = pane.update(cx, |pane, cx| {
                let Some(search) = &mut pane.search else { return };
                search.looking = None;
                search.origin = found.as_ref().map_or(search.origin, |place| place.start);
                pane.go_to_match(found, cx);
            });
        }));
    }

    /// The text changed: the matches go with it, and are looked for again.
    pub(crate) fn search_followed(&mut self, splices: &[Splice], cx: &mut Context<Self>) {
        let Some(search) = &mut self.search else { return };
        let follow = |moved: &mut Moved, place: &Selection| {
            let new = moved.go(place.start, true)..moved.go(place.end, false);
            // What was changed inside isn't a match until it is found again.
            (new.end > new.start && new.len() == place.len()).then_some(new)
        };
        let mut all = Moved::new(splices);
        search.matches = search.matches.iter().filter_map(|one| follow(&mut all, one)).collect();
        search.chosen =
            search.chosen.as_ref().and_then(|one| follow(&mut Moved::new(splices), one));
        search.origin = moved(splices, search.origin, false);
        search.marked = None;
        self.search_again(SETTLE, false, cx);
    }

    /// Whether the marks in the view aren't those of what is seen.
    pub(crate) fn lacks_marks(&self, seen: &Range<usize>) -> bool {
        self.search.as_ref().is_some_and(|search| {
            let wanted = (search.within(seen), search.chosen.clone());
            search.marked.as_ref() != Some(&wanted)
        })
    }

    pub(crate) fn mark(&mut self, seen: &Range<usize>, cx: &mut Context<Self>) {
        let Some(search) = &mut self.search else { return };
        let wanted = (search.within(seen), search.chosen.clone());
        if search.marked.as_ref() == Some(&wanted) {
            return;
        }
        let marks = search.matches[wanted.0.clone()].iter().map(|place| {
            let is_chosen = Some(place) == search.chosen.as_ref();
            RangeDecoration::new(place.clone())
                .with_style(RangeDecorationStyle::Fill)
                .with_color(if is_chosen { self.look.chosen } else { self.look.found })
        });
        search.marks.set(marks.collect(), cx);
        search.marked = Some(wanted);
    }

    /// The bar, over the text's top right corner.
    pub(crate) fn find_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let search = self.search.as_ref()?;
        let look = &self.look;
        search.field.update(cx, |field, _| {
            field.set_editor_style(InputEditorStyle {
                foreground: look.text,
                muted_foreground: look.dim,
                background: look.raised,
                selection: look.selection,
                caret: look.caret,
                ..Default::default()
            });
        });
        let count: SharedString = search.count().into();
        let switch = |id: &'static str, sign: &'static str, name: &'static str, is_on: bool| {
            self.button(id, sign, name)
                .aria_toggled(if is_on { gpui::Toggled::True } else { gpui::Toggled::False })
                .when(is_on, |button| button.bg(look.selection).text_color(look.text))
        };
        Some(
            div()
                .occlude()
                .absolute()
                .top(px(8.))
                .right(px(18.))
                .flex()
                .items_center()
                .gap(px(4.))
                .px(px(8.))
                .py(px(6.))
                .rounded(px(8.))
                .border_1()
                .border_color(look.border)
                .bg(look.raised)
                .shadow(vec![BoxShadow {
                    color: gpui::black().opacity(0.35),
                    offset: point(px(0.), px(4.)),
                    blur_radius: px(14.),
                    spread_radius: px(0.),
                    inset: false,
                }])
                .text_size(px(12.))
                .line_height(px(18.))
                .on_action(cx.listener(Self::escape))
                .on_action(cx.listener(|pane, enter: &Enter, window, cx| {
                    pane.choose(!enter.shift, window, cx);
                }))
                .child(div().w(px(200.)).overflow_hidden().child(Input::new(&search.field)))
                .child(
                    div()
                        .id("found")
                        .role(Role::Status)
                        .aria_label(count.clone())
                        .min_w(px(64.))
                        .text_color(if search.error.is_some() { look.text } else { look.dim })
                        .child(count),
                )
                .child(switch("case", "Aa", "Match Case", search.query.match_case).on_click(
                    cx.listener(|pane, _, _, cx| {
                        pane.toggle(|query| &mut query.match_case, cx);
                    }),
                ))
                .child(switch("pattern", ".*", "Regular Expression", search.query.regex).on_click(
                    cx.listener(|pane, _, _, cx| pane.toggle(|query| &mut query.regex, cx)),
                ))
                .child(
                    self.button("previous", "↑", "Previous Match").on_click(
                        cx.listener(|pane, _, window, cx| pane.choose(false, window, cx)),
                    ),
                )
                .child(
                    self.button("next", "↓", "Next Match")
                        .on_click(cx.listener(|pane, _, window, cx| pane.choose(true, window, cx))),
                )
                .child(self.button("close", "×", "Close").on_click(cx.listener(
                    |pane, _, window, cx| {
                        pane.close_find(window, cx);
                    },
                )))
                .into_any_element(),
        )
    }

    /// One that takes no keyboard from where it is.
    pub(crate) fn button(
        &self,
        id: &'static str,
        sign: impl Into<SharedString>,
        name: &'static str,
    ) -> Stateful<Div> {
        let (over, text) = (self.look.text.opacity(0.1), self.look.text);
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(name)
            .px(px(6.))
            .rounded(px(4.))
            .text_color(self.look.dim)
            .hover(move |style| style.bg(over).text_color(text))
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .child(sign.into())
    }

    /// What of the text is on the screen, in bytes; of a line that goes far
    /// past the window's sides only what is between them.
    pub(crate) fn seen(&self, cx: &App) -> Option<Range<usize>> {
        let view = self.view.read(cx);
        let (rows, text) = (view.visible_row_range()?, self.text());
        let (first, last) = (rows.start, rows.end.max(rows.start + 1) - 1);
        let mut seen = position::line_start(text, first)..position::line_start(text, last + 1);
        if seen.len() > crate::colors::LONG_LINE {
            let bounds = view.input_bounds();
            let start = view.index_for_mouse_position(bounds.origin).0;
            let end = view.index_for_mouse_position(bounds.bottom_right()).0;
            // Shorter lines between two long ones are out of it: they are
            // marked when the long ones are scrolled away.
            if start < end {
                seen = position::clamp(text, start.max(seen.start))
                    ..position::clamp(text, end.min(seen.end));
            }
        }
        Some(seen)
    }
}
