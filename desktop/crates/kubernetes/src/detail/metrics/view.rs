//! How the Metrics tab is drawn: its times, and under them the charts group by group.

use std::time::Duration;

use gpui::{
    AnyElement, Context, Div, Entity, FontWeight, MouseButton, MouseDownEvent, Stateful, canvas,
    div, prelude::*, px,
};
use overterm_chart_view::ChartView;
use overterm_kube_charts::page::{Group, Later, View};
use overterm_kube_charts::{Chip, Panel};
use overterm_kube_prometheus::reads::When;
use overterm_kube_prometheus::span::Range;
use overterm_window::{Entry, MenuItem, push, tip};

use super::span::{self, Has, Source};
use super::{Facts, Stand, Troubles, has_lines, zone};
use crate::detail::view::{alone, bar, caption, read_ago, wrong};
use crate::page::Page;
use crate::switcher::on_page;

const HEIGHT: f32 = 140.0;
/// With more, one at a time shows.
const CONTAINERS: usize = 4;
const NEEDS: &str = "Needs Prometheus: metrics-server keeps no history, only what Overterm \
     sampled while shown";
const TOTAL: &str = "Total: stacked, its top five pods and the rest, against the template's \
     request × replicas. Per pod: the top five as lines, against one pod's.";
const LARGEST: &str = "Read the namespaces of this node's largest pods (by request, at most \
     four) every 30 s for 15 minutes";
const REFUSED: &str = "The query that was refused, exactly as sent: to report it, or try it in \
     Grafana";

pub fn title(range: Range) -> &'static str {
    match range {
        Range::Live => "Live",
        Range::Hour => "1h",
        Range::SixHours => "6h",
        Range::Day => "24h",
        Range::Week => "7d",
    }
}

pub fn help(range: Range, has: Has) -> String {
    if !has.offers(range) {
        return NEEDS.into();
    }
    format!("{}  ,  .", span::caption(has.source(range, None), range))
}

/// `13:28–14:28`, with the days where they aren't one.
fn between(window: overterm_chart::Window) -> String {
    let zone = zone();
    let (start, end) = (zone.clock(window.start), zone.clock(window.end));
    let (from, to) = (zone.day(window.start), zone.day(window.end));
    if from == to { format!("{start}–{end}") } else { format!("{from} {start} – {to} {end}") }
}

impl Page {
    pub(in crate::detail) fn metrics_drawn(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let troubles = self.chart_troubles(cx);
        let (Some(stand), Some(charts)) = (self.stand_of_charts(cx), self.charts()) else {
            return alone(self.no_charts(&troubles, cx), &theme).into_any_element();
        };
        let has_any = stand.source != Source::Nothing;
        let bar = has_any.then(|| self.times(stand, cx));
        let dates = charts.dates.is_some().then(|| self.dates_drawn(cx));
        let is_empty = !has_lines(&charts.sheet) && charts.later.iter().all(|it| it.1.is_none());
        let body = if is_empty && self.is_waiting(&troubles, stand, cx) {
            let again = push("Try Again", false, &theme)
                .on_click(cx.listener(|this, _, _, cx| this.read_charts_again(cx)));
            let is_wrong = troubles.samples.is_some() || troubles.prometheus.is_some();
            let copy = (!troubles.refused.is_empty()).then(|| self.copy_refused(&troubles, cx));
            alone(self.no_charts(&troubles, cx), &theme)
                .when(is_wrong, |it| it.child(again))
                .children(copy)
                .into_any_element()
        } else {
            self.groups_drawn(stand, &troubles, cx)
        };
        div()
            .id("metrics")
            .size_full()
            .flex()
            .flex_col()
            .on_mouse_move(cx.listener(|this, _, _, cx| this.touched(cx)))
            .children(bar)
            .children(dates)
            .children(self.sizing_drawn(cx))
            .child(div().flex_1().min_h_0().child(body))
            .into_any_element()
    }

