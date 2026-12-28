//! A pod's log, or all of those an object selects, merged.

use std::ops::Range;
use std::rc::Rc;

use gpui::{
    AnyElement, Context, Div, Entity, FontWeight, Hsla, ListHorizontalSizingBehavior,
    ScrollStrategy, SharedString, StyledText, UniformListScrollHandle, Window, div, prelude::*, px,
    uniform_list,
};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use overterm_field::{Field, FieldEvent};
use overterm_kube_detail::detail::Logs;
use overterm_kube_detail::log::{Reading, Role, Since, file_name};
use overterm_logs::feed::LogFeed;
use overterm_logs::line::{Level, LogLine, Stream};
use overterm_window::{ChromeTheme, Entry, Icon, MenuItem, button, color, push, status, tip};

use super::text;
use super::view::{alone, bar};
use crate::page::Page;

/// Of a line that is longer than anybody reads, so much is drawn. Copying takes all of it.
const DRAWN: usize = 2_000;

/// The lines that are let through.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Least {
    #[default]
    All,
    Warnings,
    Errors,
}

impl Least {
    const ALL: [Self; 3] = [Self::All, Self::Warnings, Self::Errors];

    fn title(self) -> &'static str {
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

/// How logs are looked at in this window, whosever they are.
pub struct LogLook {
    pub since: Since,
    pub least: Least,
    pub has_times: bool,
    pub filters: Entity<Field>,
}

impl LogLook {
    pub fn new(filters: Entity<Field>) -> Self {
        Self { since: Since::All, least: Least::All, has_times: true, filters }
    }
}

struct Row {
    id: u64,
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
fn time(stamp: &str, zone: &TimeZone) -> String {
    match stamp.parse::<Timestamp>() {
        Ok(at) => at.to_zoned_datetime(zone.clone()).strftime("%H:%M:%S%.3f").to_string(),
        Err(_) => stamp.to_owned(),
    }
}

/// Whether what is typed is somewhere in it, whatever the case.
fn matches(line: &LogLine, needle: &str) -> bool {
    let has = |text: &str| text.to_lowercase().contains(needle);
    needle.is_empty()
        || has(&line.message)
        || line.source.as_deref().is_some_and(has)
        || line.fields.iter().any(|(key, value)| has(&format!("{key}={value}")))
}

fn takes(line: &LogLine, needle: &str, least: Least) -> bool {
    least.takes(line) && matches(line, needle)
}

/// Which lines a feed has: whose, how often it was emptied, the first, the newest and how
/// many. A feed says only the second itself.
type Lines = (u64, u64, Option<u64>, Option<u64>, usize);

/// The lines that are let through, made anew only when there are others.
#[derive(Default)]
pub struct Picked {
    of: Option<(Lines, Least, String)>,
    rows: Rc<Vec<Row>>,
    widest: usize,
    scroll: UniformListScrollHandle,
}

impl Picked {
    /// Stays at the end for whoever is there, and at the same line for whoever reads above.
    fn turn(&mut self, feed: &LogFeed, begun: u64, needle: &str, least: Least) {
        let ids = feed.ids();
        let lines =
            (begun, feed.revision(), ids.first().copied(), ids.iter().max().copied(), ids.len());
        let of = (lines, least, needle.to_owned());
        if self.of.as_ref() == Some(&of) {
            return;
        }
        let is_at_end = self.scroll.is_scrolled_to_end().unwrap_or(true);
        let top = self.top().and_then(|at| self.rows.get(at)).map(|it| it.id);
        let zone = TimeZone::system();
        let lines = feed.ids().iter().zip(feed.lines());
        let lines = lines.filter(|(_, line)| takes(line, needle, least));
        let rows: Vec<_> = lines.map(|(id, line)| Row::new(*id, line, &zone)).collect();
        self.widest = text::widest(rows.iter().map(|it| it.text.len() + it.source.len()));
        if is_at_end {
            self.scroll.scroll_to_bottom();
        } else if let Some(at) = top.and_then(|top| rows.iter().position(|it| it.id == top)) {
            self.scroll.scroll_to_item_strict(at, ScrollStrategy::Top);
        }
        (self.rows, self.of) = (Rc::new(rows), Some(of));
    }

