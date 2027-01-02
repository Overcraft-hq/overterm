//! What a pod's or a workload's containers should ask for, by what they used in a week; and
//! a namespace's workloads against what they ask for. Advice: nothing here changes a cluster.
//!
//! - **Asked once, on a press.** A week is much to read. What came stays as it is, however
//!   long it is looked at; Ask Again asks for it once more.
//! - **Only while its tab shows.** Left before the answer came, the question is given up,
//!   and nothing is asked until somebody presses again.

use std::collections::BTreeMap;

use gpui::{
    AnyElement, App, Context as Cx, Div, FontWeight, Hsla, Stateful, Task, div, prelude::*, px,
    relative,
};
use overterm_agents::shown::line;
use overterm_kube::change::{Act, Suggested};
use overterm_kube_charts::sizing::{
    ADVICE, Card, Measure, Order, Sized, Suggestion, cpu_quantity, csv, manifest, memory_quantity,
    name, suggestions, too_much,
};
use overterm_kube_detail::object::Link;
use overterm_kube_metrics::objects::Container;
use overterm_kube_metrics::usage;
use overterm_kube_prometheus::page::Subject;
use overterm_kube_prometheus::reads::{Reading, Shown, What, When};
use overterm_kube_prometheus::sizing::{Row, cpu_request, memory_request, rows, said};
use overterm_window::{ChromeTheme, push, tip};

use super::view::{column, note};
use super::{Charts, Facts, zone};
use crate::clusters::wall;
use crate::detail::view::{caption, wrong};
use crate::numbers::Stands;
use crate::page::Page;

/// So many of a namespace's rows are drawn: the ones that ask for the most too much.
const ROWS: usize = 200;
const HELP: &str = "What its containers should ask for, by seven days of usage: read from \
     Prometheus once, now";

const RESIZES: &str = "Resize in Place… with the suggestion typed in: checked, then asked about";
const ONE_POD: &str = "In place resizes one pod: open one of its pods' Metrics for that, and \
     write what is suggested into the template for the rest";

const WRITES: &str = "An agent is told to write them into the manifests that name it, after \
     you have seen what it is told. Nothing goes to the cluster. In";

/// What was pressed, and what came of it.
pub(super) struct Sizing {
    shown: Shown,
    reading: Option<Box<Reading>>,
    order: Order,
    /// Somebody wants it written down, and the files are looked for.
    pub(super) writes: Option<Task<()>>,
}

impl Sizing {
    /// What is still to be read for it.
    pub(super) fn wanted(&self) -> Option<Shown> {
        self.reading.is_none().then(|| self.shown.clone())
    }
}

impl Charts {
    /// Whoever left before it came didn't want it so much.
    pub(super) fn leave_sizing(&mut self) {
        self.sizing.take_if(|it| it.reading.is_none());
    }

    fn containers(&self) -> &[Container] {
        match self.facts() {
            Some(Facts::Pod { containers, .. }) => containers,
            Some(Facts::Workload { template, .. }) => &template.containers,
            _ => &[],
        }
    }

    /// When each container ran out of memory last, as its pods say it.
    fn ran_out(&self) -> BTreeMap<String, i64> {
        let mut all = BTreeMap::<String, i64>::new();
        let now = self.restarts.pods().into_iter().flat_map(|it| it.containers.values().flatten());
        let now = now.map(|it| (&it.name, it.ended.as_ref()));
        let seen = self.restarts.seen().map(|it| (&it.container, it.ended.as_ref()));
        for (container, ended) in now.chain(seen) {
            let ended = ended.filter(|it| it.reason == "OOMKilled").and_then(|it| it.at);
            if let Some(at) = ended {
                let last = all.entry(container.clone()).or_insert(at);
                *last = at.max(*last);
            }
        }
        all
    }
}

