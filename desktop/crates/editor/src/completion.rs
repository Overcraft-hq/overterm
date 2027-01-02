//! Completion: what a word may become, from the file's language server and
//! from the words that are in the text already, in one list under the word.
//! The list never has the keyboard: the text goes on being typed, and only
//! the arrows, Return, Tab and Esc are the list's while it is there.

use std::cmp::Reverse;
use std::collections::HashSet;
use std::ops::Range;

use gpui::{
    AnyElement, App, Context, MouseButton, Role, ScrollHandle, ScrollStrategy, SharedString, Task,
    UniformListScrollHandle, Window, div, prelude::*, px, uniform_list,
};
use gpui_base::input::{Enter, Escape, IndentInline, MoveDown, MoveUp};
use overterm_lsp::{Completion, Completions, Fault};
use overterm_text::{Change, Edit, Kind, Rope, Splice};

use crate::bridge::{Since, moved};
use crate::keys;
use crate::knowing::Knower;
use crate::matching::{self, LONGEST_QUERY, Matcher, is_name};
use crate::note::Listed;
use crate::pane::EditorPane;
use crate::picker::{marked, raised};
use crate::popup::{Popup, child};
use crate::problems::on_a_line;
use crate::prose;

/// As many are seen at once, and as many are in the list at all.
const SEEN: usize = 10;
const SHOWN: usize = 200;
/// Of the text's own words, the nearest.
const WORDS: usize = 2_000;
/// Of what the server has: these are ranked in 5 ms at each letter.
const SERVED_AT_MOST: usize = 10_000;
/// What the server says is more to the point than a word that is there.
const SERVED: i32 = 8;
const ROW: f32 = 22.;
const WIDE: f32 = 440.;

pub(crate) struct Completing {
    /// Where the word begins that is to be completed.
    anchor: usize,
    served: Vec<Completion>,
    /// What was done to the text since the server was asked for these: their
    /// places are of the text as it was.
    since: Since,
    /// There are more than these for a longer word.
    is_incomplete: bool,
    /// The vault's, for a note: there is nothing else in the list then.
    listed: Option<Listed>,
    /// The text's own.
    words: Vec<Completion>,
    asking: Option<(Since, Task<()>)>,
    _reading: Option<Task<()>>,
    /// The list is there without a letter typed.
    is_open: bool,
    /// What follows is of the word as it is now.
    is_ranked: bool,
    shown: Vec<Shown>,
    chosen: usize,
    /// The person has gone to another than the first.
    has_chosen: bool,
    scroll: UniformListScrollHandle,
    reading: ScrollHandle,
}

struct Shown {
    is_served: bool,
    index: usize,
    letters: Vec<Range<usize>>,
}

/// Where the name that ends at `caret` begins; None when it is too long to be
/// one.
fn name_start(text: &Rope, caret: usize) -> Option<usize> {
    let mut start = caret;
    for char in text.slice(..caret).chars_at(caret).reversed().take(LONGEST_QUERY + 1) {
        if !is_name(char) {
            return Some(start);
        }
        start -= char.len_utf8();
    }
    (start == 0).then_some(start)
}

/// What a kind of the protocol's is called, and its colour in the text.
fn badge(kind: Option<u8>) -> (&'static str, &'static str) {
    match kind.unwrap_or_default() {
        2..=4 => ("fn", "function"),
        5 | 10 => ("fld", "variable.other.member"),
        6 => ("var", "variable"),
        7 | 22 | 25 => ("T", "type"),
        8 => ("I", "type"),
        9 => ("mod", "type"),
        13 => ("enum", "type"),
        14 => ("kw", "keyword"),
        15 => ("snip", ""),
        20 => ("case", "function"),
        21 => ("K", "constant"),
        _ => ("•", ""),
    }
}

/// The same in a whole word, for who hears it.
fn kind_name(kind: Option<u8>) -> &'static str {
    match kind.unwrap_or_default() {
        2 => "method",
        3 => "function",
        4 => "constructor",
        5 => "field",
        6 => "variable",
        7 => "class",
        8 => "interface",
        9 => "module",
        10 => "property",
        13 => "enum",
        14 => "keyword",
        15 => "snippet",
        20 => "enum member",
        21 => "constant",
        22 => "struct",
        25 => "type parameter",
        _ => "",
    }
}

