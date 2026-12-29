//! The lines of a log as they are drawn: which are let through, where the words are that
//! somebody looks for, and where the list of them stands.

use std::collections::HashSet;
use std::ops::{Range, RangeInclusive};
use std::rc::Rc;

use gpui::{
    AnyElement, FollowMode, HighlightStyle, Hsla, ListAlignment, ListHorizontalSizingBehavior,
    ListOffset, ListState, MouseButton, Pixels, Point, ScrollStrategy, SharedString, StyledText,
    UniformListScrollHandle, Window, combine_highlights, div, list, prelude::*, px, uniform_list,
};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use overterm_kube_detail::log::expression;
use overterm_logs::errors::{self, Entry, LIMIT};
use overterm_logs::feed::LogFeed;
use overterm_logs::line::{Level, LogLine, Stream};
use overterm_window::{ChromeTheme, color, status};
use regex::Regex;

use crate::detail::text;

/// Of a line that is longer than anybody reads, so much is drawn. Copying takes all of it.
pub const DRAWN: usize = 2_000;
/// So often the words that are looked for are marked in one line.
const MARKED: usize = 40;

/// The lines that are let through.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Least {
    #[default]
    All,
    Warnings,
    Errors,
}

impl Least {
    pub const ALL: [Self; 3] = [Self::All, Self::Warnings, Self::Errors];

    pub fn title(self) -> &'static str {
        match self {
            Self::All => "All Levels",
            Self::Warnings => "Warnings+",
            Self::Errors => "Errors",
        }
    }

    /// What a program writes to its error stream and gives no level counts as a warning.
    fn takes(self, line: &LogLine) -> bool {
        let unnamed = (line.stream == Stream::Stderr).then_some(Level::Warning);
        let level = line.level.or(unnamed);
        match self {
            Self::All => true,
            Self::Warnings => level.is_some_and(|it| it >= Level::Warning),
            Self::Errors => level.is_some_and(|it| it >= Level::Error),
        }
    }
}

/// What is looked for, and whether only the lines that have it are shown.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sought {
    pub words: String,
    pub is_expression: bool,
    /// The words are marked, and every line is shown.
    pub is_marked: bool,
    pub least: Least,
}

/// [`Sought`], made ready once for thousands of lines.
#[derive(Clone, Debug, Default)]
pub struct Takes {
    words: Option<Regex>,
    is_marked: bool,
    least: Least,
    /// It is to be an expression and isn't one: nothing is held back by it.
    pub is_wrong: bool,
}

impl Takes {
    pub fn new(sought: &Sought) -> Self {
        let is_there = !sought.words.is_empty();
        let words = match sought.is_expression {
            true => sought.words.clone(),
            false => regex::escape(&sought.words),
        };
        let words = is_there.then(|| expression(&words)).flatten();
        let is_wrong = is_there && words.is_none();
        Self { words, is_wrong, is_marked: sought.is_marked, least: sought.least }
    }

    pub fn takes(&self, line: &LogLine) -> bool {
        let Some(words) = self.words.as_ref().filter(|_| !self.is_marked) else {
            return self.least.takes(line);
        };
        let has = |text: &str| words.is_match(text);
        self.least.takes(line)
            && (has(&line.message)
                || line.source.as_deref().is_some_and(has)
                || line.fields.iter().any(|(key, value)| has(&format!("{key}={value}"))))
    }

    /// Where the words are to be marked.
    fn places(&self, text: &str) -> Vec<Range<usize>> {
        let words = self.words.as_ref().filter(|_| self.is_marked);
        let found = words.into_iter().flat_map(|it| it.find_iter(text).map(|it| it.range()));
        found.filter(|it| !it.is_empty()).take(MARKED).collect()
    }
}

pub struct Row {
    pub id: u64,
    time: SharedString,
    source: SharedString,
    level: Option<Level>,
    /// The message, then what else a line of JSON said.
    text: SharedString,
    message: usize,
}

impl Row {
    fn new(id: u64, line: &LogLine, zone: &TimeZone) -> Self {
        let time = line.timestamp.as_deref().map(|it| time(it, zone)).unwrap_or_default();
        let source = line.source.clone().unwrap_or_default();
        let mut text: String = line.message.chars().take(DRAWN).collect();
        let message = text.len();
        for (key, value) in &line.fields {
            if text.len() > DRAWN {
                break;
            }
            text += &format!("  {key}={}", value.chars().take(DRAWN).collect::<String>());
        }
        if text.contains(['\n', '\r', '\t']) {
            // Each is one byte, as what is put in its place.
            text = text.replace(['\n', '\r', '\t'], " ");
        }
        Self {
            id,
            time: time.into(),
            source: source.into(),
            level: line.level,
            text: text.into(),
            message,
        }
    }
}

