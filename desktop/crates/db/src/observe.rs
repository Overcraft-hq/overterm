//! What a Prometheus, Loki or Tempo query gave back, in the result's place
//! (Swift's `ObservabilityResultView`): series as a graph — or the grid's
//! table —, log lines as a log that can follow new ones (Live), traces as a
//! list, one trace as its waterfall.
//!
//! - A graph draws at most [`DRAWN`] series; a stretch dragged over asks the
//!   window again over it ([`ObservedEvent::Zoom`]).
//! - Live asks for the lines after the newest every two seconds and puts them
//!   on top, as `logcli --tail` shows them; [`KEPT`] at most, the oldest go.
//!   Stop, another run, or the console closing ends it.
//! - A trace's id, a log line's or a listed trace's, opens in the console
//!   ([`ObservedEvent::OpenTrace`]).

use std::sync::Arc;
use std::time::Duration;

use gpui::{
    AnyElement, AppContext as _, Context, Entity, EventEmitter, Render, SharedString, Subscription,
    Task, Window, div, prelude::*, px, relative, uniform_list,
};
use overterm_chart::{Chart, Series, Unit, Window as Time};
use overterm_chart_view::{ChartEvent, ChartView, Pointer};
use overterm_database::observability::{
    self as obs, LogLevel, LokiLine, MetricSeries, Payload, TraceDetail, TraceSummary,
};
use overterm_database_drivers::Opened;
use overterm_database_http::observability::Observability;
use overterm_field::{Field, FieldEvent, here};
use overterm_window::{ChromeTheme, push};

use crate::grid::Grid;

/// Series drawn at most: more is a smear, and slow.
pub const DRAWN: usize = 40;
/// Lines a live log keeps; the oldest go.
pub const KEPT: usize = 5000;
/// How often Live asks for new lines.
const EVERY: Duration = Duration::from_secs(2);

/// The levels, worst first, as the chips stand.
pub const LEVELS: [LogLevel; 6] = [
    LogLevel::Critical,
    LogLevel::Error,
    LogLevel::Warn,
    LogLevel::Info,
    LogLevel::Debug,
    LogLevel::Trace,
];

/// What a person asks of the result, for the console to do.
#[derive(Clone, Debug, PartialEq)]
pub enum ObservedEvent {
    /// A trace by its id, in the console.
    OpenTrace(String),
    /// The window from one time to another (seconds since 1970).
    Zoom(f64, f64),
}

/// The series as a chart: times in milliseconds, each series by its
/// signature, the first [`DRAWN`] only.
pub fn chart(series: &[MetricSeries], title: &str, window: (f64, f64), step: i64) -> Chart {
    #[expect(clippy::cast_possible_truncation, reason = "milliseconds since 1970 fit")]
    let ms = |seconds: f64| (seconds * 1000.0).round() as i64;
    let time = Time { start: ms(window.0), end: ms(window.1) };
    let mut chart = Chart::new(title, Unit::Count, time, step.saturating_mul(1000));
    chart.series = series
        .iter()
        .take(DRAWN)
        .map(|it| {
            let points = it.points.iter().map(|point| (ms(point.time), point.value)).collect();
            Series::new(it.id(), it.id(), vec![points])
        })
        .collect();
    chart
}

/// "3 series — the first 40 drawn".
pub fn series_words(count: usize) -> String {
    match count {
        1 => "1 series".into(),
        count if count > DRAWN => format!("{count} series — the first {DRAWN} drawn"),
        count => format!("{count} series"),
    }
}

/// The lines a filter and the levels picked leave: any of the levels (none:
/// all), the text anywhere in the line, case aside.
pub fn shown_lines<'a>(
    lines: &'a [LokiLine],
    text: &str,
    levels: &[LogLevel],
) -> Vec<&'a LokiLine> {
    let text = text.trim().to_lowercase();
    lines
        .iter()
        .filter(|line| levels.is_empty() || line.level().is_some_and(|it| levels.contains(&it)))
        .filter(|line| text.is_empty() || line.line.to_lowercase().contains(&text))
        .collect()
}

/// How many lines say each level, in [`LEVELS`]' order, those none says left out.
pub fn level_counts(lines: &[LokiLine]) -> Vec<(LogLevel, usize)> {
    let levels: Vec<Option<LogLevel>> = lines.iter().map(LokiLine::level).collect();
    LEVELS
        .into_iter()
        .map(|level| (level, levels.iter().filter(|it| **it == Some(level)).count()))
        .filter(|(_, count)| *count > 0)
        .collect()
}

