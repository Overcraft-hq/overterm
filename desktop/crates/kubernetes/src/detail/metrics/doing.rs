//! What a person does with the charts: another time, a closer look, a mark that is opened.

use gpui::Focusable as _;
use overterm_kube_charts::marks::{Mark, Opens};
use overterm_kube_charts::page::{Later, View};
use overterm_kube_detail::detail::Logs;
use overterm_kube_detail::object::Place;
use overterm_kube_detail::tab::Tab;
use overterm_kube_prometheus::reads::When;
use overterm_kube_prometheus::span::Range;
use overterm_window::{Entry as Line, MenuItem};

use super::*;
use crate::detail::{From, WantedLog};

impl Page {
    pub(super) fn chart_said(&mut self, event: &ChartEvent, cx: &mut Cx<Self>) {
        match event {
            ChartEvent::Zoom(window) => {
                let Some(stand) = self.stand_of_charts(cx) else { return };
                if let Some(stretch) = stand.has.zoom(*window, stand.source) {
                    self.look_closer(stretch, cx);
                }
            }
            ChartEvent::Marker { id, is_around: true, .. } => self.show_around(id, cx),
            ChartEvent::Marker { id, at, .. } => self.open_mark(id, *at, cx),
        }
    }

    pub(super) fn look_closer(&mut self, stretch: Stretch, cx: &mut Cx<Self>) {
        if let Some(charts) = self.charts_mut() {
            charts.stretches.push(stretch);
        }
        self.chart_again(cx);
    }

    pub(super) fn show_around(&mut self, id: &str, cx: &mut Cx<Self>) {
        let Some(stand) = self.stand_of_charts(cx) else { return };
        let Some(charts) = self.charts() else { return };
        let mut marks = charts.marks.all.iter().chain(&charts.marks.containers);
        if let Some(mark) = marks.find(|it| it.marker.id == id) {
            let stretch = stand.has.around(mark.around(wall()));
            self.look_closer(stretch, cx);
        }
    }

