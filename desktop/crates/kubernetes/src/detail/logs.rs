//! A pod's log, or all of those an object selects, merged.

mod errors;
mod form;
mod lines;
mod loki;

use std::rc::Rc;

use gpui::{
    AnyElement, Context, Div, Entity, FontWeight, SharedString, Window, div, prelude::*, px,
};
use jiff::tz::TimeZone;
use overterm_field::{Field, FieldEvent};
use overterm_kube_detail::detail::Logs;
use overterm_kube_detail::log::{Log, Reading, Role, Since, file_name};
use overterm_kube_gitops::brief::Brief as Told;
use overterm_logs::errors as pins;
use overterm_logs::feed::KEEP;
use overterm_logs::line::LogLine;
use overterm_window::{Entry, Icon, MenuItem, button, color, push, status, tip};

pub use form::Form;
pub use lines::{Least, Picked};
use lines::{Shown, Sought, Takes, drawn, time};
pub use loki::{Databases, Loki, Reads};

use super::Tab;
use super::view::{alone, bar};
use crate::page::Page;

/// A log that is opened once its containers are known.
#[derive(Clone, Debug)]
pub enum WantedLog {
    /// Of the instance of this container before the one that runs.
    Previous(String),
    /// Of this container, or of the first, from a time on.
    From(Option<String>, String),
}

/// How logs are looked at in this window, whosever they are.
pub struct LogLook {
    pub since: Since,
    pub least: Least,
    pub is_expression: bool,
    /// What matches is marked, and every line is shown.
    pub is_marked: bool,
    pub has_times: bool,
    pub wraps: bool,
    pub has_errors: bool,
    pub is_newest_first: bool,
    pub filters: Entity<Field>,
}

impl LogLook {
    pub fn new(filters: Entity<Field>) -> Self {
        Self {
            since: Since::All,
            least: Least::All,
            is_expression: false,
            is_marked: false,
            has_times: true,
            wraps: true,
            has_errors: false,
            is_newest_first: false,
            filters,
        }
    }

    fn shown(&self, cx: &gpui::App) -> Shown {
        let sought = Sought {
            words: self.filters.read(cx).text().trim().to_owned(),
            is_expression: self.is_expression,
            is_marked: self.is_marked,
            least: self.least,
        };
        let (has_errors, is_newest_first) = (self.has_errors, self.is_newest_first);
        Shown { sought, has_errors, is_newest_first }
    }
}