/// Lines that came while following, oldest first from Loki, on top of those
/// there were: newest first, [`KEPT`] at most.
pub fn followed(new: Vec<LokiLine>, old: &[LokiLine]) -> Vec<LokiLine> {
    let mut all = obs::ordered(new);
    all.extend(old.iter().cloned());
    all.truncate(KEPT);
    all
}

/// `14:03:22.118`, on the person's clock.
fn clock(seconds: f64, millis: bool) -> String {
    #[expect(clippy::cast_possible_truncation, reason = "seconds since 1970 fit")]
    let whole = seconds.floor() as i64;
    #[expect(clippy::cast_possible_truncation, reason = "under a second")]
    let nanos = ((seconds - seconds.floor()) * 1e9) as i32;
    let Ok(at) = jiff::Timestamp::new(whole, nanos) else { return String::new() };
    let zoned = at.to_zoned_datetime(jiff::tz::TimeZone::system());
    let format = if millis { "%H:%M:%S%.3f" } else { "%H:%M:%S" };
    zoned.strftime(format).to_string()
}

/// A colour a series' or a service's place has, light or dark.
fn color(place: usize, theme: &ChromeTheme) -> gpui::Hsla {
    overterm_chart_view::colors::line(place, theme.is_dark)
}

fn level_color(level: Option<LogLevel>, theme: &ChromeTheme) -> gpui::Hsla {
    match level {
        Some(LogLevel::Critical) => gpui::hsla(0.86, 0.6, 0.55, 1.0),
        Some(LogLevel::Error) => gpui::hsla(0.0, 0.7, 0.55, 1.0),
        Some(LogLevel::Warn) => theme.orange_text,
        Some(LogLevel::Info) => theme.green_text,
        Some(LogLevel::Debug) => gpui::hsla(0.6, 0.8, 0.65, 1.0),
        Some(LogLevel::Trace) => theme.text3,
        None => theme.border,
    }
}

/// What is shown of each kind of answer.
enum Shown {
    Series { series: Vec<MetricSeries>, chart: Option<Entity<ChartView>>, table: bool },
    Logs(Logs),
    Traces(Vec<TraceSummary>),
    Trace { trace: TraceDetail, picked: Option<String> },
}

struct Logs {
    lines: Vec<LokiLine>,
    filter: Entity<Field>,
    levels: Vec<LogLevel>,
    /// The line opened, by its time and place among lines of its instant.
    picked: Option<(i64, usize)>,
    /// Following: dropped, it stops.
    live: Option<Task<()>>,
    /// Why following stopped.
    failed: Option<String>,
}

pub struct Observed {
    shown: Shown,
    /// What ran, for Live.
    statement: String,
    opened: Arc<Opened>,
    /// The grid, for a graph's table.
    grid: Option<Entity<Grid>>,
    theme: ChromeTheme,
    _hears: Vec<Subscription>,
}

impl EventEmitter<ObservedEvent> for Observed {}

impl Observed {
    /// What it shows, as a scenario reads it: which kind of answer, then its
    /// series, its lines newest first, its traces or a trace's spans.
    pub fn described(&self) -> String {
        const MOST: usize = 20;
        let mut lines = Vec::new();
        match &self.shown {
            Shown::Series { series, .. } => {
                lines.push(format!("graph · {} series", series.len()));
                lines.extend(series.iter().take(MOST).map(MetricSeries::id));
            }
            Shown::Logs(logs) => {
                lines.push(format!("logs · {} lines", logs.lines.len()));
                lines.extend(logs.lines.iter().take(MOST).map(|it| it.line.clone()));
            }
            Shown::Traces(traces) => {
                lines.push(format!("traces · {}", traces.len()));
                lines.extend(
                    traces
                        .iter()
                        .take(MOST)
                        .map(|it| format!("{} {} {}", it.id, it.service, it.name)),
                );
            }
            Shown::Trace { trace, .. } => {
                lines.push(format!("trace {} · {} spans", trace.id, trace.spans.len()));
                lines.extend(trace.rows().into_iter().take(MOST).map(|(span, depth)| {
                    format!("{}{} {}", "  ".repeat(depth), span.service, span.name)
                }));
            }
        }
        lines.join("\n")
    }