impl Page {
    /// Of what it would be here, and why it can't be read now; `None`: nobody offers it.
    fn sizes(&self, cx: &App) -> Option<(Subject, Option<String>)> {
        let subject = match self.charts()?.facts()? {
            facts @ (Facts::Pod { .. } | Facts::Workload { .. } | Facts::Namespace(_)) => {
                facts.subject(None)
            }
            Facts::Scaler { .. } | Facts::Node { .. } => return None,
        };
        match self.looks.as_ref()?.numbers.read(cx).stands() {
            Stands::Off => None,
            Stands::There => Some((subject, None)),
            Stands::Looking => {
                Some((subject, Some("Looking for this cluster's Prometheus…".into())))
            }
            Stands::Not(why) => Some((subject, Some(why))),
        }
    }

    pub(super) fn size_usage(&mut self, cx: &mut Cx<Self>) {
        let Some((subject, None)) = self.sizes(cx) else { return };
        let now = wall().div_euclid(1_000);
        let Some(charts) = self.charts_mut() else { return };
        let order = charts.sizing.as_ref().map(|it| it.order).unwrap_or_default();
        let shown =
            Shown { what: What::Sizing(subject), when: When::Between { start: now, end: now } };
        charts.sizing = Some(Sizing { shown, reading: None, order, writes: None });
        self.chart_again(cx);
        cx.notify();
    }

    fn hide_sizing(&mut self, cx: &mut Cx<Self>) {
        if let Some(charts) = self.charts_mut() {
            charts.sizing = None;
        }
        self.chart_again(cx);
        cx.notify();
    }

    /// Keeps what came, once all of it did: then nobody asks for it any more.
    pub(super) fn sizing_heard(&mut self, cx: &mut Cx<Self>) {
        let Some(looks) = &mut self.looks else { return };
        let Some(charts) = looks.opened.as_mut().and_then(|it| it.charts.as_mut()) else { return };
        let Some(sizing) = charts.sizing.as_mut().filter(|it| it.reading.is_none()) else { return };
        let Some(reads) = looks.numbers.read(cx).reads() else { return };
        let read = reads.read(|it| {
            let reading = it.reading(&sizing.shown).filter(|_| !it.is_reading(&sizing.shown))?;
            let mut reading = Box::new(reading.clone());
            let problem = reading.problem.take();
            reading.problem = problem.or_else(|| it.why_not().map(ToOwned::to_owned));
            Some(reading)
        });
        if read.is_some() {
            sizing.reading = read;
            cx.notify();
        }
    }

    // How it is drawn.

    pub(super) fn sizing_button(&self, cx: &mut Cx<Self>) -> Option<AnyElement> {
        let (_, why) = self.sizes(cx)?;
        let is_on = self.charts()?.sizing.is_some();
        let is_offered = why.is_none();
        let button = press("Sizing", is_on, &self.theme)
            .tooltip(tip(why.unwrap_or_else(|| HELP.into()), &self.theme))
            .when(!is_offered, |it| it.opacity(0.45).cursor_default())
            .when(is_offered, |it| {
                it.on_click(cx.listener(|this, _, _, cx| {
                    let is_on = this.charts().is_some_and(|it| it.sizing.is_some());
                    if is_on { this.hide_sizing(cx) } else { this.size_usage(cx) }
                }))
            });
        Some(button.into_any_element())
    }