impl Completing {
    /// Of a word that begins at `anchor`, with nothing for it yet.
    fn new(anchor: usize) -> Self {
        Self {
            anchor,
            served: Vec::new(),
            since: Since::default(),
            is_incomplete: false,
            listed: None,
            words: Vec::new(),
            asking: None,
            _reading: None,
            is_open: false,
            is_ranked: false,
            shown: Vec::new(),
            chosen: 0,
            has_chosen: false,
            scroll: UniformListScrollHandle::new(),
            reading: ScrollHandle::new(),
        }
    }

    /// All that the vault has, as it has them in order.
    fn list(&mut self, all: Vec<Completion>, listed: Listed) {
        let kept = self.shown.get(self.chosen).filter(|_| self.has_chosen);
        let kept = kept.map(|shown| self.item(shown).label.clone());
        (self.served, self.listed) = (all, Some(listed));
        let shown = |index| Shown { is_served: true, index, letters: Vec::new() };
        self.shown = (0..self.served.len()).map(shown).collect();
        let same = kept.and_then(|label| self.served.iter().position(|it| it.label == label));
        self.chosen = same.unwrap_or(0);
        self.has_chosen = same.is_some();
        self.is_ranked = true;
        self.show_chosen();
    }

    fn item(&self, shown: &Shown) -> &Completion {
        if shown.is_served { &self.served[shown.index] } else { &self.words[shown.index] }
    }

    /// Those that `typed` may become, the likeliest first.
    fn rank(&mut self, typed: &str) {
        let kept = self.shown.get(self.chosen).filter(|_| self.has_chosen);
        let kept = kept.map(|shown| self.item(shown).label.clone());
        let mut matcher = Matcher::new(typed);
        let mut found = Vec::new();
        for (index, item) in self.served.iter().enumerate() {
            let text = item.filter_text.as_ref().unwrap_or(&item.label);
            // After a dot there is nothing typed: all of them, as the server
            // has them in order.
            let score =
                if typed.is_empty() { self.is_open.then_some(0) } else { matcher.score(text) };
            if let Some(score) = score {
                found.push((score + SERVED, true, index));
            }
        }
        for (index, item) in self.words.iter().enumerate() {
            if !typed.is_empty()
                && item.label != typed
                && let Some(score) = matcher.score(&item.label)
            {
                found.push((score, false, index));
            }
        }
        let order = |&(score, is_served, index): &(i32, bool, usize)| {
            let item = if is_served { &self.served[index] } else { &self.words[index] };
            (Reverse(score), item.sort_text.as_ref().unwrap_or(&item.label))
        };
        found.sort_by(|a, b| order(a).cmp(&order(b)));
        found.truncate(SHOWN);
        let mut letters = |is_served: bool, index: usize| {
            let item = if is_served { &self.served[index] } else { &self.words[index] };
            let is_label = item.filter_text.as_ref().is_none_or(|text| *text == item.label);
            matcher.matched(&item.label).filter(|_| is_label).map_or(Vec::new(), |(_, at)| at)
        };
        self.shown = found
            .into_iter()
            .map(|(_, is_served, index)| Shown {
                is_served,
                index,
                letters: letters(is_served, index),
            })
            .collect();
        let same = kept
            .and_then(|label| self.shown.iter().position(|shown| self.item(shown).label == label));
        self.chosen = same.unwrap_or(0);
        self.has_chosen = same.is_some();
        self.is_ranked = true;
        self.show_chosen();
    }

    fn show_chosen(&self) {
        self.scroll.scroll_to_item(self.chosen, ScrollStrategy::Nearest);
        self.reading.set_offset(Default::default());
    }

    /// A word the server has too is the server's.
    fn leave_out_words(&mut self) {
        let theirs: HashSet<&str> = self.served.iter().map(|item| &*item.label).collect();
        self.words.retain(|word| !theirs.contains(&*word.label));
        self.is_ranked = false;
    }

    /// Round the ends.
    fn go(&mut self, down: bool) {
        let count = self.shown.len();
        self.chosen = (self.chosen + if down { 1 } else { count - 1 }) % count;
        self.has_chosen = true;
        self.show_chosen();
    }

    /// Each as "badge|label|detail", the one that is chosen with a `>`.
    #[cfg(test)]
    pub fn texts(&self) -> Vec<String> {
        let row = |(index, shown): (usize, &Shown)| {
            let item = self.item(shown);
            let badge = match &self.listed {
                Some(listed) => listed.badge,
                None if shown.is_served => badge(item.kind).0,
                None => "abc",
            };
            let mark = if index == self.chosen { ">" } else { "" };
            format!("{mark}{badge}|{}|{}", item.label, item.detail.as_deref().unwrap_or_default())
        };
        self.shown.iter().enumerate().map(row).collect()
    }
}