    /// `window` is what was asked (seconds since 1970), `step` its resolution
    /// in seconds: the graph's axis.
    #[expect(clippy::too_many_arguments, reason = "what a result is made of")]
    pub fn new(
        payload: Payload,
        statement: String,
        (window, step): ((f64, f64), i64),
        opened: Arc<Opened>,
        grid: Option<Entity<Grid>>,
        theme: ChromeTheme,
        cx_window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut hears = Vec::new();
        let shown = match payload {
            Payload::Series(series) => {
                let drawn = series.iter().any(|it| !it.points.is_empty());
                let chart = drawn.then(|| {
                    let made = Arc::new(chart(&series, &statement, window, step));
                    let pointer = cx.new(|_| Pointer::default());
                    let view =
                        cx.new(|cx| ChartView::new(made, pointer, here_zone(), &theme, cx).zooms());
                    hears.push(cx.subscribe(&view, |_, _, event: &ChartEvent, cx| {
                        if let ChartEvent::Zoom(time) = event {
                            #[expect(clippy::cast_precision_loss, reason = "milliseconds")]
                            let (start, end) =
                                (time.start as f64 / 1000.0, time.end as f64 / 1000.0);
                            if (end - start).abs() >= 1.0 {
                                cx.emit(ObservedEvent::Zoom(start, end));
                            }
                        }
                    }));
                    view
                });
                Shown::Series { series, chart, table: false }
            }
            Payload::Logs(lines) => {
                let filter = cx.new(|cx| Field::new("Find in these lines", cx));
                hears.push(here::subscribe(&filter, cx_window, cx, |_, field, event, _, cx| {
                    match event {
                        FieldEvent::Changed => cx.notify(),
                        said => crate::history::clipboard(field, said, cx),
                    }
                }));
                Shown::Logs(Logs {
                    lines,
                    filter,
                    levels: Vec::new(),
                    picked: None,
                    live: None,
                    failed: None,
                })
            }
            Payload::Traces(traces) => Shown::Traces(traces),
            Payload::Trace(trace) => Shown::Trace { trace, picked: None },
        };
        Self { shown, statement, opened, grid, theme, _hears: hears }
    }

    pub fn apply(&mut self, theme: &ChromeTheme, cx: &mut Context<Self>) {
        self.theme = *theme;
        if let Shown::Series { chart: Some(chart), .. } = &self.shown {
            chart.update(cx, |it, cx| it.apply(theme, cx));
        }
        cx.notify();
    }

    /// Whether it is a graph: what a refresh asks again.
    pub fn is_series(&self) -> bool {
        matches!(self.shown, Shown::Series { .. })
    }

    /// Whether new lines are being followed.
    pub fn is_live(&self) -> bool {
        matches!(&self.shown, Shown::Logs(logs) if logs.live.is_some())
    }

    /// Whether it is Loki's lines: what Live follows.
    pub fn is_logs(&self) -> bool {
        matches!(self.shown, Shown::Logs(_))
    }

    /// What a person's press asks of the console — a line's Open Trace, a
    /// span dragged over the graph —, told as the press tells it.
    pub fn ask(&mut self, event: ObservedEvent, cx: &mut Context<Self>) {
        cx.emit(event);
    }

    /// The lines kept now, newest first.
    pub fn lines(&self) -> &[LokiLine] {
        match &self.shown {
            Shown::Logs(logs) => &logs.lines,
            _ => &[],
        }
    }