    pub(super) fn sizing_drawn(&self, cx: &mut Cx<Self>) -> Option<AnyElement> {
        let theme = &self.theme;
        let charts = self.charts()?;
        let sizing = charts.sizing.as_ref()?;
        let hide = press("Hide", false, theme)
            .on_click(cx.listener(|this, _, _, cx| this.hide_sizing(cx)));
        let head = div().flex().flex_wrap().items_center().gap(px(8.0));
        let place = div()
            .id("sizing")
            .flex_none()
            .max_h(relative(0.6))
            .overflow_y_scroll()
            .p(px(12.0))
            .border_b_1()
            .border_color(theme.border)
            .flex()
            .flex_col()
            .gap(px(8.0));
        let Some(reading) = &sizing.reading else {
            let words = note("Asking Prometheus for seven days of usage, once…", theme);
            let head = head.child(caption("Sizing", theme)).child(div().flex_1()).child(hide);
            return Some(place.child(head).child(words).into_any_element());
        };
        let resizes = {
            let is_any = !matches!(charts.facts(), Some(Facts::Namespace(_)));
            let all = suggestions(reading, charts.containers());
            (is_any && !all.is_empty()).then(|| self.resizes_to(&all, cx))
        };
        let copies = |words: &'static str, help: &'static str, text: Option<String>| {
            let text = text.filter(|it| !it.is_empty())?;
            let button = press(words, false, theme).tooltip(tip(help, theme));
            Some(button.on_click(cx.listener(move |this, _, _, cx| {
                this.copy(text.clone(), cx);
                this.say("Copied.", cx);
            })))
        };
        let queries: Vec<_> = reading.plan.queries.iter().map(|it| it.text.clone()).collect();
        let queries = copies(
            "Copy PromQL",
            "The queries as they were sent: to try them in Grafana",
            Some(queries.join("\n\n")),
        );
        let again = press("Ask Again", false, theme)
            .tooltip(tip("Reads the seven days again, once", theme))
            .on_click(cx.listener(|this, _, _, cx| this.size_usage(cx)));
        let containers = charts.containers();
        let card = Card::new(reading, containers, &charts.ran_out(), zone());
        let is_namespace = matches!(charts.facts(), Some(Facts::Namespace(_)));
        let mut of_namespace = if is_namespace { rows(reading) } else { Vec::new() };
        sizing.order.sort(&mut of_namespace);
        let title = card.as_ref().map_or("Sizing".to_owned(), |it| it.title.clone());
        let all = suggestions(reading, containers);
        let text = reading.span.filter(|_| !all.is_empty() && !is_namespace);
        let values = text.map(|span| manifest(&all, containers, &span));
        let is_workload = matches!(charts.facts(), Some(Facts::Workload { .. }));
        let writes = values.clone().filter(|_| is_workload).zip(self.checkout_of_shown(cx));
        let writes = writes.map(|(values, top)| {
            let reasons = card.iter().flat_map(|it| &it.containers).map(ToString::to_string);
            let reasons = reasons.collect::<Vec<_>>().join("\n");
            let help = format!("{WRITES} {}", line(&top.to_string_lossy()));
            press("Write to Checkout…", false, theme).tooltip(tip(help, theme)).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.write_to_checkout(values.clone(), reasons.clone(), cx);
                }),
            )
        });
        let yaml = copies(
            "Copy as YAML",
            "The requests and limits as each container's resources, to merge into the \
             workload's template",
            values,
        );
        let head = head
            .child(caption(title, theme))
            .child(div().flex_1())
            .children(yaml)
            .children(resizes.flatten())
            .children(writes)
            .children(queries)
            .child(again)
            .child(hide);
        let sized = card.map(|it| it.containers).filter(|_| !is_namespace).unwrap_or_default();
        let is_empty = sized.is_empty() && of_namespace.is_empty();
        let mut place = place.child(head);
        if is_empty {
            place = place.child(match (&reading.problem, reading.span) {
                (Some(why), _) => wrong(format!("Sizing couldn't be read: {why}")),
                (None, Some(span)) => {
                    let of = said(&span);
                    note(format!("Prometheus has no usage for it over {of}."), theme)
                }
                (None, None) => note("Prometheus has no usage for it.", theme),
            });
        } else if is_namespace {
            let csv = copies(
                "Copy as CSV",
                "Every row, in this order: CPU in cores, memory in bytes",
                Some(csv(&of_namespace)),
            );
            let line = div().flex().items_center().gap(px(8.0)).children(self.orders(cx));
            let line = line.child(div().flex_1()).children(csv);
            place = place.child(line).child(self.namespace_drawn(&of_namespace, cx));
        } else {
            place = place.children(sized.iter().map(|it| self.sized_drawn(it)));
        }
        if !is_empty {
            let part = reading.problem.as_ref();
            let part = part.map(|why| wrong(format!("Part of it couldn't be read: {why}")));
            place =
                place.children(part).children(reading.notes.iter().map(|it| note(line(it), theme)));
            place = place.child(note(ADVICE, theme));
        }
        Some(place.into_any_element())
    }

    /// Resize…: the pod's own card with what is suggested typed in, which asks as ever.
    fn resizes_to(&self, all: &[Suggestion], cx: &mut Cx<Self>) -> Option<AnyElement> {
        let place = self.opened_detail()?.place.clone();
        let why = match place.is_pod() {
            true => self.why_not(Act::Resize, std::slice::from_ref(&place), cx),
            false => Some(ONE_POD.to_owned()),
        };
        let is_offered = why.is_none();
        let suggested = all.iter().map(|it| Suggested {
            container: it.container.clone(),
            cpu: it.cpu.map(cpu_quantity),
            memory: it.memory.map(memory_quantity),
        });
        let suggested: Vec<_> = suggested.collect();
        let button = press("Resize…", false, &self.theme)
            .tooltip(tip(why.unwrap_or_else(|| RESIZES.into()), &self.theme))
            .when(!is_offered, |it| it.opacity(0.45).cursor_default())
            .when(is_offered, |it| {
                it.on_click(cx.listener(move |this, _, window, cx| {
                    let (places, suggested) = (vec![place.clone()], suggested.clone());
                    this.open_resize_of(places, suggested, window, cx);
                }))
            });
        Some(button.into_any_element())
    }

    fn sized_drawn(&self, of: &Sized) -> Div {
        let theme = &self.theme;
        let name = div().font_weight(FontWeight::SEMIBOLD).child(line(&of.name));
        let measures = [&of.cpu, &of.memory].into_iter().flatten().map(|it| self.measured(it));
        let words = of.note.clone().map(wrong);
        column().gap(px(4.0)).text_color(theme.text).child(name).children(measures).children(words)
    }

    /// Its bars, with what is asked for and allowed as lines across them.
    fn measured(&self, of: &Measure) -> Div {
        let theme = &self.theme;
        let longest = of.longest();
        let part = |value: f64| relative((value / longest).clamp(0.0, 1.0) as f32);
        let across = |value: Option<f64>, ink: Hsla| {
            let line = div().absolute().top_0().bottom_0().w(px(1.5)).bg(ink);
            // Its whole width stays inside.
            value.map(|it| line.left(part(it)).ml(px(-1.5)))
        };
        let bars = of.bars.iter().map(|(title, value)| {
            let bar = div().h_full().w(part(*value)).rounded(px(2.0)).bg(theme.accent.alpha(0.45));
            let bar = div()
                .relative()
                .flex_1()
                .h(px(10.0))
                .bg(theme.row_hovered)
                .child(bar)
                .children(across(of.request, theme.green_text))
                .children(across(of.limit, crate::detail::view::failed()));
            let words = |width: f32, words: String| {
                div().flex_none().w(px(width)).text_color(theme.text3).child(words)
            };
            let value = usage_of(of, *value);
            let line = div().flex().items_center().gap(px(6.0)).text_size(px(11.0));
            line.child(words(28.0, (*title).to_owned())).child(bar).child(words(64.0, value))
        });
        let bars: Vec<_> = bars.collect();
        let words = format!("{}, {}", of.suggestion(), of.now());
        let title = div().text_size(px(11.0)).text_color(theme.text2).child(of.title);
        let words = div().text_size(px(11.0)).text_color(theme.text2).child(words);
        column().gap(px(2.0)).child(title).children(bars).child(words)
    }

    fn orders(&self, cx: &mut Cx<Self>) -> Vec<AnyElement> {
        let order = self.charts().and_then(|it| it.sizing.as_ref()).map(|it| it.order);
        let of = [(Order::Cpu, "By CPU"), (Order::Memory, "By Memory")];
        let of = of.map(|(it, words)| {
            press(words, order == Some(it), &self.theme)
                .aria_selected(order == Some(it))
                .tooltip(tip("Those that ask for the most too much first", &self.theme))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(sizing) = this.charts_mut().and_then(|it| it.sizing.as_mut()) {
                        sizing.order = it;
                    }
                    cx.notify();
                }))
                .into_any_element()
        });
        of.into()
    }

    fn namespace_drawn(&self, all: &[Row], cx: &mut Cx<Self>) -> Div {
        let theme = &self.theme;
        let or_not = |of: Option<f64>, say: fn(f64) -> String| of.map_or("—".to_owned(), say);
        let (cpu, memory) = (usage::cpu, usage::memory);
        let drawn = all.iter().take(ROWS).enumerate().map(|(at, row)| {
            let link = link_of(row, self.charts().and_then(Charts::facts));
            let words = line(&name(row));
            let name = match link {
                Some(link) => div()
                    .id(("sized", at))
                    .cursor_pointer()
                    .text_color(theme.accent_text)
                    .debug_selector(|| format!("sized {words}"))
                    .on_click(cx.listener(move |this, _, _, cx| this.follow_link(&link, cx)))
                    .child(words.clone())
                    .into_any_element(),
                None => div().child(words).into_any_element(),
            };
            // In words: beside the list there is no room for eight columns.
            let of_cpu = format!(
                "CPU asks {}, p95 {}, needs {}",
                or_not(row.cpu_asked, cpu),
                or_not(row.cpu_p95, cpu),
                or_not(row.cpu_p95.map(cpu_request), cpu),
            );
            let of_memory = format!(
                "Memory asks {}, max {}, needs {}",
                or_not(row.memory_asked, memory),
                or_not(row.memory_max, memory),
                or_not(row.memory_max.map(memory_request), memory),
            );
            let container = div().text_color(theme.text3).child(line(&row.container));
            let name = div().flex().flex_wrap().gap(px(8.0)).child(name).child(container);
            let place = div().flex().flex_col().gap(px(1.0)).py(px(4.0)).text_size(px(11.0));
            let place = place.border_t_1().border_color(theme.border).text_color(theme.text2);
            place.child(name).child(of_cpu).child(of_memory)
        });
        let drawn: Vec<_> = drawn.collect();
        let more = all.len().saturating_sub(ROWS);
        let more =
            (more > 0).then(|| note(format!("And {more} more: Copy as CSV has all."), theme));
        let sum = too_much(all).map(|it| note(it, theme));
        div().flex().flex_col().children(drawn).children(more).children(sum)
    }
}