/// `10:00:00.123`, of the day here.
pub fn time(stamp: &str, zone: &TimeZone) -> String {
    match stamp.parse::<Timestamp>() {
        Ok(at) => at.to_zoned_datetime(zone.clone()).strftime("%H:%M:%S%.3f").to_string(),
        Err(_) => stamp.to_owned(),
    }
}

/// Which lines a feed has: whose, how often it was emptied, the first, the newest and how
/// many. A feed says only the second itself.
type Lines = (u64, u64, Option<u64>, Option<u64>, usize);

/// How the lines are to be looked at.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    pub sought: Sought,
    /// The newest errors are listed.
    pub has_errors: bool,
    /// The newest line stands at the top, and there new ones are followed.
    pub is_newest_first: bool,
}

/// The lines that are let through, made anew only when there are others.
pub struct Picked {
    of: Option<(Lines, Shown)>,
    pub rows: Rc<Vec<Row>>,
    pub takes: Takes,
    /// The newest errors, where they are listed.
    pub errors: Vec<Entry>,
    widest: usize,
    /// Where lines go on sideways, and where they are laid under each other: only those that
    /// are as high as each other can be counted instead of measured.
    sideways: UniformListScrollHandle,
    wrapped: ListState,
    /// The lines that the person picked, by the first press and the last.
    chosen: Option<(u64, u64)>,
}

impl Default for Picked {
    fn default() -> Self {
        let wrapped = ListState::new(0, ListAlignment::Top, px(200.0));
        wrapped.set_follow_mode(FollowMode::Tail);
        Self {
            of: None,
            rows: Rc::default(),
            takes: Takes::default(),
            errors: Vec::new(),
            widest: 0,
            sideways: UniformListScrollHandle::default(),
            wrapped,
            chosen: None,
        }
    }
}

/// What is common to both at the front, after `gone` of the old, and at the end.
fn changed(old: &[u64], new: &[u64]) -> (usize, Range<usize>, usize) {
    let gone = old.iter().position(|it| Some(it) == new.first()).unwrap_or(0);
    let old = &old[gone..];
    let same = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let left = old[same..].iter().rev().zip(new[same..].iter().rev());
    let end = left.take_while(|(a, b)| a == b).count();
    (gone, same..old.len() - end, new.len() - end - same)
}

/// Which rows go, and how many come in their place, one change after the other.
fn changes(old: &[Row], new: &[Row], is_newest_first: bool) -> [(Range<usize>, usize); 2] {
    let ids = |rows: &[Row]| {
        let mut ids: Vec<_> = rows.iter().map(|it| it.id).collect();
        if is_newest_first {
            ids.reverse();
        }
        ids
    };
    let count = old.len();
    let (gone, old, new) = changed(&ids(old), &ids(new));
    if !is_newest_first {
        return [(0..gone, 0), (old, new)];
    }
    let left = count - gone;
    [(left..count, 0), (left - old.end..left - old.start, new)]
}

impl Picked {
    fn is_newest_first(&self) -> bool {
        self.of.as_ref().is_some_and(|it| it.1.is_newest_first)
    }

    /// The row at the top where lines go on sideways. GPUI says it to tests alone.
    fn top(&self) -> Option<usize> {
        let state = self.sideways.0.borrow();
        if let Some(goes) = state.deferred_scroll_to_item {
            return Some(goes.item_index);
        }
        let all = f32::from(state.last_item_size?.contents.height);
        let gone = -f32::from(state.base_handle.offset().y);
        let each = all / self.rows.len() as f32;
        (each > 0.0).then(|| (gone.max(0.0) / each) as usize)
    }

    fn is_at_top(&self) -> bool {
        self.sideways.0.borrow().base_handle.offset().y >= px(0.0)
    }

