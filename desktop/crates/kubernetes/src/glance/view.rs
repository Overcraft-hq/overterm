//! The Overview drawn, as cards: how many of each kind there are, what needs attention beside
//! what is used, the charts, the applications and the last hour's warnings.

use gpui::accesskit::Role;
use gpui::{
    Context, Div, FontWeight, Hsla, MouseButton, MouseDownEvent, Render, SharedString, Stateful,
    Window, div, prelude::*, px, relative,
};
use overterm_chart::Unit;
use overterm_chart_view::cells;
use overterm_kube_charts::strip::Strip;
use overterm_kube_charts::{Chip, Panel};
use overterm_kube_prometheus::span::Range;
use overterm_kube_rows::health::Tone;
use overterm_kube_rows::overview::{Application, Count, PHASES, Trouble, Warning};
use overterm_kube_rows::time;
use overterm_window::{
    Entry, Icon, MenuItem, StatusDotKind, color, icon, push, status, status_dot, tip,
};

use super::Glance;
use crate::clusters::wall;
use crate::detail::metrics::span;
use crate::detail::metrics::view::{help, title as range_title};
use crate::page::Page;

/// What the card of what needs attention lists; the lists have the rest.
const SHOWN: usize = 12;
/// Each is a card: hundreds would take longer to draw than all the rest together.
const APPLICATIONS: usize = 48;
/// Two cards stand beside each other where each has as much.
const HALF: f32 = 330.0;
const CHART: f32 = 130.0;
const NAME: f32 = 220.0;
const CELLS: (f32, f32) = (150.0, 12.0);
const ALL_FINE: &str =
    "Nothing fails: every pod, workload and node is fine, and no warning in the last hour.";
const ONLY_WARNINGS: &str = "No pod, workload or node failing — only warning events, below.";

/// The share of what may be used, in a colour's meaning.
fn heat(percent: i64) -> Option<Tone> {
    match percent {
        90.. => Some(Tone::Failed),
        70.. => Some(Tone::Waiting),
        _ => None,
    }
}

fn phase_tone(phase: &str) -> Tone {
    match phase {
        "Running" => Tone::Good,
        "Pending" => Tone::Waiting,
        "Failed" | "Unknown" => Tone::Failed,
        _ => Tone::Done,
    }
}

/// How hot a node was, for who can't see its cells.
pub fn strip_said(node: &str, what: &str, strip: &Strip) -> String {
    let said = |part: f64| format!("{}%", (part * 100.0).round());
    let now = strip.now().map_or("not measured now".into(), |now| format!("{} now", said(now)));
    let peak = strip.peak().map(|(part, _)| format!(", at most {}", said(part)));
    format!("{node} {what}: {now}{}", peak.unwrap_or_default())
}

impl Glance {
    fn ink(&self, tone: Tone) -> Hsla {
        match tone {
            Tone::Failed => color(status::FAILED),
            Tone::Waiting => self.theme.orange_text,
            Tone::Good => color(status::DONE),
            Tone::Done => self.theme.text2,
        }
    }

    fn fill(&self, tone: Tone) -> Hsla {
        match tone {
            Tone::Failed => color(status::FAILED),
            Tone::Waiting => color(status::WAITING),
            Tone::Good => color(status::DONE),
            Tone::Done => self.theme.text3,
        }
    }

    fn dot(&self, tone: Tone) -> Div {
        let kind = match tone {
            Tone::Failed => StatusDotKind::Failed,
            Tone::Waiting => StatusDotKind::Pending,
            Tone::Good => StatusDotKind::Good,
            Tone::Done => StatusDotKind::Idle,
        };
        status_dot(kind, self.fill(tone), px(7.0), &self.theme)
    }

    pub(super) fn card(&self) -> Div {
        let theme = &self.theme;
        let card = div().flex().flex_col().gap(px(8.0)).p(px(14.0)).rounded(px(10.0));
        card.border_1().border_color(theme.border).bg(theme.term)
    }

    pub(super) fn small(&self, words: impl Into<SharedString>) -> Div {
        div().text_size(px(11.0)).text_color(self.theme.text3).child(words.into())
    }

    pub(super) fn title(&self, words: &'static str) -> Div {
        let title = div().text_size(px(13.0)).font_weight(FontWeight::SEMIBOLD);
        title.text_color(self.theme.text).child(words)
    }