    /// Live: the lines after the newest, every two seconds, on top.
    pub fn follow(&mut self, cx: &mut Context<Self>) {
        let Shown::Logs(logs) = &mut self.shown else { return };
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |it| i64::try_from(it.as_nanos()).unwrap_or(i64::MAX));
        let after = logs.lines.iter().map(|it| it.nanos).max().unwrap_or(now);
        let (opened, statement) = (self.opened.clone(), self.statement.clone());
        logs.failed = None;
        logs.live = Some(cx.spawn(async move |this, cx| {
            let mut after = after;
            loop {
                cx.background_executor().timer(EVERY).await;
                let (opened, statement) = (opened.clone(), statement.clone());
                let asked = cx.background_spawn(async move {
                    let Some(driver) =
                        opened.driver.as_any().and_then(|it| it.downcast_ref::<Observability>())
                    else {
                        return Err("Live follows Loki's lines.".to_owned());
                    };
                    driver.tail(&statement, after, 1000).await.map_err(|it| it.to_string())
                });
                let answer = asked.await;
                let going = this.update(cx, |this, cx| {
                    let Shown::Logs(logs) = &mut this.shown else { return false };
                    match answer {
                        Ok(new) if new.is_empty() => true,
                        Ok(new) => {
                            after = new.iter().map(|it| it.nanos).max().unwrap_or(after);
                            logs.lines = followed(new, &logs.lines);
                            cx.notify();
                            true
                        }
                        Err(why) => {
                            logs.failed = Some(why);
                            logs.live = None;
                            cx.notify();
                            false
                        }
                    }
                });
                if !matches!(going, Ok(true)) {
                    return;
                }
            }
        }));
        cx.notify();
    }

    pub fn stop_following(&mut self, cx: &mut Context<Self>) {
        if let Shown::Logs(logs) = &mut self.shown {
            logs.live = None;
        }
        cx.notify();
    }

    fn toggle_level(&mut self, level: LogLevel, cx: &mut Context<Self>) {
        if let Shown::Logs(logs) = &mut self.shown {
            match logs.levels.iter().position(|it| *it == level) {
                Some(at) => {
                    logs.levels.remove(at);
                }
                None => logs.levels.push(level),
            }
        }
        cx.notify();
    }

    fn series_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let Shown::Series { series, chart, table } = &self.shown else { return div().into_any() };
        let table = *table;
        let mode = |words: &'static str, is: bool| {
            push(words, is == table, &theme)
                .debug_selector(move || format!("series {words}"))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Shown::Series { table, .. } = &mut this.shown {
                        *table = is;
                    }
                    cx.notify();
                }))
        };
        let bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.0))
            .px(px(10.0))
            .py(px(4.0))
            .child(mode("Graph", false))
            .child(mode("Table", true))
            .child(div().text_color(theme.text3).child(series_words(series.len())));
        let body = match (table, chart, &self.grid) {
            (true, _, Some(grid)) => div().flex_1().min_h_0().child(grid.clone()),
            (false, Some(chart), _) => div().flex_1().min_h_0().p(px(6.0)).child(chart.clone()),
            _ => div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_color(theme.text3)
                .child("No data in this window."),
        };
        div().size_full().flex().flex_col().child(bar).child(body).into_any()
    }

    fn logs_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let Shown::Logs(logs) = &self.shown else { return div().into_any() };
        let text = logs.filter.read(cx).text().to_owned();
        let shown: Vec<LokiLine> =
            shown_lines(&logs.lines, &text, &logs.levels).into_iter().cloned().collect();
        let chips = level_counts(&logs.lines).into_iter().map(|(level, count)| {
            let picked = logs.levels.contains(&level);
            div()
                .id(SharedString::from(format!("level {}", level.name())))
                .debug_selector(move || format!("level {}", level.name()))
                .flex()
                .items_center()
                .gap(px(3.0))
                .px(px(6.0))
                .rounded(px(4.0))
                .when(picked, |it| it.bg(theme.row_selected))
                .cursor_pointer()
                .child(div().size(px(6.0)).rounded_full().bg(level_color(Some(level), &theme)))
                .child(format!("{} {count}", level.name()))
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_level(level, cx)))
        });
        let count = if shown.len() == logs.lines.len() {
            format!("{} lines", logs.lines.len())
        } else {
            format!("{} of {} lines", shown.len(), logs.lines.len())
        };
        let live = match logs.live.is_some() {
            true => push("Live ●", true, &theme)
                .debug_selector(|| "stop live".into())
                .on_click(cx.listener(|this, _, _, cx| this.stop_following(cx))),
            false => push("Live", false, &theme)
                .debug_selector(|| "live".into())
                .on_click(cx.listener(|this, _, _, cx| this.follow(cx))),
        };
        let bar = div()
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap(px(8.0))
            .px(px(10.0))
            .py(px(4.0))
            .child(
                div()
                    .w(px(220.0))
                    .px(px(6.0))
                    .py(px(3.0))
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(theme.border)
                    .child(logs.filter.clone()),
            )
            .children(chips)
            .child(div().flex_1())
            .children(logs.failed.clone().map(|it| div().text_color(theme.orange_text).child(it)))
            .child(div().text_color(theme.text3).child(count))
            .child(live);
        let picked = logs
            .picked
            .and_then(|(nanos, index)| {
                shown.iter().find(|it| it.nanos == nanos && it.index == index)
            })
            .cloned();
        let empty = shown.is_empty().then(|| {
            let words =
                if logs.lines.is_empty() { "No lines in this window." } else { "No line matches." };
            div().p(px(12.0)).text_color(theme.text3).child(words)
        });
        let count = shown.len();
        let opened = logs.picked;
        let list = uniform_list(
            "log lines",
            count,
            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                let theme = this.theme;
                range
                    .filter_map(|at| shown.get(at).cloned())
                    .map(|line| {
                        let key = (line.nanos, line.index);
                        div()
                            .id(SharedString::from(format!("line {}-{}", line.nanos, line.index)))
                            .flex()
                            .gap(px(8.0))
                            .px(px(10.0))
                            .h(px(20.0))
                            .items_center()
                            .when(opened == Some(key), |it| it.bg(theme.row_selected))
                            .hover(|it| it.bg(theme.row_hovered))
                            .cursor_pointer()
                            .child(div().w(px(3.0)).h_full().bg(level_color(line.level(), &theme)))
                            .child(
                                div()
                                    .flex_none()
                                    .font_family("monospace")
                                    .text_color(theme.text3)
                                    .child(clock(line.time(), true)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .font_family("monospace")
                                    .child(line.line.clone()),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Shown::Logs(logs) = &mut this.shown {
                                    logs.picked =
                                        if logs.picked == Some(key) { None } else { Some(key) };
                                }
                                cx.notify();
                            }))
                            .into_any_element()
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .flex_1()
        .min_h_0();
        let detail = picked.map(|line| self.line_detail(&line, cx));
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(bar)
            .child(div().h(px(1.0)).flex_none().bg(theme.border))
            .children(empty)
            .child(list)
            .children(detail)
            .into_any()
    }

    /// A line opened: all of it, its labels, Copy Line, Open Trace.
    fn line_detail(&self, line: &LokiLine, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let labels: Vec<String> =
            line.labels.iter().map(|(key, value)| format!("{key}={value}")).collect();
        let text = line.line.clone();
        let trace = line.trace_id().map(|id| {
            let shown: String = id.chars().take(8).collect();
            push(format!("Open Trace {shown}…"), false, &theme)
                .debug_selector(|| "open the line's trace".into())
                .on_click(
                    cx.listener(move |_, _, _, cx| cx.emit(ObservedEvent::OpenTrace(id.clone()))),
                )
        });
        div()
            .id("log line")
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(4.0))
            .max_h(px(180.0))
            .overflow_y_scroll()
            .px(px(10.0))
            .py(px(6.0))
            .border_t_1()
            .border_color(theme.border)
            .child(div().font_family("monospace").child(line.line.clone()))
            .child(
                div()
                    .font_family("monospace")
                    .text_color(theme.accent_text)
                    .child(labels.join("   ")),
            )
            .child(
                div()
                    .flex()
                    .gap(px(8.0))
                    .child(push("Copy Line", false, &theme).on_click(move |_, _, cx| {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.clone()));
                    }))
                    .children(trace),
            )
            .into_any_element()
    }

    fn traces_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let Shown::Traces(traces) = &self.shown else { return div().into_any() };
        let longest = traces.iter().map(|it| it.duration_ms).fold(0.001, f64::max);
        let rows = traces.iter().map(|trace| {
            let id = trace.id.clone();
            let short: String = trace.id.chars().take(12).collect();
            #[expect(clippy::cast_possible_truncation, reason = "a part of one")]
            let part = (trace.duration_ms / longest).clamp(0.02, 1.0) as f32;
            div()
                .id(SharedString::from(format!("trace {}", trace.id)))
                .debug_selector({
                    let id = trace.id.clone();
                    move || format!("trace {id}")
                })
                .flex()
                .items_center()
                .gap(px(10.0))
                .px(px(10.0))
                .h(px(24.0))
                .hover(|it| it.bg(theme.row_hovered))
                .cursor_pointer()
                .child(
                    div()
                        .w(px(110.0))
                        .flex_none()
                        .font_family("monospace")
                        .text_color(theme.accent_text)
                        .child(short),
                )
                .child(
                    div()
                        .w(px(150.0))
                        .flex_none()
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .child(trace.service.clone()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .text_color(theme.text2)
                        .child(trace.name.clone()),
                )
                .child(div().flex_none().text_color(theme.text3).child(clock(trace.start, false)))
                .child(div().w(px(90.0)).flex_none().child(
                    div().h(px(6.0)).w(relative(part)).rounded(px(2.0)).bg(color(0, &theme)),
                ))
                .child(
                    div()
                        .w(px(70.0))
                        .flex_none()
                        .flex()
                        .justify_end()
                        .font_family("monospace")
                        .child(obs::milliseconds(trace.duration_ms)),
                )
                .on_click(
                    cx.listener(move |_, _, _, cx| cx.emit(ObservedEvent::OpenTrace(id.clone()))),
                )
        });
        let empty = traces.is_empty().then(|| {
            div().p(px(12.0)).text_color(theme.text3).child("No traces match in this window.")
        });
        div()
            .id("traces")
            .size_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .children(rows)
            .children(empty)
            .into_any()
    }

    fn trace_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let Shown::Trace { trace, picked } = &self.shown else { return div().into_any() };
        let services = trace.services();
        let start = trace.start();
        #[expect(clippy::cast_precision_loss, reason = "nanoseconds of one trace")]
        let total = ((trace.end() - start) as f64).max(1.0);
        let place = |service: &str| services.iter().position(|it| it == service).unwrap_or(0);
        let failed = gpui::hsla(0.0, 0.7, 0.55, 1.0);
        let legend = services.iter().enumerate().map(|(at, service)| {
            div()
                .flex()
                .items_center()
                .gap(px(3.0))
                .child(div().size(px(7.0)).rounded_full().bg(color(at, &theme)))
                .child(service.clone())
        });
        let header = div()
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap(px(12.0))
            .px(px(10.0))
            .py(px(4.0))
            .text_color(theme.text2)
            .child(
                div()
                    .font_family("monospace")
                    .text_color(theme.accent_text)
                    .child(trace.id.clone()),
            )
            .child(obs::milliseconds(trace.duration_ms()))
            .child(format!("{} spans", trace.spans.len()))
            .children(legend);
        let rows = trace.rows().into_iter().map(|(span, depth)| {
            let tone = if span.failed { failed } else { color(place(&span.service), &theme) };
            #[expect(clippy::cast_precision_loss, reason = "nanoseconds of one trace")]
            let (from, length) = (
                (span.start_nanos - start) as f64 / total,
                ((span.end_nanos - span.start_nanos) as f64 / total),
            );
            #[expect(clippy::cast_possible_truncation, reason = "parts of one")]
            let (from, length) = (from.clamp(0.0, 1.0) as f32, length.clamp(0.003, 1.0) as f32);
            let id = span.id.clone();
            #[expect(clippy::cast_precision_loss, reason = "a span's depth")]
            let indent = px(depth as f32 * 12.0);
            div()
                .id(SharedString::from(format!("span {}", span.id)))
                .flex()
                .items_center()
                .px(px(10.0))
                .h(px(22.0))
                .when(picked.as_deref() == Some(span.id.as_str()), |it| it.bg(theme.row_selected))
                .hover(|it| it.bg(theme.row_hovered))
                .cursor_pointer()
                .child(
                    div()
                        .w(px(300.0))
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .pl(indent)
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .child(div().w(px(3.0)).h(px(14.0)).bg(tone))
                        .child(div().text_color(theme.text3).child(span.service.clone()))
                        .child(
                            div()
                                .text_color(if span.failed { failed } else { theme.text })
                                .child(span.name.clone()),
                        ),
                )
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .items_center()
                        .child(div().w(relative(from)).flex_none())
                        .child(
                            div()
                                .w(relative(length))
                                .flex_none()
                                .h(px(10.0))
                                .rounded(px(2.0))
                                .bg(tone),
                        )
                        .child(
                            div()
                                .pl(px(4.0))
                                .flex_none()
                                .font_family("monospace")
                                .text_color(theme.text3)
                                .child(obs::milliseconds(span.duration_ms())),
                        ),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Shown::Trace { picked, .. } = &mut this.shown {
                        *picked = if picked.as_deref() == Some(id.as_str()) {
                            None
                        } else {
                            Some(id.clone())
                        };
                    }
                    cx.notify();
                }))
        });
        let detail =
            picked.as_ref().and_then(|id| trace.spans.iter().find(|it| it.id == *id)).map(|span| {
                let said = format!(
                    "{} · {} · {}{}",
                    span.service,
                    span.kind,
                    obs::milliseconds(span.duration_ms()),
                    if span.failed { " · error" } else { "" }
                );
                let attributes = span.attributes.iter().map(|(key, value)| {
                    div()
                        .flex()
                        .gap(px(6.0))
                        .font_family("monospace")
                        .child(
                            div()
                                .w(px(150.0))
                                .flex_none()
                                .text_color(theme.text3)
                                .child(key.clone()),
                        )
                        .child(div().flex_1().min_w_0().child(value.clone()))
                });
                div()
                    .id("span")
                    .w(px(320.0))
                    .flex_none()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .p(px(10.0))
                    .bg(theme.row_hovered)
                    .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(span.name.clone()))
                    .child(div().text_color(theme.text2).child(said))
                    .child(
                        div()
                            .font_family("monospace")
                            .text_color(theme.text3)
                            .child(format!("span {}", span.id)),
                    )
                    .children(attributes)
            });
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(header)
            .child(div().h(px(1.0)).flex_none().bg(theme.border))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(
                        div()
                            .id("waterfall")
                            .flex_1()
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .children(rows),
                    )
                    .children(detail),
            )
            .into_any()
    }
}