    /// Whether there is nothing to draw yet, not even the empty charts that say why.
    fn is_waiting(&self, troubles: &Troubles, stand: Stand, cx: &gpui::App) -> bool {
        if stand.source == Source::Nothing
            || troubles.samples.is_some()
            || troubles.prometheus.is_some()
        {
            return true;
        }
        let Some(looks) = &self.looks else { return true };
        let Some(facts) = self.charts().and_then(super::Charts::facts) else { return true };
        let numbers = looks.numbers.read(cx);
        let is_sampled = stand.source.back().is_some()
            && numbers.polls().read(|polls| {
                polls.readings(&facts.sampled()).iter().any(|it| it.sample.is_some())
            });
        let is_read = self.asked_now(stand).unwrap_or_default().iter().any(|shown| {
            let reads = numbers.reads();
            reads.is_some_and(|it| {
                it.read(|it| it.reading(shown).is_some_and(|it| it.span.is_some()))
            })
        });
        !is_sampled && !is_read
    }

    fn copy_refused(&self, troubles: &Troubles, cx: &mut Context<Self>) -> Stateful<Div> {
        let refused = troubles.refused.join("\n");
        push("Copy PromQL", false, &self.theme).tooltip(tip(REFUSED, &self.theme)).on_click(
            cx.listener(move |this, _, _, cx| {
                this.copy(refused.clone(), cx);
                this.say("Copied.", cx);
            }),
        )
    }

    fn times(&self, stand: Stand, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let charts = self.charts();
        let stretch = charts.and_then(|it| it.stretches.last().copied());
        let ranges = Range::ALL.map(|range| {
            let is_offered = stand.has.offers(range);
            push(title(range), stretch.is_none() && stand.range == range, theme)
                .h(px(22.0))
                .aria_selected(stretch.is_none() && stand.range == range)
                .tooltip(tip(help(range, stand.has), theme))
                .when(!is_offered, |it| it.opacity(0.45).cursor_default())
                .when(is_offered, |it| {
                    it.on_click(cx.listener(move |this, _, _, cx| this.pick_range(range, cx)))
                })
        });
        let is_custom = stretch.is_some_and(|it| !it.is_zoom);
        let has_dates = stand.has.prometheus;
        let said = if has_dates { "Two dates, asked of Prometheus  ." } else { NEEDS };
        let custom = push("Custom", is_custom, theme)
            .h(px(22.0))
            .tooltip(tip(said, theme))
            .when(!has_dates, |it| it.opacity(0.45).cursor_default())
            .when(has_dates, |it| it.on_click(cx.listener(|this, _, _, cx| this.write_dates(cx))));
        let window = stretch.map(|stretch| {
            let words = if stretch.is_zoom { "Zoomed" } else { "Custom" };
            let is_last = charts.is_none_or(|it| it.stretches.len() < 2);
            let help = if is_last { "The range again  Esc" } else { "The window before  Esc" };
            let reset = push("Reset", false, theme).h(px(22.0)).tooltip(tip(help, theme)).on_click(
                cx.listener(|this, _, _, cx| {
                    this.leave_closer(cx);
                }),
            );
            let words = div().child(format!("{words} {}", between(stretch.window)));
            div().flex().items_center().gap(px(6.0)).child(words).child(reset)
        });
        let paused = self.charting.is_paused.then(|| {
            let why = "Live stopped reading after 15 minutes without input in this window";
            let resume = push("Resume", false, theme)
                .h(px(22.0))
                .on_click(cx.listener(|this, _, _, cx| this.resume(cx)));
            let words = div().id("paused").tooltip(tip(why, theme));
            let words = words.text_color(theme.orange_text).child("Paused");
            div().flex().items_center().gap(px(6.0)).child(words).child(resume)
        });
        let views = self.views_of(cx);
        let largest = self.largest_button(cx);
        let sizing = self.sizing_button(cx);
        let ranges = div().flex().gap(px(2.0)).children(ranges).child(custom);
        let line = div().flex().flex_wrap().items_center().gap(px(8.0));
        let line = line.child(ranges).children(window).children(paused);
        let caption = match (stretch, stand.source.when()) {
            (Some(stretch), when) if !matches!(when, Some(When::Between { .. })) => {
                let of = span::caption(stand.source, stand.range);
                let is_part = stretch.is_zoom && !of.is_empty();
                if is_part { format!("{of}, a part of it") } else { of.to_owned() }
            }
            _ => span::caption(stand.source, stand.range).to_owned(),
        };
        bar(theme)
            .py(px(6.0))
            .flex_col()
            .items_start()
            .gap(px(4.0))
            .child(line.children(views).children(largest).children(sizing))
            .child(div().child(caption))
    }