    /// Stays at the end for whoever is there, and at the same line for whoever reads above.
    pub fn turn(&mut self, feed: &LogFeed, begun: u64, shown: &Shown) {
        let ids = feed.ids();
        let lines =
            (begun, feed.revision(), ids.first().copied(), ids.iter().max().copied(), ids.len());
        let of = (lines, shown.clone());
        if self.of.as_ref() == Some(&of) {
            return;
        }
        if self.of.as_ref().is_none_or(|it| it.1.sought != shown.sought) {
            self.takes = Takes::new(&shown.sought);
        }
        let is_others = self.of.as_ref().is_none_or(|it| it.0.0 != begun);
        let (is_first, was_first) = (shown.is_newest_first, self.is_newest_first());
        let is_turned = is_first != was_first;
        let is_at_end = is_turned || self.is_at_end(false);
        let is_followed = is_turned || self.is_at_end(true);
        let top = self.top().and_then(|at| self.rows.get(at)).map(|it| it.id);
        let place = self.wrapped.logical_scroll_top();
        let wrapped_top = self.rows.get(place.item_ix).map(|it| it.id);
        let zone = TimeZone::system();
        let lines = feed.ids().iter().zip(feed.lines());
        let lines = lines.filter(|(_, line)| self.takes.takes(line));
        let mut rows: Vec<_> = lines.map(|(id, line)| Row::new(*id, line, &zone)).collect();
        if is_first {
            rows.reverse();
        }
        self.widest = text::widest(rows.iter().map(|it| it.text.len() + it.source.len()));
        let at = |id: Option<u64>| rows.iter().position(|it| Some(it.id) == id);
        if is_at_end {
            self.show_newest(is_first, false);
        } else if let Some(at) = at(top) {
            self.sideways.scroll_to_item_strict(at, ScrollStrategy::Top);
        }
        if is_others || is_turned {
            self.wrapped.reset(rows.len());
        } else {
            for (old, new) in changes(&self.rows, &rows, is_first) {
                self.wrapped.splice(old, new);
            }
        }
        if is_followed || is_others {
            self.show_newest(is_first, true);
        } else if let Some(at) = at(wrapped_top) {
            self.wrapped.scroll_to(ListOffset { item_ix: at, ..place });
        }
        self.errors = match shown.has_errors {
            true => errors::recent(feed.lines(), LIMIT),
            false => Vec::new(),
        };
        (self.rows, self.of) = (Rc::new(rows), Some(of));
    }

    pub fn is_at_end(&self, wraps: bool) -> bool {
        match (self.is_newest_first(), wraps) {
            (true, true) => {
                let top = self.wrapped.logical_scroll_top();
                top.item_ix == 0 && top.offset_in_item <= px(0.0)
            }
            (true, false) => self.is_at_top(),
            (false, true) => self.wrapped.is_following_tail(),
            (false, false) => self.sideways.is_scrolled_to_end().unwrap_or(true),
        }
    }

    /// To where the newest line is, and those that come are followed there.
    pub fn to_the_newest(&self) {
        let is_first = self.is_newest_first();
        self.show_newest(is_first, false);
        self.show_newest(is_first, true);
    }

    fn show_newest(&self, is_first: bool, wraps: bool) {
        match (is_first, wraps) {
            (true, true) => {
                self.wrapped.set_follow_mode(FollowMode::Normal);
                self.wrapped.scroll_to(ListOffset::default());
            }
            (true, false) => self.sideways.scroll_to_item_strict(0, ScrollStrategy::Top),
            (false, true) => self.wrapped.set_follow_mode(FollowMode::Tail),
            (false, false) => self.sideways.scroll_to_bottom(),
        }
    }

    /// A press on a line: with ⇧ as far as there, on the only one again none.
    pub fn choose(&mut self, id: u64, is_as_far: bool) {
        self.chosen = match self.chosen {
            Some((first, _)) if is_as_far => Some((first, id)),
            Some((first, last)) if first == last && first == id => None,
            _ => Some((id, id)),
        };
    }

    /// Where they are among what shows. None once one of the ends has gone.
    pub fn chosen(&self) -> Option<RangeInclusive<usize>> {
        let (first, last) = self.chosen?;
        let at = |id| self.rows.iter().position(|it| it.id == id);
        let (first, last) = (at(first)?, at(last)?);
        Some(first.min(last)..=first.max(last))
    }

    pub fn chosen_ids(&self) -> HashSet<u64> {
        self.chosen().map(|it| self.rows[it].iter().map(|it| it.id).collect()).unwrap_or_default()
    }

    #[cfg(test)]
    pub fn texts(&self) -> Vec<String> {
        self.rows.iter().map(|it| it.text.to_string()).collect()
    }
}