impl EditorPane {
    /// Whether a list comes up as one types; asked for, it always does.
    pub fn set_completions(&mut self, as_one_types: bool) {
        self.options.completions = as_one_types;
    }

    /// The caret where something is typed: the only one, in a text that is
    /// written to.
    pub(crate) fn typed_at(&self, cx: &App) -> Option<usize> {
        if self.is_line() || !self.can_edit() || !self.types() || self.composing.is_some() {
            return None;
        }
        match &self.standing(cx)[..] {
            [(place, _)] if place.is_empty() => Some(place.start),
            _ => None,
        }
    }

    /// `text` was typed, and is in the text.
    pub(crate) fn completion_hears(&mut self, text: &str, cx: &mut Context<Self>) {
        let Some(caret) = self.typed_at(cx) else { return self.dismiss_completion(cx) };
        if self.note.is_some() {
            return self.complete_note(cx);
        }
        if self.completed_word(cx).is_some() {
            // What an incomplete list has is for the shorter word.
            if self.completing.as_ref().is_some_and(|completing| completing.is_incomplete) {
                self.complete(false, None, cx);
            }
            return;
        }
        self.dismiss_completion(cx);
        let mut chars = text.chars();
        let (Some(typed), None) = (chars.next(), chars.next()) else { return };
        if self.service.server.as_ref().is_some_and(|server| server.opens_completion(typed)) {
            self.complete(false, Some(typed), cx);
            return;
        }
        let knows = self.options.knower.as_ref().filter(|_| self.service.server.is_none());
        if knows.is_some_and(|knower| knower.0.opens(typed)) {
            self.complete(true, Some(typed), cx);
            return;
        }
        if !self.options.completions || !is_name(typed) {
            return;
        }
        // Two letters in: a word, and not every key.
        let start = name_start(self.text(), caret);
        if start.is_some_and(|start| self.text().slice(start..caret).chars().nth(1).is_some()) {
            self.complete(false, None, cx);
        }
    }

    /// Who knows the text's words where no server does: set as the pane goes on, when what
    /// it knows comes later than the pane or is another's — a console's connection. What
    /// the last one offered goes with it.
    pub fn set_knower(&mut self, knower: Option<Knower>, cx: &mut Context<Self>) {
        self.options.knower = knower;
        self.hover = None;
        self.dismiss_completion(cx);
    }

    pub(crate) fn show_completions(
        &mut self,
        _: &keys::Complete,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.complete(true, None, cx);
    }

    /// Asks what the word at the caret may become. What is there for it
    /// already stays until the answer comes.
    fn complete(&mut self, by_hand: bool, typed: Option<char>, cx: &mut Context<Self>) {
        if self.note.is_some() {
            return self.complete_note(cx);
        }
        let start = |caret| Some((name_start(self.text(), caret)?, caret));
        let Some((anchor, caret)) = self.typed_at(cx).and_then(start) else { return };
        let kept = self.completing.take().filter(|completing| completing.anchor == anchor);
        let mut completing = kept.unwrap_or_else(|| {
            let text = self.text().clone();
            let read = cx.background_executor().spawn(async move {
                let word = |word: String| Completion {
                    text: word.clone(),
                    label: word,
                    ..Completion::default()
                };
                let words = matching::words(&text, caret);
                words.into_iter().take(WORDS).map(word).collect::<Vec<_>>()
            });
            let reading = cx.spawn(async move |pane, cx| {
                let words = read.await;
                let _ = pane.update(cx, |pane, cx| {
                    if let Some(completing) = &mut pane.completing {
                        completing.words = words;
                        completing.leave_out_words();
                        cx.notify();
                    }
                });
            });
            Completing { _reading: Some(reading), ..Completing::new(anchor) }
        });
        self.hover = None;
        completing.is_open |= by_hand;
        completing.is_ranked = false;
        completing.asking = self.service.server.as_ref().map(|server| {
            let answer = server.completions(caret, typed);
            let task = cx.spawn(async move |pane, cx| {
                let answer = answer.await;
                let _ = pane.update(cx, |pane, cx| pane.completions_came(answer, cx));
            });
            (Since::default(), task)
        });
        if completing.asking.is_none()
            && let Some(knower) = self.options.knower.clone()
        {
            let offers = knower.0.offers(self.text(), caret, cx);
            let is_incomplete = knower.0.is_incomplete();
            let task = cx.spawn(async move |pane, cx| {
                let items = offers.await;
                let answer = Ok(Completions { items, is_incomplete });
                let _ = pane.update(cx, |pane, cx| pane.completions_came(answer, cx));
            });
            completing.asking = Some((Since::default(), task));
        }
        self.completing = Some(completing);
        cx.notify();
    }