    /// What a mark is about, and what there is to open of it.
    pub(super) fn open_mark(&mut self, id: &str, at: Point<Pixels>, cx: &mut Cx<Self>) {
        let Some(charts) = self.charts() else { return };
        let mut marks = charts.marks.all.iter().chain(&charts.marks.containers);
        let Some(mark) = marks.find(|it| it.marker.id == id).cloned() else { return };
        let this = cx.entity().downgrade();
        let does = |words: &'static str, does: fn(&mut Page, &Mark, &mut Cx<Page>)| {
            let (this, mark) = (this.clone(), mark.clone());
            Line::from(MenuItem::new(words, move |_, cx| {
                let _ = this.update(cx, |this, cx| does(this, &mark, cx));
            }))
        };
        let said = |words: String| Line::from(MenuItem::new(words, |_, _| {}).enabled(false));
        let mut entries = vec![said(mark.marker.title.clone())];
        // As much of it as a line of a menu holds.
        let detail = mark.marker.detail.as_deref().and_then(|it| it.lines().next());
        entries.extend(detail.map(|it| said(it.chars().take(90).collect())));
        entries.push(Line::Line);
        entries.push(match &mark.opens {
            Opens::History => does("Open in History", Self::open_of_mark),
            Opens::Event => does("Open in Events", Self::open_of_mark),
            Opens::LogBefore { .. } => does("Open the Log before It", Self::open_of_mark),
        });
        entries.push(does("Show ±30 min", |this, mark, cx| {
            this.show_around(&mark.marker.id, cx);
        }));
        self.open_menu(entries, at, cx);
    }

    pub(super) fn open_of_mark(&mut self, mark: &Mark, cx: &mut Cx<Self>) {
        match &mark.opens {
            Opens::History => {
                self.show_tab(Tab::History, cx);
                let is_open = self.opened_detail().and_then(|it| it.change.as_ref());
                if is_open.is_none_or(|it| it.0 != mark.marker.id) {
                    self.turn_change(&mark.marker.id, cx);
                }
            }
            Opens::Event => self.show_tab(Tab::Events, cx),
            Opens::LogBefore { pod, container } => {
                let Some(opened) = self.opened_detail() else { return };
                if !opened.place.is_pod() {
                    let of = &opened.place;
                    let kind = overterm_kube_rows::kind::Kind::pods();
                    let pod = Place::new(kind, "Pod", of.namespace.as_deref(), pod);
                    self.tab = Tab::Logs;
                    self.open_place(pod, From::Link, cx);
                }
                self.wanted_log = Some(WantedLog::Previous(container.clone()));
                self.show_tab(Tab::Logs, cx);
                self.pick_log(cx);
            }
        }
    }

    /// What a container logged from a minute before `at` on: what it said when a line on a
    /// chart began to rise.
    pub fn log_from(&mut self, container: Option<String>, at: i64, cx: &mut Cx<Self>) {
        let Ok(at) = jiff::Timestamp::from_second(at.div_euclid(1_000) - 60) else { return };
        self.wanted_log = Some(WantedLog::From(container, at.to_string()));
        self.show_tab(Tab::Logs, cx);
        self.pick_log(cx);
    }

    /// The log that was asked for elsewhere, once it is known which containers there are.
    pub fn pick_log(&mut self, cx: &mut Cx<Self>) {
        let Some(wanted) = self.wanted_log.clone() else { return };
        let Some(opened) = self.opened_detail().filter(|_| self.tab == Tab::Logs) else {
            self.wanted_log = None;
            return;
        };
        let is_there = opened.kept.read(|it| match (it.logs(), &wanted) {
            (Logs::One(log), WantedLog::Previous(name)) => {
                log.containers.iter().any(|it| it.name == *name)
            }
            (Logs::One(log), WantedLog::From(..)) => log.container.is_some(),
            _ => false,
        });
        if !is_there {
            return;
        }
        self.wanted_log = None;
        match wanted {
            WantedLog::Previous(container) => self.pick_container(&container, true, cx),
            WantedLog::From(container, time) => {
                if let Some(opened) = self.opened_detail() {
                    opened.kept.with(|it, _| {
                        if let Logs::One(log) = it.logs() {
                            log.read_from(container.as_deref(), &time);
                        }
                    });
                }
                cx.notify();
            }
        }
    }

    pub fn pick_range(&mut self, range: Range, cx: &mut Cx<Self>) {
        self.charting.range = Some(range);
        self.charting.is_paused = false;
        if let Some(charts) = self.charts_mut() {
            charts.stretches.clear();
        }
        self.chart_again(cx);
    }

    /// `,` and `.`.
    pub fn step_range(&mut self, by: isize, cx: &mut Cx<Self>) {
        let Some(stand) = self.stand_of_charts(cx).filter(|_| self.is_charting()) else { return };
        match step(stand.range, by, stand.has) {
            Step::To(range) => self.pick_range(range, cx),
            Step::Custom => self.write_dates(cx),
            Step::Stays => {}
        }
    }

    /// Whether there was a closer look to leave.
    pub fn leave_closer(&mut self, cx: &mut Cx<Self>) -> bool {
        if self.tab != Tab::Metrics {
            return false;
        }
        let Some(charts) = self.charts_mut() else { return false };
        let had = charts.dates.take().is_some() || charts.stretches.pop().is_some();
        if had {
            self.chart_again(cx);
            cx.notify();
        }
        had
    }

    pub(super) fn pick_view(&mut self, view: View, cx: &mut Cx<Self>) {
        self.charting.view = Some(view);
        self.draw_charts(cx);
    }

    pub(super) fn sample_largest(&mut self, cx: &mut Cx<Self>) {
        let Some(looks) = &self.looks else { return };
        let until = looks.numbers.read(cx).polls().now().since + SAMPLING;
        if let Some(charts) = self.charts_mut() {
            charts.samples_until = Some(until);
        }
        self.chart_again(cx);
    }

    /// A group came on the screen, or left it.
    pub(super) fn group_seen(&mut self, later: Later, is_seen: bool, cx: &mut Cx<Self>) {
        if !self.is_charting() || self.charting.is_paused {
            return;
        }
        // Without their lines the charts above are short: what is on the screen then won't be.
        if is_seen && self.awaits_first(cx) {
            return;
        }
        let Some(charts) = self.charts_mut() else { return };
        if charts.on_screen.contains(&later) == is_seen {
            return;
        }
        charts.on_screen.retain(|it| *it != later);
        charts.on_screen.extend(is_seen.then_some(later));
        self.show_charts(cx);
        self.draw_charts(cx);
    }

    pub fn color_charts(&self, cx: &mut Cx<Self>) {
        for held in self.charts().iter().flat_map(|it| it.views.values()) {
            held.view.update(cx, |view, cx| view.apply(&self.theme, cx));
        }
        self.color_volume(cx);
    }

    /// Somebody is there.
    pub fn touched(&mut self, cx: &Cx<Self>) {
        self.touched = cx.background_executor().now();
    }

    /// Each second.
    pub fn charts_age(&mut self, cx: &mut Cx<Self>) {
        if !self.is_charting() || self.charting.is_paused {
            return;
        }
        let now = cx.background_executor().now();
        let is_quiet = now.saturating_duration_since(self.touched) >= QUIET;
        // What Prometheus has of a day costs little, and is read seldom.
        let is_live = self.stand_of_charts(cx).is_some_and(|it| {
            it.source.back().is_some() || it.source.when() == Some(When::Last(Range::Live))
        });
        if is_quiet && is_live {
            self.charting.is_paused = true;
            self.chart_again(cx);
        }
        let until = self.charts().and_then(|it| it.samples_until);
        let numbers = self.looks.as_ref().map(|it| it.numbers.read(cx).polls().now().since);
        if until.zip(numbers).is_some_and(|(until, now)| until <= now) {
            self.chart_again(cx);
        }
    }

    pub fn resume(&mut self, cx: &mut Cx<Self>) {
        self.charting.is_paused = false;
        self.touched(cx);
        self.chart_again(cx);
        cx.notify();
    }

    pub fn read_charts_again(&mut self, cx: &mut Cx<Self>) {
        if let Some(charts) = self.charts_mut() {
            charts.unread = None;
        }
        if let Some(looks) = &self.looks {
            looks.numbers.update(cx, |it, cx| it.retry(cx));
        }
        self.chart_again(cx);
    }

    // Two dates.

    pub(super) fn write_dates(&mut self, cx: &mut Cx<Self>) {
        let Some(stand) = self.stand_of_charts(cx).filter(|it| it.has.prometheus) else { return };
        let own = self.own;
        let Some(charts) = self.charts() else { return };
        let now = wall();
        let last = charts.stretches.last().map(|it| it.window);
        let shown = last.unwrap_or(Time { start: now - stand.range.length() * 1_000, end: now });
        let mut field = |label: &'static str, at: i64| {
            let field = cx.new(|cx| {
                let mut field = Field::new(label, cx);
                field.set_text(&said(at), cx);
                field
            });
            let hears = cx.subscribe(&field, move |this, field, event, cx| match event {
                FieldEvent::Entered(_) => this.show_dates(cx),
                FieldEvent::Escaped => {
                    this.leave_closer(cx);
                    let focus = this.focus.clone();
                    let _ = own.update(cx, |_, window, cx| window.focus(&focus, cx));
                }
                FieldEvent::Changed => cx.notify(),
                _ => this.clipboard(&field, event, cx),
            });
            (field, hears)
        };
        let ((from, a), (to, b)) = (field("From", shown.start), field("To", shown.end));
        self.color(&from, cx);
        self.color(&to, cx);
        let focus = from.focus_handle(cx);
        if let Some(charts) = self.charts_mut() {
            charts.dates = Some(Dates { from, to, why: None, _hears: [a, b] });
        }
        cx.defer(move |cx| {
            let _ = own.update(cx, |_, window, cx| window.focus(&focus, cx));
        });
        cx.notify();
    }

    pub(super) fn show_dates(&mut self, cx: &mut Cx<Self>) {
        let Some(stand) = self.stand_of_charts(cx) else { return };
        let Some(looks) = &self.looks else { return };
        let kept = looks.numbers.read(cx).reads();
        let kept = kept.and_then(|it| it.read(|it| it.profile().and_then(|it| it.kept_from)));
        let Some(charts) = self.charts_mut() else { return };
        let Some(dates) = &mut charts.dates else { return };
        let read = |field: &Entity<Field>| moment(field.read(cx).text());
        let (from, to) = (read(&dates.from), read(&dates.to));
        match span::written(from, to, wall(), kept, |at| zone().day(at)) {
            Err(why) => {
                dates.why = Some(why);
                cx.notify();
            }
            Ok(window) => {
                charts.dates = None;
                let (own, focus) = (self.own, self.focus.clone());
                cx.defer(move |cx| {
                    let _ = own.update(cx, |_, window, cx| window.focus(&focus, cx));
                });
                self.look_closer(stand.has.around(window), cx);
            }
        }
    }
}

/// `2026-01-31 14:30`, on the clock on the wall.
pub(super) fn said(at: i64) -> String {
    let at = Timestamp::from_millisecond(at).unwrap_or_default();
    at.to_zoned_datetime(TimeZone::system()).strftime("%Y-%m-%d %H:%M").to_string()
}

pub(super) fn moment(text: &str) -> Option<i64> {
    let at = DateTime::strptime("%Y-%m-%d %H:%M", text.trim()).ok()?;
    Some(at.to_zoned_datetime(TimeZone::system()).ok()?.timestamp().as_millisecond())
}