fn press(words: &'static str, is_first: bool, theme: &ChromeTheme) -> Stateful<Div> {
    push(words, is_first, theme).h(px(22.0)).debug_selector(|| words.into())
}

fn usage_of(of: &Measure, value: f64) -> String {
    if of.title == "CPU" { usage::cpu(value) } else { usage::memory(value) }
}

/// Where a row leads; one of a pod that is nobody's has no kind.
fn link_of(row: &Row, facts: Option<&Facts>) -> Option<Link> {
    let Some(Facts::Namespace(namespace)) = facts else { return None };
    let version = match &*row.kind {
        "Deployment" | "StatefulSet" | "DaemonSet" | "ReplicaSet" => "apps/v1",
        "Job" | "CronJob" => "batch/v1",
        "" => return Some(Link::new("v1", "Pod", Some(namespace), &row.workload)),
        _ => return None,
    };
    Some(Link::new(version, &row.kind, Some(namespace), &row.workload))
}

#[cfg(test)]
impl Page {
    /// The card in words, once it was read.
    pub fn sized(&self) -> Option<Vec<String>> {
        let charts = self.charts()?;
        let reading = charts.sizing.as_ref()?.reading.as_ref()?;
        if let Some(problem) = &reading.problem {
            return Some(vec![problem.clone()]);
        }
        if matches!(charts.facts(), Some(Facts::Namespace(_))) {
            return Some(rows(reading).iter().map(name).collect());
        }
        let card = Card::new(reading, charts.containers(), &charts.ran_out(), zone())?;
        Some(card.containers.iter().map(ToString::to_string).collect())
    }

    pub fn size_now(&mut self, cx: &mut Cx<Self>) {
        self.size_usage(cx);
    }

    pub fn is_sizing(&self) -> bool {
        self.charts().is_some_and(|it| it.sizing.is_some())
    }
}
