//! Finding in the text: the bar, the matches marked, and the way from one to
//! the next. The text is searched beside the interface, all of it or whatever
//! was selected, and what was asked is let go of at the next key. Its second row
//! is `replacing.rs`.

use std::ops::Range;
use std::time::Duration;

use gpui::{
    AnyElement, App, AppContext as _, Context, Div, Entity, Focusable as _, MouseButton, Role,
    SharedString, Stateful, Subscription, Task, Toggled, Window, div, prelude::*, px,
};
use gpui_base::input::{
    Enter, Input, InputAccessibility, InputEvent, InputState, RangeDecoration,
    RangeDecorationCollection, RangeDecorationStyle,
};
use overterm_text::{Cancel, Finder, Query, Rope, Selection, Splice, position};

use crate::bridge::{Moved, Place, moved, sorted};
use crate::pane::EditorPane;
use crate::picker::{field_style, raised};
use crate::replacing::{self, Replacing};

/// More are counted as "100000+" and still gone through one by one.
const LIMIT: usize = 100_000;
/// The most that are marked at once: a screen has no room for more.
const MARKED: usize = 2_000;
/// After an edit, for the next key to come first.
const SETTLE: Duration = Duration::from_millis(120);

pub(crate) struct Search {
    pub(crate) field: Entity<InputState>,
    pub(crate) query: Query,
    /// What the pattern has wrong with it.
    error: Option<String>,
    /// The query's; None until it was looked for.
    pub(crate) finder: Option<Finder>,
    matches: Vec<Selection>,
    /// There are more than `matches`, past the last of them.
    more: bool,
    pub(crate) chosen: Option<Selection>,
    /// Only what is in one of these is looked for; in all of the text when
    /// there is none. In the text's order, and none touches the next.
    pub(crate) scope: Vec<Selection>,
    /// Lines that were selected when the bar was opened, or several places:
    /// what is found has taken the selection since.
    opened_on: Vec<Selection>,
    pub(crate) replacing: Option<Replacing>,
    /// Where the looking began: the first match is the one after it, however
    /// the query changes.
    origin: usize,
    looking: Option<Task<()>>,
    /// On the way to a match that wasn't counted.
    going: Option<Task<()>>,
    cancel: Cancel,
    marks: RangeDecorationCollection,
    marked: Option<Marked>,
    _events: Subscription,
}

/// What is marked in the view: which of the matches, the one in another
/// colour, and what is seen of the scope.
#[derive(PartialEq)]
struct Marked {
    matches: Range<usize>,
    chosen: Option<Selection>,
    scope: Vec<Selection>,
}

/// Those that touch are one, so that nothing is found in two of them.
fn joined(places: impl Iterator<Item = Selection>) -> Vec<Selection> {
    let mut all: Vec<Selection> = Vec::new();
    for place in places {
        match all.last_mut() {
            Some(last) if place.start <= last.end => last.end = last.end.max(place.end),
            _ => all.push(place),
        }
    }
    all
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

    fn wanted(&self, seen: &Range<usize>) -> Marked {
        let first = self.scope.partition_point(|one| one.end <= seen.start);
        let scope = self.scope[first..].iter().take_while(|one| one.start < seen.end);
        let scope = scope.map(|one| one.start.max(seen.start)..one.end.min(seen.end));
        Marked {
            matches: self.within(seen),
            chosen: self.chosen.clone(),
            scope: scope.filter(|one| !one.is_empty()).take(MARKED).collect(),
        }
    }

    /// Where it is looked.
    pub(crate) fn parts(&self, text: &Rope) -> Vec<Selection> {
        if self.scope.is_empty() {
            return std::iter::once(0..text.len()).collect();
        }
        self.scope.clone()
    }

    /// Of what is selected that in which something can be looked for: not what
    /// was found.
    fn to_look_in(&self, places: &[Place]) -> Vec<Selection> {
        let is_match = |place: &Selection| {
            let at = self.matches.binary_search_by_key(&place.start, |one| one.start);
            self.chosen.as_ref() == Some(place) || at.is_ok_and(|at| self.matches[at] == *place)
        };
        let places = sorted(places).into_iter();
        joined(places.filter(|place| !place.is_empty() && !is_match(place)))
    }
}