    fn views_of(&self, cx: &mut Context<Self>) -> Option<Div> {
        let Some(Facts::Workload { .. }) = self.charts()?.facts() else { return None };
        let pods = self.charts()?.pods;
        let shown = self.charting.view.unwrap_or_else(|| View::usual(pods));
        let views = [(View::Total, "Total"), (View::EachPod, "Per pod")].map(|(view, words)| {
            push(words, view == shown, &self.theme)
                .h(px(22.0))
                .aria_selected(view == shown)
                .tooltip(tip(TOTAL, &self.theme))
                .on_click(cx.listener(move |this, _, _, cx| this.pick_view(view, cx)))
        });
        Some(div().flex().gap(px(2.0)).children(views))
    }

    fn largest_button(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let Some(Facts::Node { .. }) = self.charts()?.facts() else { return None };
        let looks = self.looks.as_ref()?;
        let now = looks.numbers.read(cx).polls().now();
        let theme = &self.theme;
        if let Some(until) = self.charts()?.samples_until.filter(|until| *until > now.since) {
            let left = i64::try_from((until - now.since).as_millis()).unwrap_or_default();
            let words = format!("Sampling top pods until {}", zone().clock(now.clock + left));
            return Some(div().child(words).into_any_element());
        }
        let had = self.charts()?.later.iter().any(|it| it.0 == Later::LargestPods);
        let words = if had { "Sample Again" } else { "Sample Top Pods" };
        let button = push(words, false, theme).h(px(22.0)).tooltip(tip(LARGEST, theme));
        let button = button.on_click(cx.listener(|this, _, _, cx| this.sample_largest(cx)));
        Some(button.into_any_element())
    }