/// The clock on the person's wall, for the graph's axis.
pub(crate) fn here_zone() -> overterm_chart::Zone {
    overterm_chart::Zone(|at| {
        let at = jiff::Timestamp::from_millisecond(at).unwrap_or_default();
        jiff::tz::TimeZone::system().to_offset(at).seconds()
    })
}

impl Render for Observed {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = match &self.shown {
            Shown::Series { .. } => self.series_view(cx),
            Shown::Logs(_) => self.logs_view(cx),
            Shown::Traces(_) => self.traces_view(cx),
            Shown::Trace { .. } => self.trace_view(cx),
        };
        div().id("observed").size_full().child(body)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use overterm_database::observability::Point;

    use super::*;

    fn line(nanos: i64, text: &str) -> LokiLine {
        LokiLine { nanos, labels: BTreeMap::new(), line: text.into(), index: 0 }
    }

    #[test]
    fn the_filter_and_the_levels_leave_their_lines() {
        let lines = vec![
            line(3, "level=error disk full"),
            line(2, "level=info Started"),
            line(1, "no level here, DISK fine"),
        ];
        assert_eq!(shown_lines(&lines, "", &[]).len(), 3);
        let disk: Vec<i64> = shown_lines(&lines, " disk ", &[]).iter().map(|it| it.nanos).collect();
        assert_eq!(disk, [3, 1]);
        let errors = shown_lines(&lines, "", &[LogLevel::Error]);
        assert_eq!(errors.len(), 1);
        assert!(shown_lines(&lines, "started", &[LogLevel::Error]).is_empty());
        assert_eq!(level_counts(&lines), [(LogLevel::Error, 1), (LogLevel::Info, 1)]);
    }