    /// The row at the top. GPUI says it to tests alone.
    fn top(&self) -> Option<usize> {
        let state = self.scroll.0.borrow();
        if let Some(goes) = state.deferred_scroll_to_item {
            return Some(goes.item_index);
        }
        let all = f32::from(state.last_item_size?.contents.height);
        let gone = -f32::from(state.base_handle.offset().y);
        let each = all / self.rows.len() as f32;
        (each > 0.0).then(|| (gone.max(0.0) / each) as usize)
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

fn rows(picked: &Picked, has_times: bool, theme: &ChromeTheme) -> AnyElement {
    let (rows, theme) = (picked.rows.clone(), *theme);
    let draw = move |range: Range<usize>, _: &mut Window, _: &mut gpui::App| {
        let row = |at: usize| {
            let it = &rows[at];
            let ink = match it.level {
                Some(Level::Error | Level::Fatal) => color(status::FAILED),
                Some(Level::Warning) => theme.orange_text,
                Some(Level::Debug | Level::Trace) => theme.text3,
                _ => theme.text,
            };
            // The dim ink lets through what is under it, so it is the one underneath.
            let message = (0..it.message, text::inked(ink));
            let line = StyledText::new(it.text.clone()).with_highlights([message]);
            let small = || div().flex_none();
            text::row()
                .flex()
                .gap(px(8.0))
                .when(has_times && !it.time.is_empty(), |row| {
                    row.child(small().text_color(theme.text3).child(it.time.clone()))
                })
                .when(!it.source.is_empty(), |row| {
                    let ink = source_color(&it.source, theme.is_dark);
                    row.child(small().text_color(ink).child(it.source.clone()))
                })
                .child(small().text_color(theme.text3).child(line))
        };
        range.map(row).collect::<Vec<_>>()
    };
    uniform_list("log", picked.rows.len(), draw)
        .with_width_from_item(Some(picked.widest))
        .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
        .track_scroll(&picked.scroll)
        .size_full()
        .into_any_element()
}

/// What stands beside the log, and whether something is wrong.
fn says(reading: &Reading, is_previous: bool, is_start: bool) -> Option<(String, bool)> {
    Some(match reading {
        Reading::Idle | Reading::Following if is_start => {
            ("From the start of its log".into(), false)
        }
        Reading::Idle | Reading::Following => return None,
        Reading::Resuming => ("Reconnecting…".into(), true),
        Reading::Waiting(why) => (why.clone(), true),
        Reading::Ended(Some(why)) => (why.clone(), true),
        Reading::Ended(None) if is_previous => ("The previous instance's whole log.".into(), false),
        Reading::Ended(None) => ("Ended".into(), false),
    })
}

impl Page {
    pub fn log_filter_said(
        &mut self,
        field: &Entity<Field>,
        event: &FieldEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            FieldEvent::Changed => cx.notify(),
            FieldEvent::Entered(_) => window.focus(&self.focus, cx),
            FieldEvent::Escaped if !field.read(cx).text().is_empty() => {
                field.update(cx, |it, cx| it.set_text("", cx));
                cx.notify();
            }
            FieldEvent::Escaped => window.focus(&self.focus, cx),
            _ => self.clipboard(field, event, cx),
        }
    }

    /// The lines that are let through, as they came.
    pub fn log_text(&self, cx: &gpui::App) -> String {
        let needle = self.log.filters.read(cx).text().trim().to_lowercase();
        let least = self.log.least;
        let Some(opened) = self.opened_detail() else { return String::new() };
        opened.kept.read(|it| {
            let feed = match it.logs() {
                Logs::None => return String::new(),
                Logs::One(log) => &log.feed.feed,
                Logs::Many(merged) => &merged.feed.feed,
            };
            let lines = feed.lines().iter().filter(|line| takes(line, &needle, least));
            let said = |line: &LogLine| {
                let stamp = line.timestamp.as_deref().filter(|_| self.log.has_times);
                let parts = stamp.into_iter().chain(line.source.as_deref());
                parts.map(|it| format!("{it} ")).collect::<String>() + &line.plain() + "\n"
            };
            lines.map(said).collect()
        })
    }

    fn save_log(&mut self, cx: &mut Context<Self>) {
        let Some(opened) = self.opened_detail() else { return };
        let of = &opened.place.name;
        let name = opened.kept.read(|it| match it.logs() {
            Logs::One(log) => file_name(of, log.container.as_deref(), log.is_previous),
            _ => file_name(of, None, false),
        });
        let text = self.log_text(cx);
        self.save(name, text, cx);
    }

    /// Opens a menu under what was pressed.
    fn choose(
        &self,
        entries: Vec<Entry>,
        event: &gpui::ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at = event.position();
        let _ = self.window.update(cx, |it, cx| it.open_menu(entries, at, window, cx));
    }

    pub fn entry(
        label: impl Into<SharedString>,
        is_chosen: bool,
        cx: &Context<Self>,
        does: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> Entry {
        let page = cx.weak_entity();
        let item = MenuItem::new(label, move |_, cx| {
            let _ = page.update(cx, |it, cx| does(it, cx));
        });
        item.checked(is_chosen).into()
    }

    pub(super) fn pick_container(&mut self, name: &str, is_previous: bool, cx: &mut Context<Self>) {
        if let Some(opened) = self.opened_detail() {
            opened.kept.with(|it, _| {
                if let Logs::One(log) = it.logs() {
                    log.pick(name, is_previous);
                }
            });
        }
        cx.notify();
    }

    pub fn show_least(&mut self, least: Least, cx: &mut Context<Self>) {
        self.log.least = least;
        cx.notify();
    }

    pub(super) fn picks(
        &self,
        id: &'static str,
        words: impl Into<SharedString>,
        help: &'static str,
        cx: &mut Context<Self>,
        entries: impl Fn(&Self, &Context<Self>) -> Vec<Entry> + 'static,
    ) -> gpui::Stateful<Div> {
        let words: SharedString = words.into();
        crate::view::chip(id, format!("{words} ▾"), &self.theme)
            .h(px(22.0))
            .text_size(px(11.0))
            .tooltip(tip(help, &self.theme))
            .on_click(cx.listener(move |this, event, window, cx| {
                let entries = entries(this, cx);
                this.choose(entries, event, window, cx);
            }))
    }

    /// Whose log it is, and from when.
    fn log_of(&self, cx: &mut Context<Self>) -> Option<Div> {
        let theme = &self.theme;
        let opened = self.opened_detail()?;
        let since = self.picks(
            "since",
            self.log.since.title(),
            "How far back the log goes",
            cx,
            |this, cx| {
                let since = this.log.since;
                let all = Since::ALL.into_iter();
                all.map(|it| {
                    Self::entry(it.title(), it == since, cx, move |this, cx| this.set_since(it, cx))
                })
                .collect()
            },
        );
        let line = |words: String, ink| div().min_w_0().truncate().text_color(ink).child(words);
        let one = opened.kept.read(|it| match it.logs() {
            Logs::None => None,
            Logs::Many(merged) => {
                let waiting = merged.streams().into_iter();
                let waits = |it: &overterm_kube_detail::log::Stream| {
                    matches!(it.reading, Reading::Waiting(_))
                };
                let mut said = merged.summary();
                match waiting.filter(waits).count() {
                    0 => {}
                    count => said += &format!(" · {count} waiting to start"),
                }
                Some(Err((said, merged.problems().join(" · "))))
            }
            Logs::One(log) => {
                let shown = log.shown().cloned();
                let restarts = shown.as_ref().map_or(0, |it| it.restarts);
                let note = says(&log.reading(), log.is_previous, log.is_start);
                let kept = (log.is_previous && restarts > 1)
                    .then(|| "Only the last previous instance's log is kept.".to_owned());
                let older = log.problem.as_ref().map(|it| (format!("Older lines: {it}"), true));
                Some(Ok((shown, log.is_previous, log.containers.len(), kept, older.or(note))))
            }
        })?;
        let bar = bar(theme).flex_wrap();
        Some(match one {
            Err((said, problems)) => {
                let problems =
                    (!problems.is_empty()).then(|| line(problems, color(status::FAILED)));
                bar.child(since).child(line(said, theme.text3)).children(problems)
            }
            Ok((shown, is_previous, count, kept, note)) => {
                let name = shown.as_ref().map(|it| it.name.clone()).unwrap_or_default();
                let container = if count > 1 {
                    let help = "The container whose log shows: the pod's default one first";
                    let picks = self.picks("container", name.clone(), help, cx, |this, cx| {
                        let Some(opened) = this.opened_detail() else { return Vec::new() };
                        let (all, shown) = opened.kept.read(|it| match it.logs() {
                            Logs::One(log) => (log.containers.clone(), log.container.clone()),
                            _ => Default::default(),
                        });
                        let item = |it: overterm_kube_detail::log::Container| {
                            let label = match it.role {
                                Role::Container => it.name.clone(),
                                role => format!("{} ({})", it.name, role.title()),
                            };
                            let is_shown = shown.as_ref() == Some(&it.name);
                            Self::entry(label, is_shown, cx, move |this, cx| {
                                this.pick_container(&it.name, false, cx);
                            })
                        };
                        all.into_iter().map(item).collect()
                    });
                    picks.into_any_element()
                } else {
                    let name = div().font_weight(FontWeight::MEDIUM).child(name.clone());
                    name.text_color(theme.text2).into_any_element()
                };
                let previous = shown.filter(|it| it.has_previous()).map(|it| {
                    let last = it.last.map(|it| format!(": {it}")).unwrap_or_default();
                    push("Previous", is_previous, theme)
                        .h(px(22.0))
                        .aria_selected(is_previous)
                        .tooltip(tip(format!("The last terminated instance's log{last}"), theme))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.pick_container(&name, !is_previous, cx);
                        }))
                });
                let note = note.map(|(words, is_bad)| {
                    line(words, if is_bad { theme.orange_text } else { theme.text3 })
                });
                bar.child(container)
                    .children(previous)
                    .child(since)
                    .children(kept.map(|it| line(it, theme.text3)))
                    .children(note)
            }
        })
    }