    /// What the vault has for what is typed in a note: a link, a heading, a tag, a
    /// property, a command. Never the text's words: two letters into each word of
    /// prose, a list would take the Return that ends the line.
    fn complete_note(&mut self, cx: &mut Context<Self>) {
        let Some((anchor, all, listed)) = self.note_offers(cx) else {
            return self.dismiss_completion(cx);
        };
        let kept = self.completing.take().filter(|it| it.anchor == anchor);
        let mut completing = kept.unwrap_or_else(|| Completing::new(anchor));
        completing.list(all, listed);
        self.hover = None;
        self.completing = Some(completing);
        cx.notify();
    }

    fn completions_came(&mut self, answer: Result<Completions, Fault>, cx: &mut Context<Self>) {
        let Some(completing) = &mut self.completing else { return };
        let Some((since, _)) = completing.asking.take() else { return };
        // Without an answer the words are what there is.
        let Ok(answer) = answer else { return };
        completing.served = answer.items;
        completing.served.truncate(SERVED_AT_MOST);
        completing.since = since;
        completing.is_incomplete = answer.is_incomplete;
        completing.is_open = true;
        completing.leave_out_words();
        cx.notify();
    }

    /// As if the server had answered so.
    #[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
    pub(crate) fn offer(&mut self, items: Vec<Completion>, cx: &mut Context<Self>) {
        let task = Task::ready(());
        self.completing.as_mut().expect("a word was typed").asking = Some((Since::default(), task));
        self.completions_came(Ok(Completions { items, is_incomplete: false }), cx);
    }

    pub(crate) fn dismiss_completion(&mut self, cx: &mut Context<Self>) {
        if self.completing.take().is_some() {
            cx.notify();
        }
    }

    /// The text changed under the list.
    pub(crate) fn completion_follows(&mut self, splices: &[Splice]) {
        let Some(completing) = &mut self.completing else { return };
        completing.anchor = moved(splices, completing.anchor, false);
        completing.since.push(splices);
        if let Some((since, _)) = &mut completing.asking {
            since.push(splices);
        }
        (completing.is_ranked, completing.is_open) = (false, false);
        completing.has_chosen = false;
    }

    /// The caret went elsewhere.
    pub(crate) fn completion_looks(&mut self, cx: &mut Context<Self>) {
        if let Some(completing) = &mut self.completing {
            completing.is_ranked = false;
            cx.notify();
        }
    }

    /// What is typed of the word there is a list for; None when the caret has
    /// left it.
    fn completed_word(&self, cx: &App) -> Option<String> {
        let (anchor, caret) = (self.completing.as_ref()?.anchor, self.typed_at(cx)?);
        if !(anchor..=anchor + 4 * LONGEST_QUERY).contains(&caret) {
            return None;
        }
        let typed = self.text().slice(anchor..caret);
        typed.chars().all(is_name).then(|| typed.to_string())
    }

    /// Whether a list is shown, for the word as it is now.
    pub(crate) fn completes(&mut self, cx: &mut Context<Self>) -> bool {
        if self.completing.as_ref().is_some_and(|it| !it.is_ranked && it.listed.is_some()) {
            self.relist(cx);
        }
        let Some(completing) = &self.completing else { return false };
        if completing.is_ranked {
            return !completing.shown.is_empty();
        }
        let typed = self.completed_word(cx);
        self.completing = self.completing.take().filter(|_| typed.is_some());
        let (Some(completing), Some(typed)) = (&mut self.completing, typed) else { return false };
        completing.rank(&typed);
        !completing.shown.is_empty()
    }

    /// What is offered at the caret now, by name.
    pub fn offered(&mut self, cx: &mut Context<Self>) -> Vec<String> {
        let is_shown = self.completes(cx);
        let Some(completing) = self.completing.as_ref().filter(|_| is_shown) else {
            return Vec::new();
        };
        completing.shown.iter().map(|it| completing.item(it).label.clone()).collect()
    }