/// A source's color, the same each time and another than its neighbor's.
fn source_color(source: &str, is_dark: bool) -> Hsla {
    const HUES: [f32; 8] = [0.52, 0.77, 0.09, 0.93, 0.68, 0.37, 0.14, 0.59];
    let sum = source.chars().fold(0_u32, |sum, it| sum.wrapping_mul(31).wrapping_add(it as u32));
    let light = if is_dark { 0.68 } else { 0.38 };
    gpui::hsla(HUES[sum as usize % HUES.len()], 0.55, light, 1.0)
}

/// What opens the menu of a line, by its number.
pub type Asks = Rc<dyn Fn(u64, Point<Pixels>, &mut gpui::App)>;

/// What picks a line, by its number, or with ⇧ all as far as there.
pub type Picks = Rc<dyn Fn(u64, bool, &mut gpui::App)>;

/// How each line is drawn.
#[derive(Clone)]
struct Drawn {
    rows: Rc<Vec<Row>>,
    takes: Takes,
    theme: ChromeTheme,
    has_times: bool,
    wraps: bool,
    asks: Asks,
    picks: Picks,
    chosen: Option<RangeInclusive<usize>>,
}

impl Drawn {
    fn row(&self, at: usize) -> AnyElement {
        // The list may be a line behind.
        let Some(it) = self.rows.get(at) else { return div().into_any_element() };
        let theme = &self.theme;
        let ink = match it.level {
            Some(Level::Error | Level::Fatal) => color(status::FAILED),
            Some(Level::Warning) => theme.orange_text,
            Some(Level::Debug | Level::Trace) => theme.text3,
            _ => theme.text,
        };
        // The dim ink lets through what is under it, so it is the one underneath.
        let message = (0..it.message, text::inked(ink));
        let mark = HighlightStyle {
            color: Some(theme.text),
            background_color: Some(theme.accent.opacity(0.45)),
            ..HighlightStyle::default()
        };
        let marks = self.takes.places(&it.text).into_iter().map(|it| (it, mark));
        let inks: Vec<_> = combine_highlights([message], marks).collect();
        let words = StyledText::new(it.text.clone()).with_highlights(inks);
        let small = || div().flex_none();
        let line = match self.wraps {
            true => div().flex_1().min_w_0().whitespace_normal(),
            false => small(),
        };
        let (id, asks, picks) = (it.id, self.asks.clone(), self.picks.clone());
        let is_chosen = self.chosen.as_ref().is_some_and(|it| it.contains(&at));
        text::row()
            .when(is_chosen, |row| row.bg(theme.accent.opacity(0.2)))
            .on_mouse_down(MouseButton::Left, move |event, _, cx| {
                picks(id, event.modifiers.shift, cx);
            })
            .when(self.wraps, |row| row.h_auto().w_full().items_start())
            .flex()
            .gap(px(8.0))
            .on_mouse_down(MouseButton::Right, move |event, _, cx| {
                cx.stop_propagation();
                asks(id, event.position, cx);
            })
            .when(self.has_times && !it.time.is_empty(), |row| {
                row.child(small().text_color(theme.text3).child(it.time.clone()))
            })
            .when(!it.source.is_empty(), |row| {
                let ink = source_color(&it.source, theme.is_dark);
                row.child(small().text_color(ink).child(it.source.clone()))
            })
            .child(line.text_color(theme.text3).child(words))
            .into_any_element()
    }
}