    fn dates_drawn(&self, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let Some(dates) = self.charts().and_then(|it| it.dates.as_ref()) else { return div() };
        let field = |label: &'static str, field| {
            let field = overterm_resource_list::filter_box(
                field,
                overterm_window::Icon::BACK_IN_TIME,
                theme,
            );
            let field = field.w(px(170.0));
            div().flex().items_center().gap(px(6.0)).child(label).child(field)
        };
        let show =
            push("Show", true, theme).on_click(cx.listener(|this, _, _, cx| this.show_dates(cx)));
        let cancel = push("Cancel", false, theme).on_click(cx.listener(|this, _, _, cx| {
            this.leave_closer(cx);
        }));
        let title = div().font_weight(FontWeight::SEMIBOLD).child("Custom range");
        bar(theme)
            .flex_wrap()
            .child(title)
            .child(field("From", &dates.from))
            .child(field("To", &dates.to))
            .child(cancel)
            .child(show)
            .children(dates.why.clone().map(wrong))
    }

    fn groups_drawn(
        &self,
        stand: Stand,
        troubles: &Troubles,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = &self.theme;
        let (Some(opened), Some(charts)) = (self.opened_detail(), self.charts()) else {
            return div().into_any_element();
        };
        let names: Vec<_> =
            charts.sheet.groups.iter().filter_map(|it| it.container.clone()).collect();
        let is_picked = names.len() > CONTAINERS;
        let shown = charts.container.clone().filter(|it| names.contains(it));
        let shown = shown.or_else(|| names.first().cloned()).filter(|_| is_picked);
        let picks = shown.clone().map(|shown| {
            let words = format!("Container {shown}");
            let help = "The container whose charts show";
            self.picks("charted container", words, help, cx, move |_, cx| {
                let item = |name: &String| {
                    let (label, picked) = (name.clone(), name.clone());
                    Self::entry(label, *name == shown, cx, move |this, cx| {
                        if let Some(charts) = this.charts_mut() {
                            charts.container = Some(picked.clone());
                        }
                        cx.notify();
                    })
                };
                names.iter().map(item).collect()
            })
        });
        let groups: Vec<_> = charts
            .sheet
            .groups
            .iter()
            .filter(|it| shown.is_none() || it.container.is_none() || it.container == shown)
            .map(|it| self.group_drawn(it, cx))
            .collect();
        let later: Vec<_> = charts
            .later
            .iter()
            .map(|(later, group)| {
                let drawn = match group {
                    Some(group) => self.group_drawn(group, cx),
                    None => column()
                        .child(caption(later.title(), theme))
                        .child(note("Asked of Prometheus while shown", theme)),
                };
                let (later, page) = (*later, cx.weak_entity());
                // Whether any of it is on the screen is known once it has its place.
                let sees = canvas(
                    move |bounds, window, cx| {
                        let seen = window.content_mask().bounds.intersect(&bounds);
                        let is_seen = seen.size.height > px(0.0);
                        cx.defer(move |cx| {
                            let _ = page.update(cx, |it, cx| it.group_seen(later, is_seen, cx));
                        });
                    },
                    |_, (), _, _| {},
                );
                let sees = sees.absolute().inset_0();
                div().relative().debug_selector(|| later.title().into()).child(sees).child(drawn)
            })
            .collect();
        let read = self.read_since(stand, cx).map(|it| {
            let age = i64::try_from(it.as_millis()).unwrap_or(i64::MAX);
            note(read_ago(0, age), theme)
        });
        let problem = troubles.prometheus.clone().or(troubles.samples.clone());
        let refused = (!troubles.refused.is_empty()).then(|| self.copy_refused(troubles, cx));
        div()
            .id("charts")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&opened.scroll)
            .p(px(12.0))
            .flex()
            .flex_col()
            .gap(px(12.0))
            .children(problem.map(wrong))
            .children(refused)
            .children(picks)
            .children(groups)
            .children(later)
            .children(troubles.notes.iter().map(|it| note(it.clone(), theme)))
            .children(read)
            .into_any_element()
    }

    fn group_drawn(&self, group: &Group, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let title = match &group.container {
            Some(container) if !group.title.contains(container.as_str()) => {
                format!("Container {container}")
            }
            _ => group.title.clone(),
        };
        let title = (!title.is_empty()).then(|| caption(title, theme));
        let panels = group.panels.iter().map(|it| self.panel_drawn(it, cx));
        let panels: Vec<_> = panels.collect();
        let notes = group.notes.iter().map(|it| note(it.clone(), theme));
        column().children(title).children(panels).children(notes)
    }

    fn panel_drawn(&self, panel: &Panel, cx: &mut Context<Self>) -> Div {
        let view = self.charts().and_then(|it| it.views.get(&panel.id));
        self.panel_with(panel, view.map(|it| &it.view), cx)
    }

    pub(in crate::detail) fn panel_with(
        &self,
        panel: &Panel,
        view: Option<&Entity<ChartView>>,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let has_lines = panel.chart.legend().any(|it| !it.runs.is_empty());
        let title = div().font_weight(FontWeight::MEDIUM).child(panel.chart.title.clone());
        let headline = panel.headline.clone();
        let headline = headline.map(|it| div().text_color(theme.text2).child(it));
        let chips = panel.chips.iter().map(|Chip { text, is_alert }| {
            let ink = if *is_alert { theme.orange_text } else { theme.text3 };
            div().text_size(px(11.0)).text_color(ink).child(text.clone())
        });
        let from = div().min_w_0().truncate().text_size(px(10.5)).text_color(theme.text3);
        let from = from.child(panel.from.to_string());
        let head = div().flex().items_center().gap(px(8.0)).child(title).children(headline);
        let head = head.children(chips).child(div().flex_1()).child(from);
        let id = panel.id.clone();
        let drawn = view.filter(|_| has_lines).map(|shown| {
            let view = shown.clone();
            div()
                .h(px(HEIGHT))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        let entries = this.chart_menu(&id, &view, false, cx);
                        this.open_menu(entries, event.position, cx);
                    }),
                )
                .child(shown.clone())
        });
        // With no line, its place is the chart's all the same, as the Swift
        // app's is: what is further down doesn't move as answers come, nor
        // comes on the screen for a moment before they have.
        let why = panel.why.clone().or_else(|| (!has_lines).then(|| "No data".to_owned()));
        let (empty, why) = match drawn {
            Some(_) => (None, why),
            None => {
                let place = div().h(px(HEIGHT)).flex().items_center().justify_center();
                (Some(place.children(why.map(|it| note(it, theme)))), None)
            }
        };
        let column = column().gap(px(4.0)).child(head).children(drawn).children(empty);
        column.children(why.map(|it| note(it, theme)))
    }

    /// `is_apart`: of the one at the right of the window.
    pub(super) fn chart_menu(
        &self,
        id: &str,
        view: &Entity<ChartView>,
        is_apart: bool,
        cx: &mut Context<Self>,
    ) -> Vec<Entry> {
        let (view, end) = (view.clone(), view.read(cx).chart().window.end);
        let mut entries = vec![Self::entry("Copy Values as CSV", false, cx, move |this, cx| {
            let text = {
                let view = view.read(cx);
                view.chart().csv(&view.hidden())
            };
            this.copy(text, cx);
            this.say("Copied.", cx);
        })];
        if let Some(text) = self.promql_of(id, cx) {
            entries.push(Self::entry("Copy PromQL", false, cx, move |this, cx| {
                this.copy(text.clone(), cx);
                this.say("Copied.", cx);
            }));
        }
        // Of the panels of a pod: `Pod/namespace/name/container/its name/…`.
        let mut parts = id.split('/');
        if parts.next() == Some("Pod") {
            let container = parts.nth(2).filter(|it| *it == "container").and_then(|_| parts.next());
            let container = container.map(str::to_owned);
            let at = self.charts().and_then(|it| it.pointer.read(cx).moment());
            let at = at.filter(|_| !is_apart).unwrap_or(end);
            let logs = MenuItem::new("Logs from Here", move |window, cx| {
                let container = container.clone();
                // The page may be put away while its chart shows.
                on_page(window, cx, move |page, _, cx| page.log_from(container, at, cx));
            });
            entries.insert(0, logs.into());
        }
        entries.push(Entry::Line);
        if !is_apart && self.charts().is_some_and(|it| it.views.contains_key(id)) {
            let of = id.to_owned();
            entries.push(Self::entry("Expand", false, cx, move |this, cx| this.expand(&of, cx)));
        }
        let of = id.to_owned();
        entries.push(Self::entry(
            "Ask an Agent About This Chart…",
            false,
            cx,
            move |this, cx| {
                this.ask_about_chart(&of, cx);
            },
        ));
        entries
    }

    /// The part of the time that shows, if it is one.
    pub(super) fn closer_look(&self) -> Option<String> {
        let stretch = self.charts()?.stretches.last()?;
        let words = if stretch.is_zoom { "Zoomed" } else { "Custom" };
        Some(format!("{words} {}", between(stretch.window)))
    }

    /// How long ago the newest of what shows was read.
    fn read_since(&self, stand: Stand, cx: &gpui::App) -> Option<Duration> {
        let numbers = self.looks.as_ref()?.numbers.read(cx);
        let facts = self.charts()?.facts()?;
        if stand.source.back().is_some() {
            let polls = numbers.polls();
            let at = polls.read(|polls| {
                polls.readings(&facts.sampled()).iter().filter_map(|it| it.at).max()
            })?;
            return Some(polls.now().since.saturating_sub(at));
        }
        let shown = self.asked_now(stand)?;
        let reads = numbers.reads()?;
        let at = reads.read(|it| shown.iter().filter_map(|of| it.reading(of)?.at).max())?;
        Some(reads.now().since.saturating_sub(at))
    }
}

pub(in crate::detail) fn column() -> Div {
    div().flex().flex_col().gap(px(8.0))
}

pub(in crate::detail) fn note(
    words: impl Into<gpui::SharedString>,
    theme: &overterm_window::ChromeTheme,
) -> Div {
    div().text_size(px(11.0)).text_color(theme.text3).child(words.into())
}