    #[test]
    fn lines_followed_go_on_top_and_the_oldest_go() {
        let old: Vec<LokiLine> = (0..KEPT as i64).rev().map(|at| line(at, "old")).collect();
        let new = vec![line(KEPT as i64, "a"), line(KEPT as i64 + 1, "b")];
        let all = followed(new, &old);
        assert_eq!(all.len(), KEPT);
        assert_eq!(all[0].line, "b");
        assert_eq!(all[1].line, "a");
        assert_eq!(all.last().map(|it| it.nanos), Some(2));
    }

    #[test]
    fn a_chart_draws_the_first_forty_series_in_milliseconds() {
        let series: Vec<MetricSeries> = (0..45)
            .map(|at| MetricSeries {
                labels: BTreeMap::from([("job".to_owned(), at.to_string())]),
                points: vec![Point { time: 100.5, value: 1.0 }],
            })
            .collect();
        let chart = chart(&series, "up", (100.0, 160.0), 15);
        assert_eq!(chart.series.len(), DRAWN);
        assert_eq!(chart.window, Time { start: 100_000, end: 160_000 });
        assert_eq!(chart.step, 15_000);
        assert_eq!(chart.series[0].runs, vec![vec![(100_500, 1.0)]]);
        assert_eq!(chart.series[1].id, "{job=\"1\"}");
        assert_eq!(series_words(45), "45 series — the first 40 drawn");
        assert_eq!(series_words(1), "1 series");
    }
}