impl EditorPane {
    /// Opens the bar, or goes back to it, with what is selected to look for.
    pub fn find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_line() {
            return;
        }
        let is_new = self.search.is_none();
        if is_new {
            let field = cx.new(|cx| {
                let mut field = InputState::new(window, cx).placeholder("Find").context_menu(false);
                let label = Some("Find".into());
                field.set_accessibility(
                    InputAccessibility::new(Some(Role::SearchInput)).with_label(label),
                );
                field
            });
            let events = cx.subscribe(&field, |pane, _, event, cx| match event {
                InputEvent::Change => pane.query_changed(true, cx),
                // Enter comes as the action: once, however often it is
                // bound.
                InputEvent::PressEnter { .. } | InputEvent::Focus | InputEvent::Blur => {}
            });
            let marks = self
                .view
                .update(cx, |view, cx| view.create_range_decorations_collection(vec![], cx));
            self.search = Some(Search {
                field,
                query: Query { text: String::new(), ..self.looked_for.clone() },
                error: None,
                finder: None,
                matches: Vec::new(),
                more: false,
                chosen: None,
                scope: Vec::new(),
                opened_on: Vec::new(),
                replacing: None,
                origin: 0,
                looking: None,
                going: None,
                cancel: Cancel::default(),
                marks,
                marked: None,
                _events: events,
            });
        }
        let mut places = self.places(cx);
        let several = self.search.as_ref().map(|search| search.to_look_in(&places));
        let several = several.filter(|several| several.len() > 1);
        let selected = places.swap_remove(0).0;
        let text = self.text().slice(selected.clone());
        // A word or some; not what somebody selected to look at.
        let wanted = (1..=200).contains(&text.len()) && !text.chars().any(char::is_control);
        let wanted = wanted.then(|| text.to_string());
        let is_lines = text.chars().any(|char| char == '\n');
        let last = is_new.then(|| self.looked_for.text.clone()).filter(|last| !last.is_empty());
        let Some(search) = &mut self.search else { return };
        search.origin = selected.start;
        // A match is no new thing to look for: it may be a pattern's.
        let wanted = wanted.filter(|_| search.chosen.as_ref() != Some(&selected));
        // The last one is there to be looked for again, or typed over; nobody
        // asked yet to go to it.
        let goes = wanted.is_some() || last.is_none();
        if let Some(several) = several {
            search.opened_on = several;
        } else if is_lines {
            search.opened_on = std::iter::once(selected).collect();
        }
        let field = search.field.clone();
        if let Some(text) = wanted.or(last) {
            field.update(cx, |field, cx| field.set_value(text, window, cx));
        }
        replacing::focus(&field, window, cx);
        self.query_changed(goes, cx);
        cx.notify();
    }

    #[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
    pub(crate) fn look_for(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(search) = &self.search else { return };
        search.field.clone().update(cx, |field, cx| field.set_value(text.to_owned(), window, cx));
        self.query_changed(true, cx);
    }

    /// Whether there was a bar to close.
    pub(crate) fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(search) = self.search.take() else { return false };
        self.looked_for = search.query.clone();
        if let Some(replacing) = &search.replacing {
            self.replaced_with = replacing.text(cx);
        }
        search.marks.dispose(cx);
        window.focus(&self.view.focus_handle(cx), cx);
        cx.notify();
        true
    }

    fn query_changed(&mut self, goes: bool, cx: &mut Context<Self>) {
        let Some(search) = &mut self.search else { return };
        let text = search.field.read(cx).text().to_string();
        if text != search.query.text {
            search.query.text = text;
            search.finder = None;
            self.search_again(Duration::ZERO, goes, cx);
        }
    }

    /// Looks only in what is selected, or in all of the text again.
    pub(crate) fn toggle_scope(&mut self, cx: &mut Context<Self>) {
        let places = self.places(cx);
        let Some(search) = &mut self.search else { return };
        if std::mem::take(&mut search.scope).is_empty() {
            let selected = search.to_look_in(&places);
            if !selected.is_empty() {
                search.opened_on = selected;
            }
            search.scope.clone_from(&search.opened_on);
            let Some(first) = search.scope.first() else {
                return self.say("Select what to look in first", cx);
            };
            search.origin = first.start;
        }
        self.search_again(Duration::ZERO, true, cx);
    }

    pub(crate) fn toggle(&mut self, option: fn(&mut Query) -> &mut bool, cx: &mut Context<Self>) {
        let Some(search) = &mut self.search else { return };
        let option = option(&mut search.query);
        *option = !*option;
        search.finder = None;
        self.search_again(Duration::ZERO, true, cx);
    }

    /// Searches the text, or the scope. `goes` to the first match from where
    /// the looking began, or only counts them again.
    fn search_again(&mut self, after: Duration, goes: bool, cx: &mut Context<Self>) {
        let text = self.document.buffer().text().clone();
        let Some(search) = &mut self.search else { return };
        search.cancel.cancel();
        search.cancel = Cancel::default();
        let (query, cancel) = (search.query.clone(), search.cancel.clone());
        let parts = search.parts(&text);
        search.going = None;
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
                    let found = finder.find_in(&text, &parts, LIMIT, &cancel);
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
            self.show(vec![(place, false)], cx);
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
            // Past the one that is selected, or the one that starts here. One
            // of no letters is only known by having been chosen.
            let is_match = matches.binary_search_by_key(&active.start, |one| one.start).is_ok();
            let is_here = is_match && !active.is_empty() || search.chosen.as_ref() == Some(&active);
            let from = if is_here { active.start + 1 } else { active.start };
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
        let parts = search.parts(&text);
        let found = cx.background_executor().spawn(async move {
            let first =
                |parts: &[Selection]| finder.find_in(&text, parts, 1, &cancel).matches.pop();
            let ahead = parts.iter().filter(|one| one.end >= from);
            let ahead: Vec<_> = ahead.map(|one| one.start.max(from)..one.end).collect();
            first(&ahead).or_else(|| first(&parts))
        });
        search.going = Some(cx.spawn(async move |pane, cx| {
            let found = found.await;
            let _ = pane.update(cx, |pane, cx| {
                let Some(search) = &mut pane.search else { return };
                search.going = None;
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
            (new.end >= new.start && new.len() == place.len()).then_some(new)
        };
        let mut all = Moved::new(splices);
        search.matches = search.matches.iter().filter_map(|one| follow(&mut all, one)).collect();
        search.chosen =
            search.chosen.as_ref().and_then(|one| follow(&mut Moved::new(splices), one));
        search.origin = moved(splices, search.origin, false);
        // What is put in at its edges is in it.
        for places in [&mut search.scope, &mut search.opened_on] {
            let mut all = Moved::new(splices);
            let kept = places.iter().map(|place| {
                let start = all.go(place.start, false);
                start..all.go(place.end, true).max(start)
            });
            *places = joined(kept);
        }
        search.marked = None;
        self.search_again(SETTLE, false, cx);
    }

    /// Whether the marks in the view aren't those of what is seen.
    pub(crate) fn lacks_marks(&self, seen: &Range<usize>) -> bool {
        let search = self.search.as_ref();
        search.is_some_and(|search| search.marked.as_ref() != Some(&search.wanted(seen)))
    }

    pub(crate) fn mark(&mut self, seen: &Range<usize>, cx: &mut Context<Self>) {
        let Some(search) = &mut self.search else { return };
        let wanted = search.wanted(seen);
        if search.marked.as_ref() == Some(&wanted) {
            return;
        }
        let scope = wanted.scope.iter().map(|scope| {
            RangeDecoration::new(scope.clone())
                .with_style(RangeDecorationStyle::Fill)
                .with_color(self.look.text.opacity(0.07))
        });
        let marks = search.matches[wanted.matches.clone()].iter().map(|place| {
            let is_chosen = Some(place) == search.chosen.as_ref();
            RangeDecoration::new(place.clone())
                .with_style(RangeDecorationStyle::Fill)
                .with_color(if is_chosen { self.look.chosen } else { self.look.found })
        });
        search.marks.set(scope.chain(marks).collect(), cx);
        search.marked = Some(wanted);
    }

    /// The bar, over the text's top right corner.
    pub(crate) fn find_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let search = self.search.as_ref()?;
        let look = &self.look;
        search.field.update(cx, |field, _| {
            field.set_editor_style(field_style(look));
        });
        let count: SharedString = search.count().into();
        let switch = |id: &'static str, sign: &'static str, name: &'static str, is_on: bool| {
            self.button(id, sign, name)
                .aria_toggled(if is_on { Toggled::True } else { Toggled::False })
                .when(is_on, |button| button.bg(look.selection).text_color(look.text))
        };
        let query = &search.query;
        let options = [
            switch("case", "Aa", "Match Case", query.match_case).on_click(
                cx.listener(|pane, _, _, cx| pane.toggle(|query| &mut query.match_case, cx)),
            ),
            switch("words", "ab|", "Whole Words", query.whole_word).on_click(
                cx.listener(|pane, _, _, cx| pane.toggle(|query| &mut query.whole_word, cx)),
            ),
            switch("pattern", ".*", "Regular Expression", query.regex)
                .on_click(cx.listener(|pane, _, _, cx| pane.toggle(|query| &mut query.regex, cx))),
            switch("scope", "Sel", "Find in Selection", !search.scope.is_empty())
                .on_click(cx.listener(|pane, _, _, cx| pane.toggle_scope(cx))),
        ];
        let first = div()
            .flex()
            .items_center()
            .gap(px(4.))
            .child(div().w(px(replacing::ARROW)).flex_none().children(self.replacing_arrow(cx)))
            .child(div().w(px(replacing::FIELD)).overflow_hidden().child(Input::new(&search.field)))
            .child(
                div()
                    .id("found")
                    .role(Role::Status)
                    .aria_label(count.clone())
                    .min_w(px(64.))
                    .text_color(if search.error.is_some() { look.text } else { look.dim })
                    .child(count),
            )
            .children(options)
            .child(
                self.button("previous", "↑", "Previous Match")
                    .on_click(cx.listener(|pane, _, window, cx| pane.choose(false, window, cx))),
            )
            .child(
                self.button("next", "↓", "Next Match")
                    .on_click(cx.listener(|pane, _, window, cx| pane.choose(true, window, cx))),
            )
            .child(self.button("close", "×", "Close").on_click(cx.listener(
                |pane, _, window, cx| {
                    pane.close_find(window, cx);
                },
            )));
        Some(
            raised(look)
                .absolute()
                .top(px(8.))
                .right(px(18.))
                .flex()
                .flex_col()
                .gap(px(4.))
                .px(px(8.))
                .py(px(6.))
                .on_action(cx.listener(Self::escape))
                .on_action(cx.listener(Self::tab_in_bar))
                .on_action(cx.listener(Self::back_tab_in_bar))
                .on_action(cx.listener(|pane, enter: &Enter, window, cx| {
                    pane.enter_in_bar(enter.shift, window, cx);
                }))
                .child(first)
                .children(self.replacing_row(cx))
                .child(self.bar_place(cx))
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