    pub(super) fn pill(&self, words: impl Into<SharedString>, tone: Tone) -> Div {
        let ink = self.ink(tone);
        div()
            .flex_none()
            .max_w(px(260.0))
            .truncate()
            .px(px(7.0))
            .py(px(1.0))
            .rounded_full()
            .bg(ink.opacity(0.14))
            .text_size(px(11.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(ink)
            .child(words.into())
    }

    /// Of parts in proportion, in one line.
    fn bar(&self, parts: &[(Tone, usize)]) -> Div {
        let total = parts.iter().map(|part| part.1).sum::<usize>().max(1) as f32;
        let parts = parts.iter().map(|(tone, count)| {
            let part = *count as f32 / total;
            div().h_full().min_w(px(2.0)).w(relative(part)).bg(self.fill(*tone))
        });
        let track = div().flex().gap(px(1.5)).h(px(4.0)).w_full().rounded_full();
        track.overflow_hidden().bg(self.theme.row_hovered).children(parts)
    }

    /// What is done on the page, once this view is no longer at work.
    /// A menu of the page's, where it was pressed.
    pub(super) fn menus(
        &self,
        entries: impl Fn(&Page, &gpui::App) -> Vec<Entry> + 'static,
    ) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static {
        let page = self.page.clone();
        move |event, _, cx| {
            let _ = page.update(cx, |page, cx| {
                let entries = entries(page, cx);
                page.open_menu(entries, event.position(), cx);
            });
        }
    }

    pub(super) fn presses(
        &self,
        does: impl Fn(&mut Page, &mut Context<Page>) + 'static,
    ) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static {
        let (page, does) = (self.page.clone(), std::rc::Rc::new(does));
        move |_, window, cx| {
            let (page, does) = (page.clone(), does.clone());
            window.defer(cx, move |window, cx| {
                let _ = page.update(cx, |page, cx| {
                    does(page, cx);
                    window.focus(&page.focus, cx);
                });
            });
        }
    }

    /// The server's version, its nodes, and what there is to look at.
    fn facts(&self, cx: &gpui::App) -> Div {
        let version = self.page.upgrade().and_then(|page| {
            let page = page.read(cx);
            Some(format!("Kubernetes {}", page.looks.as_ref()?.version.as_ref()?))
        });
        let nodes = self.overview.nodes;
        let nodes = nodes.map(|it| format!("{it} node{}", if it == 1 { "" } else { "s" }));
        let facts: Vec<_> = version.into_iter().chain(nodes).collect();
        let words = div().text_size(px(12.0)).font_weight(FontWeight::MEDIUM);
        let words = words.text_color(self.theme.text2).child(facts.join(" · "));
        let pill = self.overview.attention().map(|it| self.pill(it, Tone::Failed));
        let line = div().flex().flex_wrap().items_center().gap(px(8.0)).child(words);
        line.children(pill).children(self.health_pill())
    }

    fn counts(&self) -> Div {
        let cards = self.overview.counts.iter().map(|it| self.count(it)).collect::<Vec<_>>();
        let phases = PHASES.into_iter().filter_map(|phase| {
            let (_, count) = self.overview.phases.iter().find(|it| it.0 == phase)?;
            let words = self.small(format!("{phase} {count}")).text_color(self.theme.text2);
            let dot = self.dot(phase_tone(phase));
            Some(div().flex().items_center().gap(px(5.0)).child(dot).child(words))
        });
        let phases: Vec<_> = phases.collect();
        let phases = (!phases.is_empty()).then(|| {
            let line = div().flex().flex_wrap().items_center().gap(px(12.0));
            line.child(self.small("Pods by phase")).children(phases)
        });
        let cards = div().flex().flex_wrap().gap(px(12.0)).children(cards);
        div().flex().flex_col().gap(px(8.0)).child(cards).children(phases)
    }

    fn count(&self, count: &Count) -> Stateful<Div> {
        let (theme, kind) = (&self.theme, count.kind.to_string());
        let worst = [Tone::Failed, Tone::Waiting];
        let worst = worst.into_iter().find(|tone| count.bar.iter().any(|it| it.0 == *tone));
        let id = SharedString::from(format!("count {kind}"));
        let title = div().flex_1().text_size(px(11.0)).font_weight(FontWeight::MEDIUM);
        let title = title.text_color(theme.text2).child(count.title);
        let head = div().flex().items_center().gap(px(6.0)).child(title);
        let head = head.children(worst.map(|tone| self.dot(tone)));
        let total = div().text_size(px(20.0)).font_weight(FontWeight::SEMIBOLD);
        let total = total.text_color(theme.text).child(count.total.to_string());
        let line = div().id("line").min_h(px(30.0)).text_size(px(11.0)).child(count.line.clone());
        let line = if count.is_failing() {
            let (named, only) = (kind.clone(), format!("failing {kind}"));
            let shows = self.presses(move |page, cx| {
                page.show_kind(&named, cx);
                page.set_filter("is:failing", cx);
            });
            line.text_color(color(status::FAILED))
                .role(Role::Button)
                .debug_selector(move || only)
                .tooltip(tip(format!("Show only the {} that fail", count.title), theme))
                .hover(|it| it.underline())
                .on_click(move |event, window, cx| {
                    cx.stop_propagation();
                    shows(event, window, cx);
                })
        } else {
            line.text_color(theme.text3)
        };
        let hovered = theme.row_hovered;
        self.card()
            .id(id.clone())
            .debug_selector(move || id.to_string())
            .role(Role::Button)
            .aria_label(format!("{}: {}, {}", count.title, count.total, count.line))
            .flex_basis(px(150.0))
            .flex_grow(1.0)
            .p(px(12.0))
            .gap(px(6.0))
            .hover(move |it| it.bg(hovered))
            .tooltip(tip(format!("Show the {} list", count.title), theme))
            .on_click(self.presses(move |page, cx| page.show_kind(&kind, cx)))
            .child(head)
            .child(total)
            .child(self.bar(&count.bar))
            .child(line)
    }

    fn attention(&self) -> Option<Div> {
        let (theme, all) = (&self.theme, &self.overview.troubles);
        if all.is_empty() && self.overview.warnings.is_empty() {
            let fine = div().text_size(px(12.0)).text_color(theme.text2).child(ALL_FINE);
            let mark = icon(Icon::DONE, px(18.0), color(status::DONE));
            let words = div().flex_1().min_w_0().flex().flex_col().gap(px(4.0));
            let words = words.child(self.title("All fine")).child(fine);
            let line = div().flex().gap(px(8.0)).child(mark).child(words);
            // Not before everything was read.
            let is_known = self.is_whole && self.unread.is_empty();
            return is_known.then(|| self.card().child(line));
        }
        let count = (!all.is_empty()).then(|| self.pill(all.len().to_string(), Tone::Failed));
        let head = div().flex().items_center().gap(px(8.0));
        let head = head.child(self.title("Needs attention")).children(count);
        let card = self.card().child(head);
        if all.is_empty() {
            let words = div().text_size(px(12.0)).text_color(theme.text2).child(ONLY_WARNINGS);
            return Some(card.child(words));
        }
        let more = all.len().saturating_sub(SHOWN);
        let more =
            (more > 0).then(|| self.small(format!("and {more} more — the lists have them all")));
        let rows = all.iter().take(SHOWN).map(|it| self.trouble(it));
        let rows = div().flex().flex_col().mx(px(-8.0)).children(rows);
        let edge = color(status::FAILED).opacity(0.6);
        Some(card.border_color(edge).child(rows).children(more))
    }

    fn trouble(&self, trouble: &Trouble) -> Stateful<Div> {
        let (theme, id) = (&self.theme, trouble.id.as_ref());
        let name = SharedString::from(format!("trouble {}", trouble.title));
        let hovered = theme.row_hovered;
        let title = div().min_w_0().truncate().font_family(overterm_fonts::TEXT);
        let title = title.text_size(px(12.0)).text_color(theme.text);
        let place = id.namespace.map(|it| self.small(it.to_owned()).min_w_0().truncate());
        let (kind, opens) = (trouble.kind.clone(), trouble.id.clone());
        div()
            .id(name.clone())
            .debug_selector(move || name.to_string())
            .role(Role::Button)
            .aria_label(format!("{}: {}", trouble.title, trouble.why))
            .flex()
            .items_center()
            .gap(px(8.0))
            .h(px(26.0))
            .px(px(8.0))
            .rounded(px(6.0))
            .hover(move |it| it.bg(hovered))
            .tooltip(tip("Open its detail", theme))
            .on_click(self.presses(move |page, cx| page.open_kind(&kind, &opens, None, cx)))
            .child(self.dot(trouble.tone()))
            .child(title.child(trouble.title.clone()))
            .children(place)
            .child(div().flex_1())
            .child(self.pill(trouble.why.clone(), trouble.tone()))
    }

    fn usage(&self, cx: &mut Context<Self>) -> Option<Div> {
        let card = self.card().child(self.title("Usage of allocatable"));
        let note = self.usage.note.clone().map(|it| self.small(it));
        let Some(now) = &self.usage.now else {
            let has_samples = self.stand(cx).has.samples;
            let again = push("Try Again", false, &self.theme)
                .on_click(cx.listener(|this, _, _, cx| this.try_again(cx)));
            let again = has_samples.then(|| div().flex().child(again));
            return note.map(|note| card.child(note).children(again));
        };
        let meters = now.iter().map(|panel| self.meter(panel));
        let meters = div().flex().gap(px(16.0)).children(meters);
        Some(card.child(meters).children(note))
    }

    fn meter(&self, panel: &Panel) -> Div {
        let (theme, unit) = (&self.theme, panel.chart.unit);
        let last = |id: &str| panel.chart.series.iter().find(|it| it.id == id)?.last();
        let used = panel.chart.series.first().and_then(overterm_chart::Series::last);
        let whole = last("allocatable");
        let percent = used.zip(whole).and_then(|(a, b)| overterm_chart::percent(a, b));
        let tone = percent.and_then(heat);
        let say = |it: Option<f64>| it.map_or("–".into(), |it| unit.say(it));
        let ink = tone.map_or(theme.text, |tone| self.ink(tone));
        let large = percent.map_or_else(|| say(used), |it| format!("{it}%"));
        let large = div().text_size(px(20.0)).font_weight(FontWeight::SEMIBOLD).child(large);
        let bar = percent.map(|it| {
            let part = (it.clamp(0, 100) as f32) / 100.0;
            let fill = self.fill(tone.unwrap_or(Tone::Good));
            let filled = div().h_full().w(relative(part)).rounded_full().bg(fill);
            div().h(px(5.0)).w_full().rounded_full().bg(theme.row_hovered).child(filled)
        });
        let of = whole.map(|it| format!(" of {}", unit.say(it))).unwrap_or_default();
        let what = if unit == Unit::Cores { "CPU" } else { "Memory" };
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(5.0))
            .child(self.small(what).text_color(theme.text2))
            .child(large.text_color(ink))
            .children(bar)
            .child(self.small(format!("{}{of}", say(used))).truncate())
    }

    fn charts(&self, cx: &mut Context<Self>) -> Option<Div> {
        let (theme, usage) = (&self.theme, &self.usage);
        let stand = self.stand(cx);
        let nodes = &usage.nodes;
        if usage.panels.is_empty() && nodes.nodes.is_empty() && !stand.has.prometheus {
            let why = usage.trouble.clone().map(|it| self.small(it));
            return why.map(|why| self.card().child(self.title("Cluster usage")).child(why));
        }
        let ranges = stand.has.prometheus.then(|| {
            let ranges = Range::ALL.map(|range| {
                let is_offered = stand.has.offers(range);
                push(range_title(range), stand.range == range, theme)
                    .h(px(22.0))
                    .aria_selected(stand.range == range)
                    .tooltip(tip(help(range, stand.has), theme))
                    .when(!is_offered, |it| it.opacity(0.45).cursor_default())
                    .when(is_offered, |it| {
                        it.on_click(cx.listener(move |this, _, _, cx| this.pick_range(range, cx)))
                    })
            });
            div().flex().gap(px(2.0)).children(ranges)
        });
        let head = div().flex().flex_wrap().items_center().gap(px(12.0));
        let head = head.child(self.title("Cluster usage")).children(ranges);
        let panels: Vec<_> = usage.panels.iter().map(|it| self.panel(it, cx)).collect();
        let panels = div().flex().flex_wrap().gap(px(20.0)).children(panels);
        let waits = usage.panels.is_empty() && usage.trouble.is_none();
        let waits = waits.then(|| self.small("Asking Prometheus…"));
        let caption = if usage.is_read {
            span::caption(stand.source, stand.range)
        } else {
            "Sampled from metrics-server while the Overview shows"
        };
        let trouble = usage.trouble.clone();
        let card = self.card().child(head).child(panels).children(waits);
        let card = card.children(trouble.map(|it| self.small(it).text_color(theme.orange_text)));
        Some(card.child(self.small(caption)).children(self.nodes()))
    }

    fn panel(&self, panel: &Panel, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let title = div().font_weight(FontWeight::MEDIUM).child(panel.chart.title.clone());
        let now = panel.headline.clone();
        let now = now.map(|it| div().text_color(theme.text2).child(it));
        let chips = panel.chips.iter().map(|Chip { text, is_alert }| {
            let words = self.small(text.clone());
            words.when(*is_alert, |it| it.text_color(theme.orange_text))
        });
        let head = div().flex().flex_wrap().items_center().gap(px(8.0));
        let head = head.child(title).children(now).children(chips);
        let id = panel.id.clone();
        let has_lines = panel.chart.series.iter().any(|it| !it.runs.is_empty());
        let view = self.drawn.get(&panel.id).filter(|_| has_lines).map(|view| {
            let right = MouseButton::Right;
            let opens = cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                this.open_chart_menu(&id, event, cx);
            });
            div().h(px(CHART)).on_mouse_down(right, opens).child(view.clone())
        });
        let why = panel.why.clone().map(|it| self.small(it));
        div()
            .flex_basis(px(HALF))
            .flex_grow(1.0)
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(head)
            .children(view)
            .children(why)
    }

    fn open_chart_menu(&self, id: &str, event: &MouseDownEvent, cx: &mut Context<Self>) {
        let Some(view) = self.drawn.get(id).map(|it| it.read(cx)) else { return };
        let copies = |words: &'static str, text: String| {
            let page = self.page.clone();
            Entry::from(MenuItem::new(words, move |_, cx| {
                let _ = page.update(cx, |page, cx| {
                    page.copy(text.clone(), cx);
                    page.say("Copied.", cx);
                });
            }))
        };
        let mut entries = vec![copies("Copy Values as CSV", view.chart().csv(&view.hidden()))];
        entries.extend(self.promql_of(id, cx).map(|it| copies("Copy PromQL", it)));
        entries.extend(self.panel_shown(id).cloned().map(|panel| {
            let page = self.page.clone();
            Entry::from(MenuItem::new("Ask an Agent About This Chart…", move |_, cx| {
                let _ = page.update(cx, |it, cx| {
                    it.ask_about_panel(&panel, "the whole cluster", None, cx);
                });
            }))
        }));
        let (page, at) = (self.page.clone(), event.position);
        cx.defer(move |cx| {
            let _ = page.update(cx, |page, cx| page.open_menu(entries, at, cx));
        });
    }

    /// A row for each node, with a cell for each part of the time.
    fn nodes(&self) -> Option<Div> {
        let (theme, nodes) = (&self.theme, &self.usage.nodes);
        if nodes.nodes.is_empty() {
            // Mostly it is what a chart above says already.
            let is_said =
                |why: &String| self.usage.panels.iter().any(|it| it.why.as_ref() == Some(why));
            return nodes.why.clone().filter(|why| !is_said(why)).map(|why| self.small(why));
        }
        let caption = if self.usage.is_read {
            "Nodes over the range, of allocatable"
        } else {
            "Nodes, the last 15 min of allocatable — sampled while shown"
        };
        let wide = px(CELLS.0 + 46.0);
        let head = div().flex().gap(px(10.0)).child(div().flex_none().w(px(NAME)));
        let head = head.child(self.small("CPU").w(wide)).child(self.small("Memory").w(wide));
        let rows = nodes.nodes.iter().map(|node| {
            let id = SharedString::from(format!("node {}", node.name));
            let strips = [("CPU", &node.cpu), ("Memory", &node.memory)].map(|(what, strip)| {
                let Some(strip) = strip else { return self.small("–").w(wide) };
                let now = strip.now().map_or("–".into(), |it| format!("{:.0}%", it * 100.0));
                let said = strip_said(&node.name, what, strip);
                let drawn = div().id(what).aria_label(said.clone()).tooltip(tip(said, theme));
                let bars = cells(strip.cells.clone().into(), Some(1.0), theme);
                let drawn = drawn.child(bars.flex_none().w(px(CELLS.0)).h(px(CELLS.1)));
                let now = self.small(now).w(px(38.0)).text_right().text_color(theme.text2);
                div().flex_none().w(wide).flex().items_center().gap(px(5.0)).child(drawn).child(now)
            });
            let name = node.name.clone();
            let title = div()
                .id(id.clone())
                .debug_selector(move || id.to_string())
                .role(Role::Button)
                .flex_none()
                .w(px(NAME))
                .truncate()
                .font_family(overterm_fonts::TEXT)
                .text_size(px(11.0))
                .text_color(theme.accent_text)
                .hover(|it| it.underline())
                .tooltip(tip("Opens the node's Metrics tab", theme))
                .on_click(self.presses(move |page, cx| page.open_node_charts(&name, cx)))
                .child(node.name.clone());
            let row = div().flex().items_center().gap(px(10.0)).h(px(18.0));
            row.child(title).children(strips)
        });
        let rows: Vec<_> = rows.collect();
        let more = (nodes.more > 0).then(|| {
            self.small(format!(
                "The 50 most used of {} nodes; the rest are in the Nodes list.",
                nodes.nodes.len() + nodes.more
            ))
        });
        // A narrow card scrolls them, and never the page.
        let grid = div().flex().flex_col().child(head).children(rows);
        let grid = div().id("node strips").overflow_x_scroll().child(grid);
        let all = div().flex().flex_col().gap(px(4.0)).pt(px(4.0));
        Some(all.child(self.small(caption)).child(grid).children(more))
    }

    fn applications(&self) -> Option<Div> {
        let (all, bare) = (&self.overview.applications, self.overview.unlabelled);
        if all.is_empty() && bare == 0 {
            return None;
        }
        let head = div().flex().items_center().gap(px(8.0)).child(self.title("Applications"));
        let mut card = self.card().child(head.child(self.small("by app.kubernetes.io labels")));
        let shown = Application::first(all, APPLICATIONS);
        let left = all.len() - shown.len();
        for whole in shown.chunk_by(|a, b| a.part_of == b.part_of) {
            let name = whole.first().and_then(|it| it.part_of.clone());
            let name = name.map(|it| self.small(it).font_weight(FontWeight::SEMIBOLD));
            let each = whole.iter().map(|it| self.application(it));
            let each = div().flex().flex_wrap().gap(px(8.0)).children(each);
            card = card.children(name).child(each);
        }
        let left = (left > 0)
            .then(|| self.small(format!("and {left} more — the lists have their workloads")));
        let bare = (bare > 0).then(|| {
            let (them, carry) = if bare == 1 { ("", "carries") } else { ("s", "carry") };
            self.small(format!(
                "{bare} workload{them} {carry} no app.kubernetes.io/name or instance label."
            ))
        });
        Some(card.children(left).children(bare))
    }

    fn application(&self, it: &Application) -> Stateful<Div> {
        let (theme, not_ready) = (&self.theme, it.not_ready());
        let tone = if not_ready > 0 { Tone::Failed } else { Tone::Good };
        let says = if not_ready > 0 { format!("{not_ready} not ready") } else { "ready".into() };
        let members: Vec<_> = it
            .members
            .iter()
            .map(|it| {
                let kind = &it.kind.resource;
                format!("{}/{}", kind.strip_suffix('s').unwrap_or(kind), it.name)
            })
            .collect();
        let instance = it.instance.clone().filter(|instance| *instance != it.name);
        let namespace = it.namespace.clone().filter(|_| self.scope.names().len() != 1);
        let count = members.len();
        let count = format!("{count} workload{}", if count == 1 { "" } else { "s" });
        let place: Vec<_> = instance.into_iter().chain(namespace).chain([count]).collect();
        let name = div().flex_1().min_w_0().truncate().text_size(px(12.0));
        let name = name.font_weight(FontWeight::SEMIBOLD).text_color(theme.text);
        let says = self.small(says).flex_none().text_color(self.ink(tone));
        let head = div().flex().items_center().gap(px(6.0)).child(self.dot(tone));
        let edge = if not_ready > 0 { self.fill(tone).opacity(0.75) } else { theme.border };
        let id = [it.namespace.as_deref(), it.instance.as_deref(), Some(&it.name)];
        let id = id.into_iter().flatten().collect::<Vec<_>>().join("/");
        div()
            .id(SharedString::from(format!("application {id}")))
            .flex_basis(px(190.0))
            .flex_grow(1.0)
            .max_w(px(320.0))
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .p(px(12.0))
            .rounded(px(8.0))
            .border_1()
            .border_color(edge)
            .bg(theme.row_hovered)
            .tooltip(tip(members.join("\n"), theme))
            .child(head.child(name.child(it.name.clone())).child(says))
            .child(self.small(place.join(" · ")).truncate())
            .child(
                self.small(members.join(", "))
                    .truncate()
                    .font_family(overterm_fonts::TEXT)
                    .text_color(theme.text2),
            )
    }

    fn warnings(&self) -> Option<Div> {
        let all = &self.overview.warnings;
        let head = div().flex().items_center().gap(px(8.0)).child(self.title("Warning events"));
        let head = head.child(self.small("the last hour"));
        let rows = all.iter().enumerate().map(|(at, it)| self.warning(at, it));
        let rows = div().flex().flex_col().children(rows);
        (!all.is_empty()).then(|| self.card().child(head).child(rows))
    }

    fn warning(&self, at: usize, it: &Warning) -> Div {
        let theme = &self.theme;
        let age = it.at.map(|at| time::said((wall() - at).max(0) / 1_000)).unwrap_or_default();
        let place = it.namespace.iter().map(|it| format!("{it}/")).collect::<String>();
        let object = div().flex_1().min_w_0().truncate().font_family(overterm_fonts::TEXT);
        let object = object.text_size(px(12.0)).text_color(theme.text);
        let count = it.count.filter(|count| *count > 1);
        let count = count.map(|it| self.small(format!("×{it}")).flex_none());
        let head = div().flex().items_center().gap(px(8.0));
        let head = head.child(self.pill(it.reason.clone(), Tone::Waiting));
        let head = head.child(object.child(format!("{place}{}", it.object))).children(count);
        let message = div().text_size(px(12.0)).text_color(theme.text2).line_clamp(2);
        let words = div().flex_1().min_w_0().flex().flex_col().gap(px(4.0));
        let words = words.child(head).child(message.child(it.message.clone()));
        let age = self.small(age).flex_none().w(px(44.0)).text_right().pt(px(2.0));
        div()
            .flex()
            .gap(px(8.0))
            .py(px(8.0))
            .when(at > 0, |it| it.border_t_1().border_color(theme.border))
            .child(age)
            .child(words)
    }

    fn not_read(&self, cx: &mut Context<Self>) -> Option<Div> {
        if self.unread.is_empty() {
            return None;
        }
        let lines = self.unread.iter().map(|(what, why)| self.small(format!("{what}: {why}")));
        let again = push("Try Again", false, &self.theme)
            .on_click(cx.listener(|this, _, _, cx| this.try_again(cx)));
        let card = self.card().child(self.title("Not read")).children(lines);
        Some(card.child(div().flex().child(again)))
    }
}

impl Render for Glance {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let half =
            |card: Option<Div>| card.map(|it| it.flex_basis(px(HALF)).flex_grow(1.0).min_w_0());
        let halves = [half(self.attention()), half(self.usage(cx))].into_iter().flatten();
        let paired = div().flex().flex_wrap().items_start().gap(px(14.0));
        let paired = paired.children(halves);
        div().id("overview").size_full().overflow_y_scroll().track_scroll(&self.scroll).child(
            div()
                .flex()
                .flex_col()
                .gap(px(14.0))
                .px(px(16.0))
                .pb(px(20.0))
                .child(self.facts(cx))
                .child(self.counts())
                .child(paired)
                .children(self.pinned_drawn())
                .children(self.deploys())
                .children(self.health(cx))
                .children(self.charts(cx))
                .children(self.applications())
                .children(self.warnings())
                .children(self.not_read(cx)),
        )
    }
}