pub fn drawn(
    picked: &Picked,
    has_times: bool,
    wraps: bool,
    (asks, picks): (Asks, Picks),
    theme: &ChromeTheme,
) -> AnyElement {
    let (rows, takes) = (picked.rows.clone(), picked.takes.clone());
    let chosen = picked.chosen();
    let drawn = Drawn { rows, takes, theme: *theme, has_times, wraps, asks, picks, chosen };
    if wraps {
        let draw = move |at: usize, _: &mut Window, _: &mut gpui::App| drawn.row(at);
        return list(picked.wrapped.clone(), draw).size_full().into_any_element();
    }
    let count = picked.rows.len();
    let draw = move |range: Range<usize>, _: &mut Window, _: &mut gpui::App| {
        range.map(|at| drawn.row(at)).collect::<Vec<_>>()
    };
    uniform_list("log", count, draw)
        .with_width_from_item(Some(picked.widest))
        .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
        .track_scroll(&picked.sideways)
        .size_full()
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use gpui::{Context, Render, TestAppContext, VisualTestContext, point};

    use super::*;

    fn takes(words: &str, is_expression: bool, is_marked: bool) -> Takes {
        let least = Least::All;
        Takes::new(&Sought { words: words.into(), is_expression, is_marked, least })
    }

    #[test]
    fn a_line_is_let_through_by_its_level_and_its_words() {
        let mut line = LogLine::new(None, None, "it Failed (twice)");
        line.fields = vec![("order".into(), "42".into())];
        assert!(!Least::Warnings.takes(&line) && Least::All.takes(&line));
        line.stream = Stream::Stderr;
        assert!(Least::Warnings.takes(&line) && !Least::Errors.takes(&line));
        line.level = Some(Level::Info);
        assert!(!Least::Warnings.takes(&line), "it said that it is none");
        line.level = Some(Level::Fatal);
        assert!(Least::Errors.takes(&line));
        let has = |words, is_expression| takes(words, is_expression, false).takes(&line);
        assert!(has("failed", false) && has("order=4", false) && !has("web", false));
        assert!(has("(twice)", false) && has("fail|web", true) && !has("^failed", true));
    }

    #[test]
    fn words_are_marked_and_what_is_no_expression_holds_nothing_back() {
        let line = LogLine::new(None, None, "É failed, failed");
        let marked = takes("FAILED", false, true);
        assert!(marked.takes(&LogLine::new(None, None, "another")));
        assert_eq!(marked.places(&line.message), [3..9, 11..17]);
        assert!(takes("failed", false, false).places(&line.message).is_empty());
        assert!(takes("x*", true, true).places(&line.message).is_empty());
        let wrong = takes("(", true, false);
        assert!(wrong.is_wrong && wrong.takes(&line));
        assert!(!takes("(", false, false).is_wrong);
    }

    #[test]
    fn a_time_is_of_the_day_and_what_isnt_one_stays() {
        let zone = TimeZone::fixed(jiff::tz::offset(3));
        assert_eq!(time("2026-10-27T10:00:07.123456789Z", &zone), "13:00:07.123");
        assert_eq!(time("2026-10-27T10:00:07Z", &zone), "13:00:07.000");
        assert_eq!(time("soon", &zone), "soon");
    }

    #[test]
    fn a_line_is_drawn_as_one_and_not_without_end() {
        let mut line = LogLine::new(None, None, &"é\n".repeat(DRAWN));
        line.fields = vec![("a".into(), "b".repeat(9_000)), ("c".into(), "d".into())];
        let row = Row::new(1, &line, &TimeZone::UTC);
        assert!(!row.text.contains('\n') && row.text.is_char_boundary(row.message));
        assert!(row.text.len() < DRAWN * 4);
    }

    #[test]
    fn lines_that_come_are_drawn_wherever_they_belong() {
        let line = |second: u8, words: &str| {
            LogLine::new(Some(&format!("2026-10-27T10:00:0{second}Z")), None, words)
        };
        let (mut feed, mut picked) = (LogFeed::new(), Picked::default());
        let all = Shown::default();
        picked.turn(&feed, 0, &all);
        feed.append(vec![line(2, "b")]);
        picked.turn(&feed, 0, &all);
        assert_eq!(picked.texts(), ["b"]);
        feed.merge(vec![line(1, "a")]);
        picked.turn(&feed, 0, &all);
        assert_eq!(picked.texts(), ["a", "b"]);
        assert_eq!(picked.wrapped.item_count(), 2);
        // Another's lines, though their numbers are the same.
        let mut other = LogFeed::new();
        other.append(vec![line(1, "x"), line(2, "y")]);
        picked.turn(&other, 1, &all);
        assert_eq!(picked.texts(), ["x", "y"]);
        let sought = Sought { words: "y".into(), ..Sought::default() };
        picked.turn(&other, 1, &Shown { sought, has_errors: true, ..Shown::default() });
        assert_eq!((picked.texts(), picked.errors.len()), (vec!["y".to_owned()], 0));
        assert_eq!(picked.wrapped.item_count(), 1);
    }

    #[test]
    fn only_the_lines_that_are_others_are_measured_again() {
        let of = changed;
        assert_eq!(of(&[1, 2, 3], &[2, 3, 4, 5]), (1, 2..2, 2));
        assert_eq!(of(&[1, 2, 3], &[1, 9, 2, 3]), (0, 1..1, 1));
        assert_eq!(of(&[1, 2, 3], &[]), (0, 0..3, 0));
        assert_eq!(of(&[], &[1]), (0, 0..0, 1));
        assert_eq!(of(&[1, 2], &[1, 2]), (0, 2..2, 0));
        assert_eq!(of(&[5, 6], &[1, 2, 5, 6]), (0, 0..0, 2));
        let row = |id: &u64| Row::new(*id, &LogLine::new(None, None, ""), &TimeZone::UTC);
        let rows = |ids: &[u64]| ids.iter().map(row).collect::<Vec<_>>();
        let of = changes(&rows(&[3, 2, 1]), &rows(&[5, 4, 3, 2]), true);
        assert_eq!(of, [(2..3, 0), (0..0, 2)], "the oldest goes, the new ones are on top");
        let of = changes(&rows(&[3, 2, 1]), &rows(&[3, 9, 2, 1]), true);
        assert_eq!(of, [(3..3, 0), (1..1, 1)]);
    }

    #[test]
    fn the_newest_may_be_on_top() {
        let line = |second: u8, words: &str| {
            LogLine::new(Some(&format!("2026-10-27T10:00:0{second}Z")), None, words)
        };
        let (mut feed, mut picked) = (LogFeed::new(), Picked::default());
        feed.append(vec![line(1, "a"), line(2, "b")]);
        picked.turn(&feed, 0, &Shown::default());
        let first = Shown { is_newest_first: true, ..Shown::default() };
        picked.turn(&feed, 0, &first);
        assert_eq!(picked.texts(), ["b", "a"]);
        assert!(picked.is_at_end(true) && !picked.wrapped.is_following_tail());
        feed.append(vec![line(3, "c")]);
        picked.turn(&feed, 0, &first);
        assert_eq!(
            (picked.texts(), picked.wrapped.item_count()),
            (vec!["c", "b", "a"].into_iter().map(str::to_owned).collect(), 3)
        );
        assert!(picked.is_at_end(true), "whoever is at the top sees it");
        // Who reads further down stays at the same line.
        picked.wrapped.scroll_to(ListOffset { item_ix: 1, offset_in_item: px(0.0) });
        feed.append(vec![line(4, "d")]);
        picked.turn(&feed, 0, &first);
        assert_eq!(picked.wrapped.logical_scroll_top().item_ix, 2);
        assert!(!picked.is_at_end(true));
        picked.to_the_newest();
        assert!(picked.is_at_end(true));
        picked.turn(&feed, 0, &Shown::default());
        assert_eq!(picked.texts(), ["a", "b", "c", "d"]);
        assert!(picked.wrapped.is_following_tail());
    }

    struct Log(Picked, LogFeed);

    impl Render for Log {
        fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            self.0.turn(&self.1, 0, &Shown::default());
            let theme = ChromeTheme::default();
            let does: (Asks, Picks) = (Rc::new(|_, _, _| {}), Rc::new(|_, _, _| {}));
            let lines = drawn(&self.0, false, false, does, &theme);
            div().size(window.viewport_size().width).child(lines)
        }
    }

    fn lines(range: Range<usize>) -> Vec<LogLine> {
        range.map(|at| LogLine::new(None, None, &format!("line {at}"))).collect()
    }

    #[gpui::test]
    fn who_reads_above_stays_there(cx: &mut TestAppContext) {
        let mut feed = LogFeed::new();
        feed.append(lines(1_000..2_000));
        let window = cx.add_window(|_, _| Log(Picked::default(), feed));
        let cx = &mut VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        let top = |cx: &mut VisualTestContext| {
            let text = |log: &mut Log| log.0.rows[log.0.top().unwrap()].text.to_string();
            window.update(cx, |log, _, _| text(log)).unwrap()
        };
        let adds = |older: bool, cx: &mut VisualTestContext| {
            let add = |log: &mut Log| match older {
                true => log.1.insert_older(lines(500..1_000), std::time::Instant::now()),
                false => log.1.append(lines(2_000..2_010)),
            };
            window.update(cx, |log, _, cx| (add(log), cx.notify()).1).unwrap();
            cx.run_until_parked();
        };
        window
            .update(cx, |log, _, cx| {
                let state = log.0.sideways.0.borrow();
                let each = state.last_item_size.unwrap().contents.height / 1_000.0;
                state.base_handle.set_offset(point(px(0.0), -(each * 300.5)));
                cx.notify();
            })
            .unwrap();
        cx.run_until_parked();
        assert_eq!(top(cx), "line 1300");
        adds(false, cx);
        assert_eq!(top(cx), "line 1300");
        adds(true, cx);
        assert_eq!(top(cx), "line 1300", "older ones came above it");
    }
}