    pub(super) fn logs_drawn(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let Some(of) = self.log_of(cx) else {
            let none = "It picks no pods by label: there are no logs to merge.";
            return alone(none, &theme).into_any_element();
        };
        let needle = self.log.filters.read(cx).text().trim().to_lowercase();
        let (least, has_times) = (self.log.least, self.log.has_times);
        let Some(opened) = self.opened_detail_mut() else { return div().into_any_element() };
        let picked = &mut opened.picked;
        // Another container's lines are none of these, whatever their numbers are.
        let (older, count) = opened.kept.read(|it| match it.logs() {
            Logs::None => (None, 0),
            Logs::One(log) => {
                let begun =
                    log.containers.iter().position(|it| Some(&it.name) == log.container.as_ref());
                let begun = begun.map_or(0, |at| at as u64 * 2 + 2) + u64::from(log.is_previous);
                picked.turn(&log.feed.feed, begun, &needle, least);
                let is_older = !log.is_start && !log.feed.feed.lines().is_empty();
                (is_older.then_some(log.is_loading), log.feed.feed.lines().len())
            }
            Logs::Many(merged) => {
                picked.turn(&merged.feed.feed, 0, &needle, least);
                (None, merged.feed.feed.lines().len())
            }
        });
        let shown = picked.rows.len();
        let is_at_end = picked.scroll.is_scrolled_to_end().unwrap_or(true);
        let lines = rows(picked, has_times, &theme);
        let levels = self.picks(
            "levels",
            least.title(),
            "Lines shown: all, warnings and errors (stderr's unlevelled lines too), or errors",
            cx,
            |this, cx| {
                let least = this.log.least;
                let all = Least::ALL.into_iter();
                all.map(|it| {
                    Self::entry(it.title(), it == least, cx, move |this, cx| {
                        this.show_least(it, cx)
                    })
                })
                .collect()
            },
        );
        let words = if shown == count {
            format!("{count} lines")
        } else {
            format!("{shown} of {count} lines")
        };
        let older = older.map(|is_loading| {
            let words = if is_loading { "Reading…" } else { "Older Lines" };
            push(words, false, &theme).h(px(22.0)).on_click(cx.listener(|this, _, _, cx| {
                if let Some(opened) = this.opened_detail() {
                    opened.kept.with(|it, _| {
                        if let Logs::One(log) = it.logs() {
                            log.older();
                        }
                    });
                }
                cx.notify();
            }))
        });
        let end = (!is_at_end).then(|| {
            push("To the End", false, &theme).h(px(22.0)).on_click(cx.listener(|this, _, _, cx| {
                if let Some(opened) = this.opened_detail() {
                    opened.picked.scroll.scroll_to_bottom();
                }
                cx.notify();
            }))
        });
        let more = button("log menu", Icon::MENU, px(22.0), "More", &theme).on_click(cx.listener(
            |this, event, window, cx| {
                let times = Self::entry("Timestamps", this.log.has_times, cx, |this, cx| {
                    this.log.has_times = !this.log.has_times;
                    cx.notify();
                });
                let copy = Self::entry("Copy Lines", false, cx, |this, cx| {
                    let text = this.log_text(cx);
                    this.copy(text, cx);
                    this.say("Copied.", cx);
                });
                let save = Self::entry("Save As…", false, cx, Self::save_log);
                this.choose(vec![times, Entry::Line, copy, save], event, window, cx);
            },
        ));
        let tools = bar(&theme)
            .child(
                overterm_resource_list::filter_box(&self.log.filters, Icon::SEARCH, &theme)
                    .flex_1()
                    .min_w(px(90.0)),
            )
            .child(levels)
            .children(older)
            .children(end)
            .child(div().flex_none().child(words))
            .child(more);
        let empty = (shown == 0).then(|| match count {
            0 => alone("No lines.", &theme),
            _ => alone("No line matches.", &theme),
        });
        let lines = match empty {
            Some(empty) => empty.into_any_element(),
            None => lines,
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(of)
            .child(tools)
            .child(div().flex_1().min_h_0().py(px(6.0)).child(lines))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Render, TestAppContext, VisualTestContext, point};

    use super::*;

    #[test]
    fn a_line_is_let_through_by_its_level_and_its_words() {
        let mut line = LogLine::new(None, None, "it Failed");
        line.fields = vec![("order".into(), "42".into())];
        assert!(!Least::Warnings.takes(&line) && Least::All.takes(&line));
        line.stream = Stream::Stderr;
        assert!(Least::Warnings.takes(&line) && !Least::Errors.takes(&line));
        line.level = Some(Level::Info);
        assert!(!Least::Warnings.takes(&line), "it said that it is none");
        line.level = Some(Level::Fatal);
        assert!(Least::Errors.takes(&line));
        assert!(matches(&line, "failed") && matches(&line, "order=4") && !matches(&line, "web"));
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
        picked.turn(&feed, 0, "", Least::All);
        feed.append(vec![line(2, "b")]);
        picked.turn(&feed, 0, "", Least::All);
        assert_eq!(picked.texts(), ["b"]);
        feed.merge(vec![line(1, "a")]);
        picked.turn(&feed, 0, "", Least::All);
        assert_eq!(picked.texts(), ["a", "b"]);
        // Another's lines, though their numbers are the same.
        let mut other = LogFeed::new();
        other.append(vec![line(1, "x"), line(2, "y")]);
        picked.turn(&other, 1, "", Least::All);
        assert_eq!(picked.texts(), ["x", "y"]);
        picked.turn(&other, 1, "y", Least::All);
        assert_eq!(picked.texts(), ["y"]);
    }

    struct Log(Picked, LogFeed);

    impl Render for Log {
        fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            self.0.turn(&self.1, 0, "", Least::All);
            let theme = ChromeTheme::default();
            div().size(window.viewport_size().width).child(rows(&self.0, false, &theme))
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
                let state = log.0.scroll.0.borrow();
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