    /// What the list shows, by name, as it was last drawn: for who describes the pane
    /// without changing it.
    pub fn shown_completions(&self) -> Vec<String> {
        let Some(completing) = self.completing.as_ref().filter(|it| it.is_ranked) else {
            return Vec::new();
        };
        completing.shown.iter().map(|it| completing.item(it).label.clone()).collect()
    }

    /// The text or the caret is another under the vault's list, which goes once the
    /// caret has left what it was for.
    fn relist(&mut self, cx: &mut Context<Self>) {
        let found = self.note_offers(cx);
        let mut kept = self.completing.take();
        if let (Some(completing), Some((anchor, all, listed))) = (&mut kept, found)
            && completing.anchor == anchor
        {
            completing.list(all, listed);
            self.completing = kept;
        }
    }

    /// Puts in what is chosen.
    fn accept_completion(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(completing) = self.completing.take() else { return };
        cx.notify();
        let Some(shown) = completing.shown.get(completing.chosen) else { return };
        let Some(caret) = self.typed_at(cx) else { return };
        let item = completing.item(shown);
        if let Some(listed) = &completing.listed {
            if let Some(edit) = listed.edit(self, shown.index, &item.text) {
                self.edit(edit, Kind::Command, window, cx);
            }
            return;
        }
        let place = match &item.replaces {
            // The server's, of the text it was asked about: what was typed
            // since is at its end.
            Some(place) => {
                let place = completing.since.carry(place);
                place.start.min(caret)..place.end.max(caret)
            }
            None => completing.anchor..caret,
        };
        let (text, at) =
            if item.is_snippet { matching::expand(&item.text) } else { (item.text.clone(), None) };
        let at = at.map_or(self.fitting(&text).len(), |at| self.fitting(&text[..at]).len());
        let text = self.fitting(&text).into_owned();

        // An import goes above; one that is over the word is none.
        let mut changes: Vec<Change> = item
            .also
            .iter()
            .map(|change| Change::new(completing.since.carry(&change.range), change.text.clone()))
            .filter(|change| change.range.end <= place.start || change.range.start >= place.end)
            .collect();
        changes.sort_by_key(|change| change.range.start);
        let mut end = 0;
        changes.retain(|change| {
            let is_apart = change.range.start >= end;
            end = end.max(change.range.end);
            is_apart
        });
        let index = changes.partition_point(|change| change.range.end <= place.start);
        let grown: isize = changes[..index]
            .iter()
            .map(|change| change.text.len() as isize - change.range.len() as isize)
            .sum();
        let caret = place.start.saturating_add_signed(grown) + at;
        for change in &mut changes {
            change.text = self.fitting(&change.text).into_owned();
        }
        changes.insert(index, Change::new(place, text));
        let caret = caret..caret;
        let edit = Edit { changes, selections: vec![caret] };
        self.edit(edit, Kind::Command, window, cx);
    }

    // The keys that are the list's while it is there

    pub(crate) fn move_in_completions(&mut self, down: bool, cx: &mut Context<Self>) -> bool {
        if !self.completes(cx) {
            return false;
        }
        if let Some(completing) = &mut self.completing {
            completing.go(down);
        }
        cx.notify();
        true
    }

    pub(crate) fn completion_up(&mut self, _: &MoveUp, _: &mut Window, cx: &mut Context<Self>) {
        if self.move_in_completions(false, cx) {
            cx.stop_propagation();
        }
    }

    pub(crate) fn completion_down(&mut self, _: &MoveDown, _: &mut Window, cx: &mut Context<Self>) {
        if self.move_in_completions(true, cx) {
            cx.stop_propagation();
        }
    }

    pub(crate) fn completion_enter(
        &mut self,
        enter: &Enter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !enter.shift && !enter.secondary && self.completes(cx) {
            cx.stop_propagation();
            self.accept_completion(window, cx);
        }
    }

    pub(crate) fn completion_tab(
        &mut self,
        _: &IndentInline,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.completes(cx) {
            cx.stop_propagation();
            self.accept_completion(window, cx);
        }
    }

    /// The last that came goes first.
    pub(crate) fn escape_popups(&mut self, _: &Escape, _: &mut Window, cx: &mut Context<Self>) {
        if self.completes(cx) {
            self.dismiss_completion(cx);
        } else if self.hover.is_some() {
            self.leave_hover(cx);
        } else if self.signing.is_some() {
            self.dismiss_signature(cx);
        } else {
            return;
        }
        cx.stop_propagation();
    }