/// From when it is read, and why that isn't all, which is a warning.
fn from_said(log: &Log, from: &str, zone: &TimeZone) -> (String, bool) {
    let clock = |stamp: &str| time(stamp, zone).split('.').next().unwrap_or_default().to_owned();
    let said = format!("From {}", clock(from));
    let lines = log.feed.feed.lines();
    if log.is_cut {
        let more = match lines.len() >= KEEP {
            true => "more than 5,000 lines since",
            false => "more logged since than one read brings",
        };
        return (format!("{said}: {more} — the first {} shown", lines.len()), true);
    }
    let at = |stamp: &str| stamp.parse::<jiff::Timestamp>().ok().map(|it| it.as_second());
    let first = lines.first().and_then(|it| it.timestamp.as_deref());
    match first.and_then(|first| Some((first, at(first)? - at(from)?))) {
        Some((first, late)) if late > 90 => {
            let why = "nothing was logged between, or kubelet has rotated it away";
            (format!("{said}: its first line kept is at {} — {why}", clock(first)), true)
        }
        _ => (said, false),
    }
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
        let takes = Takes::new(&self.log.shown(cx).sought);
        let Some(opened) = self.opened_detail() else { return String::new() };
        opened.kept.read(|it| {
            let Some(feed) = errors::feed(it) else { return String::new() };
            let lines = feed.lines().iter().filter(|line| takes.takes(line));
            let said = |line: &LogLine| {
                // Its own words begin with the time, which is there only when it shows.
                let words = LogLine { timestamp: None, ..line.clone() }.plain();
                let stamp = line.timestamp.as_deref().filter(|_| self.log.has_times);
                let parts = stamp.into_iter().chain(line.source.as_deref());
                parts.map(|it| format!("{it} ")).collect::<String>() + &words + "\n"
            };
            lines.map(said).collect()
        })
    }

    pub fn pick_line(&mut self, id: u64, is_as_far: bool, cx: &mut Context<Self>) {
        if let Some(opened) = self.opened_detail_mut() {
            opened.picked.choose(id, is_as_far);
            cx.notify();
        }
    }

    /// Those that are picked, as they are in the log, oldest first.
    pub fn picked_lines(&self) -> Vec<String> {
        let Some(opened) = self.opened_detail().filter(|_| self.tab == Tab::Logs) else {
            return Vec::new();
        };
        let chosen = opened.picked.chosen_ids();
        opened.kept.read(|it| {
            let Some(feed) = errors::feed(it).filter(|_| !chosen.is_empty()) else {
                return Vec::new();
            };
            let lines = feed.ids().iter().zip(feed.lines());
            let said = |line: &LogLine| {
                let source = line.source.as_ref().map(|it| format!("{it} ")).unwrap_or_default();
                source + &line.plain()
            };
            lines.filter(|it| chosen.contains(it.0)).map(|it| said(it.1)).collect()
        })
    }

    /// `⌘L`: what is picked goes to an agent, with whose log it is. With nothing picked it
    /// asks why, as `a` does.
    pub fn ask_about_lines(&mut self, cx: &mut Context<Self>) {
        let lines = self.picked_lines();
        let Some(opened) = self.opened_detail().filter(|_| !lines.is_empty()) else {
            return self.ask_why(cx);
        };
        let place = &opened.place;
        let container = opened.kept.read(|it| match it.logs() {
            Logs::One(log) => log.container.clone(),
            _ => None,
        });
        let of = container.map(|it| format!(", container {it}")).unwrap_or_default();
        let whose = format!("{}/{}", place.title.to_lowercase(), place.name);
        let at = place.namespace.as_ref().map(|it| format!(", namespace {it}")).unwrap_or_default();
        let (s, count) = (if lines.len() == 1 { "" } else { "s" }, lines.len());
        let mut text = format!(
            "{count} line{s} of the log of {whose}{of} in {}{at}:\n\n",
            self.agents_place()
        );
        text += &lines.join("\n");
        if let Some(line) = self.detail_as_kubectl() {
            text += &format!("\n\nRead more of it with: {line}");
        }
        let subject = format!("{count} log line{s} of {}", place.name);
        let told =
            Told { question: "What do these lines say?".into(), subject, text, parts: vec![] };
        self.hand_over(told, cx);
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

    pub fn pick_container(&mut self, name: &str, is_previous: bool, cx: &mut Context<Self>) {
        if let Some(opened) = self.opened_detail() {
            opened.kept.with(|it, _| {
                if let Logs::One(log) = it.logs() {
                    log.pick(name, is_previous);
                }
            });
        }
        cx.notify();
    }

    /// Nothing of what is there stays, and what comes is shown.
    pub fn clear_log(&mut self, cx: &mut Context<Self>) {
        if let Some(opened) = self.opened_detail() {
            opened.kept.with(|it, _| match it.logs() {
                Logs::None => {}
                Logs::One(log) => log.feed.clear(),
                Logs::Many(merged) => merged.feed.clear(),
            });
        }
        cx.notify();
    }

    /// The menu of one line.
    fn ask_of_line(
        &mut self,
        id: u64,
        at: gpui::Point<gpui::Pixels>,
        cx: &mut Context<Self>,
    ) -> Option<()> {
        let line = self.opened_detail()?.kept.read(|it| {
            let feed = errors::feed(it)?;
            let at = feed.ids().iter().position(|it| *it == id)?;
            feed.lines().get(at).map(LogLine::plain)
        })?;
        let (pin, whole) = (pins::pin_text(&line), line.clone());
        let copy = Self::entry("Copy Line", false, cx, move |this, cx| {
            this.copy(line.clone(), cx);
            this.say("Copied.", cx);
        });
        let pin = Self::entry("Pin Above the Log", false, cx, move |this, cx| {
            this.pin(pin.clone(), cx);
        });
        let mut entries = vec![copy, pin];
        let picked = self.picked_lines();
        let traces = match picked.is_empty() {
            true => self.trace_entries(std::slice::from_ref(&whole), cx),
            false => self.trace_entries(&picked, cx),
        };
        if !traces.is_empty() {
            entries.push(Entry::Line);
            entries.extend(traces);
        }
        if !picked.is_empty() {
            let copy = Self::entry("Copy Picked Lines", false, cx, move |this, cx| {
                this.copy(picked.join("\n"), cx);
                this.say("Copied.", cx);
            });
            entries.extend([Entry::Line, copy]);
            entries.push(Self::entry("Ask an Agent About Them…", false, cx, Self::ask_about_lines));
        }
        self.open_menu(entries, at, cx);
        Some(())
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
        let zone = TimeZone::system();
        let (one, from, picks) = opened.kept.read(|it| {
            let from = match it.logs() {
                Logs::One(log) => log.from.as_deref().map(|it| from_said(log, it, &zone)),
                _ => None,
            };
            let picks = match it.logs() {
                Logs::Many(merged) => merged.filter().count(),
                _ => 0,
            };
            let one = match it.logs() {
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
            };
            (one, from, picks)
        });
        let one = one?;
        let bar = bar(theme).flex_wrap();
        let loki = self.loki_drawn(cx);
        let drawn = match one {
            Err((said, problems)) => {
                let picks = match picks {
                    0 => "Include / Exclude".to_owned(),
                    count => format!("Include / Exclude ({count})"),
                };
                let help = "Regular expressions over the pods' names, the containers' and the \
                    lines, as stern's --pod-query, --exclude-pod, --container, --include and \
                    --exclude";
                let picks = push(picks, false, theme).h(px(22.0)).tooltip(tip(help, theme));
                let picks = picks
                    .debug_selector(|| "include".into())
                    .on_click(cx.listener(|this, _, window, cx| this.turn_form(window, cx)));
                let problems =
                    (!problems.is_empty()).then(|| line(problems, color(status::FAILED)));
                bar.child(since).child(picks).child(line(said, theme.text3)).children(problems)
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
                // What is read from a time on has its end, and says so itself.
                let note = from.is_none().then_some(note).flatten().or(from.clone());
                let whole = from.is_some().then(|| {
                    let whole = push("Whole Log", false, theme).h(px(22.0));
                    let whole = whole.debug_selector(|| "Whole Log".into());
                    whole.on_click(cx.listener(|this, _, _, cx| {
                        if let Some(opened) = this.opened_detail() {
                            opened.kept.with(|it, _| {
                                if let Logs::One(log) = it.logs() {
                                    log.read_whole();
                                }
                            });
                        }
                        cx.notify();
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
                    .children(whole)
            }
        };
        Some(drawn.children(loki))
    }

    pub(super) fn logs_drawn(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let Some(of) = self.log_of(cx) else {
            let none = "It picks no pods by label: there are no logs to merge.";
            return alone(none, &theme).into_any_element();
        };
        let shown = self.log.shown(cx);
        let (least, has_times, wraps) = (self.log.least, self.log.has_times, self.log.wraps);
        let page = cx.weak_entity();
        let asks: lines::Asks = Rc::new(move |id, at, cx| {
            let _ = page.update(cx, |it, cx| it.ask_of_line(id, at, cx));
        });
        let page = cx.weak_entity();
        let picks: lines::Picks = Rc::new(move |id, is_as_far, cx| {
            let _ = page.update(cx, |it, cx| it.pick_line(id, is_as_far, cx));
        });
        let Some(opened) = self.opened_detail_mut() else { return div().into_any_element() };
        let picked = &mut opened.picked;
        // Another container's lines are none of these, whatever their numbers are.
        let (older, count) = opened.kept.read(|it| match it.logs() {
            Logs::None => (None, 0),
            Logs::One(log) => {
                let begun =
                    log.containers.iter().position(|it| Some(&it.name) == log.container.as_ref());
                let begun = begun.map_or(0, |at| at as u64 * 2 + 2) + u64::from(log.is_previous);
                picked.turn(&log.feed.feed, begun, &shown);
                let is_older =
                    !log.is_start && log.from.is_none() && !log.feed.feed.lines().is_empty();
                (is_older.then_some(log.is_loading), log.feed.feed.lines().len())
            }
            Logs::Many(merged) => {
                picked.turn(&merged.feed.feed, 0, &shown);
                (None, merged.feed.feed.lines().len())
            }
        });
        let shown = picked.rows.len();
        let (is_at_end, is_wrong) = (picked.is_at_end(wraps), picked.takes.is_wrong);
        let lines = drawn(picked, has_times, wraps, (asks, picks), &theme);
        let errors = picked.errors.clone();
        let pins = opened.pins.clone();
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
        let to = if self.log.is_newest_first { "To the Newest" } else { "To the End" };
        let end = (!is_at_end).then(|| {
            push(to, false, &theme).h(px(22.0)).on_click(cx.listener(|this, _, _, cx| {
                if let Some(opened) = this.opened_detail() {
                    opened.picked.to_the_newest();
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
                let wraps = Self::entry("Wrap Lines", this.log.wraps, cx, |this, cx| {
                    this.log.wraps = !this.log.wraps;
                    cx.notify();
                });
                let first = this.log.is_newest_first;
                let first = Self::entry("Newest First", first, cx, |this, cx| {
                    this.log.is_newest_first = !this.log.is_newest_first;
                    cx.notify();
                });
                let clear = Self::entry("Clear", false, cx, Self::clear_log);
                let copy = Self::entry("Copy Lines", false, cx, |this, cx| {
                    let text = this.log_text(cx);
                    this.copy(text, cx);
                    this.say("Copied.", cx);
                });
                let save = Self::entry("Save As…", false, cx, Self::save_log);
                let all = vec![wraps, times, first, Entry::Line, copy, save, clear];
                this.choose(all, event, window, cx);
            },
        ));
        let turns = |words: &'static str, id: &'static str, is_on: bool, help: &'static str| {
            let turns = push(words, is_on, &theme).id(id).debug_selector(move || id.into());
            turns.h(px(22.0)).px(px(7.0)).aria_selected(is_on).tooltip(tip(help, &theme))
        };
        let help = match self.log.is_expression {
            true => "A regular expression, case aside. Click for plain text",
            false => "Plain text. Click for a regular expression",
        };
        let expression = turns(".*", "log expression", self.log.is_expression, help);
        let expression = expression.on_click(cx.listener(|this, _, _, cx| {
            this.log.is_expression = !this.log.is_expression;
            cx.notify();
        }));
        let help = match self.log.is_marked {
            true => "Matches are marked, every line shown. Click to show only them",
            false => "Only matching lines. Click to mark them instead",
        };
        let marks = turns("Mark", "log marks", self.log.is_marked, help);
        let marks = marks.on_click(cx.listener(|this, _, _, cx| {
            this.log.is_marked = !this.log.is_marked;
            cx.notify();
        }));
        let help = "The newest errors, by source and time. Press one to pin it with the lines \
            around it";
        let newest = turns("Errors", "log errors", self.log.has_errors, help);
        let newest = newest.on_click(cx.listener(|this, _, _, cx| {
            this.log.has_errors = !this.log.has_errors;
            cx.notify();
        }));
        let form = self.opened_detail().and_then(|it| it.form.as_ref());
        let form = form.map(|it| self.form_drawn(it, cx));
        let errors = self.log.has_errors.then(|| self.errors_drawn(&errors, cx));
        let pins = self.pins_drawn(&pins, cx);
        let tools = bar(&theme)
            .child(
                overterm_resource_list::filter_box(&self.log.filters, Icon::SEARCH, &theme)
                    .flex_1()
                    .min_w(px(90.0)),
            )
            .children(is_wrong.then(|| {
                let wrong = div().flex_none().text_color(color(status::FAILED));
                wrong.child("Not a regular expression")
            }))
            .child(expression)
            .child(marks)
            .child(levels)
            .child(newest)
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
            .children(form)
            .child(tools)
            .children(errors)
            .children(pins)
            .child(div().flex_1().min_h_0().py(px(6.0)).child(lines))
            .into_any_element()
    }
}