    // What is seen

    pub(crate) fn completion_popup(&mut self, cx: &mut Context<Self>) -> Option<Popup> {
        if !self.completes(cx) {
            return None;
        }
        let at = self.pin(self.completing.as_ref()?.anchor, cx)?;
        let (completing, look) = (self.completing.as_ref()?, &self.look);
        let shown = completing.shown.get(completing.chosen)?;
        let item = completing.item(shown);
        let count = completing.shown.len();
        let detail = item.detail.clone().unwrap_or_default();
        let kind = if shown.is_served { kind_name(item.kind) } else { "word of the text" };
        let said = [&item.label, kind, &detail].into_iter().filter(|one| !one.is_empty());
        let said = said.collect::<Vec<_>>().join(", ");
        let said = format!("{said}, {} of {count}", completing.chosen + 1);

        let rows = uniform_list(
            "completions",
            count,
            cx.processor(|pane, range: Range<usize>, _, cx| {
                range.filter_map(|index| pane.completion_row(index, cx)).collect::<Vec<_>>()
            }),
        )
        .track_scroll(&completing.scroll)
        .flex_shrink_1()
        .min_h_0()
        .h(px(ROW * count.min(SEEN) as f32));
        let list = raised(look)
            .flex()
            .flex_col()
            .w(px(WIDE))
            .overflow_hidden()
            .rounded(px(6.))
            .py(px(3.))
            .child(
                div()
                    .id("completion-list")
                    .role(Role::ListBox)
                    .aria_label("Completions")
                    .flex()
                    .flex_col()
                    .min_h_0()
                    .child(rows),
            )
            .child(
                div()
                    .id("completion")
                    .role(Role::Status)
                    .aria_label(SharedString::from(said))
                    .flex_none()
                    .h(px(18.))
                    .px(px(8.))
                    .truncate()
                    .text_size(px(10.5))
                    .text_color(look.dim)
                    .child(SharedString::from(on_a_line(&detail))),
            );
        let about = item.documentation.as_deref().map(prose::blocks).unwrap_or_default();
        let beside = (!about.is_empty()).then(|| {
            let about = raised(look)
                .id("documentation")
                .w(px(380.))
                .overflow_y_scroll()
                .track_scroll(&completing.reading)
                .rounded(px(6.))
                .px(px(10.))
                .py(px(8.))
                .child(prose::drawn(&about, look));
            child(about, (380., 300.))
        });
        // The words are under the word.
        Some(Popup::new(at, child(list, (WIDE, f32::MAX))).before(px(44.)).beside(beside))
    }

    fn completion_row(&self, index: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (completing, look) = (self.completing.as_ref()?, &self.look);
        let shown = completing.shown.get(index)?;
        let item = completing.item(shown);
        let (badge, style) = match &completing.listed {
            Some(listed) => (listed.badge, "markup.link"),
            None if shown.is_served => badge(item.kind),
            None => ("abc", ""),
        };
        let color = look.syntax.get(style).and_then(|style| style.color).unwrap_or(look.dim);
        let is_chosen = index == completing.chosen;
        let detail = on_a_line(item.detail.as_deref().unwrap_or_default());
        let row = div()
            .id(index)
            .role(Role::ListBoxOption)
            .aria_label(SharedString::from(item.label.clone()))
            .aria_selected(is_chosen)
            .aria_position_in_set(index + 1)
            .aria_size_of_set(completing.shown.len())
            .flex()
            .items_center()
            .gap(px(8.))
            .w_full()
            .h(px(ROW))
            .px(px(8.))
            .when(is_chosen, |row| row.bg(look.selection))
            // The text keeps the keyboard.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_click(cx.listener(move |pane, _, window, cx| {
                if let Some(completing) = &mut pane.completing {
                    completing.chosen = index;
                }
                pane.accept_completion(window, cx);
            }))
            .child(div().flex_none().w(px(28.)).truncate().text_color(color).child(badge))
            .child(
                div()
                    .flex_none()
                    .max_w(px(280.))
                    .truncate()
                    .child(marked(item.label.clone().into(), &shown.letters)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_right()
                    .text_color(look.dim)
                    .child(SharedString::from(detail)),
            );
        Some(row.into_any_element())
    }
}
