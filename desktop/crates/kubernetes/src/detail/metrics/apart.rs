//! One chart by itself in the window's place at the right, beside a terminal: the tab's own,
//! from the same numbers. Nothing more is asked for it.
//!
//! While it shows there, its tab goes on being read, whether the page is on screen or not.
//! Once the page is on something else the chart stays as it was, with the time it is from.

use std::sync::Arc;

use gpui::accesskit::Role;
use gpui::{
    AnyView, App, Context as Cx, Entity, FocusHandle, FontWeight, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, Render, Subscription, Window, div, prelude::*, px,
};
use overterm_chart_view::{ChartEvent, ChartView, Pointer};
use overterm_kube_charts::page::Later;
use overterm_kube_charts::{Panel as Chart, page};
use overterm_kube_detail::object::Place;
use overterm_kube_detail::tab::Tab;
use overterm_window::{
    About, ChromeTheme, Entry, Front, Icon, MenuItem, Panel, Stands, Workspace, button, push, tip,
};

use super::{span, zone};
use crate::clusters::wall;
use crate::going::{Going, To};
use crate::page::Page;
use crate::panel::Kubernetes;
use crate::switcher::on_page;

pub static KUBERNETES_CHART: About = About {
    id: "kubernetes-chart",
    name: "Kubernetes Chart",
    icon: Icon::GRAPH,
    key: None,
    stands: Stands::Right,
    commands: &[],
};

const NONE: &str = "Expand a chart of an object's Metrics tab, and it stands here.";
const AGAIN: &str = "The page again, on this chart's Metrics tab";

/// The chart that stands apart, as the page knows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Lent {
    context: String,
    place: Place,
    id: String,
    /// The group that is asked for only while it is on the screen.
    later: Option<Later>,
}

impl Page {
    /// Whether the chart that stands apart is of what the page is on.
    pub fn is_lending(&self) -> bool {
        let Some((lent, looks)) = self.lent.as_ref().zip(self.looks.as_ref()) else { return false };
        self.tab == Tab::Metrics
            && looks.context.name == lent.context
            && looks.opened.as_ref().is_some_and(|it| it.place == lent.place)
    }

    pub(super) fn lent_later(&self) -> Option<Later> {
        self.lent.as_ref().filter(|_| self.is_lending())?.later
    }

    /// Its numbers are read for as long as it stands there, whether the page shows or not.
    fn lend(&mut self, lent: Option<Lent>, cx: &mut Cx<Self>) {
        if self.lent == lent {
            return;
        }
        let was_looked_at = self.is_looked_at();
        self.lent = lent;
        self.lent_another(was_looked_at, cx);
    }

    /// The page with the chart's own tab open.
    fn show_lent(&mut self, lent: Lent, cx: &mut Cx<Self>) {
        if self.is_lending() && self.lent.as_ref() == Some(&lent) {
            return;
        }
        let namespace = lent.place.namespace.clone().unwrap_or_default();
        self.go_to(Going { context: lent.context, namespace, to: To::Charts(lent.place) }, cx);
    }

    /// Puts one of its charts at the right of the window.
    pub fn expand(&mut self, id: &str, cx: &mut Cx<Self>) {
        let Some(looks) = &self.looks else { return };
        let Some(opened) = &looks.opened else { return };
        let Some(charts) = &opened.charts else { return };
        let has = |group: &page::Group| group.panels.iter().any(|it| it.id == id);
        let later = charts.later.iter().find(|it| it.1.as_ref().is_some_and(has)).map(|it| it.0);
        let (context, place) = (looks.context.name.clone(), opened.place.clone());
        self.lend(Some(Lent { context, place, id: id.to_owned(), later }), cx);
        let (own, workspace) = (self.own, self.window.clone());
        cx.defer(move |cx| {
            let _ = own.update(cx, |_, window, cx| {
                let _ = workspace.update(cx, |it, cx| {
                    it.show_aside(KUBERNETES_CHART.id, window, cx);
                });
            });
        });
    }
}

/// What it was drawn from last.
struct Kept {
    lent: Lent,
    panel: Chart,
    container: Option<String>,
    view: Entity<ChartView>,
    caption: String,
    /// When it was so, and whether it still is.
    at: i64,
    is_live: bool,
    _hears: Subscription,
}

pub struct Apart {
    page: Entity<Page>,
    window: gpui::WeakEntity<Workspace>,
    theme: ChromeTheme,
    focus: FocusHandle,
    kept: Option<Kept>,
    _hears: Subscription,
}

impl Apart {
    fn new(page: Entity<Page>, cx: &mut Cx<Self>) -> Self {
        let (window, theme) = (page.read(cx).window.clone(), page.read(cx).theme);
        let _hears = cx.observe(&page, |this, _, cx| this.look(cx));
        let focus = cx.focus_handle();
        Self { page, window, theme, focus, kept: None, _hears }
    }

    /// The chart as the page has it now.
    fn look(&mut self, cx: &mut Cx<Self>) {
        let page = self.page.read(cx);
        let Some(lent) = page.lent.clone() else { return };
        let is_live = page.is_lending();
        let shown = page.panel_shown(&lent.id).filter(|_| is_live);
        let shown = shown.map(|(panel, container)| (panel.clone(), container.map(str::to_owned)));
        let caption = page.stand_of_charts(cx).map(|it| span::caption(it.source, it.range));
        let is_same = self.kept.as_ref().is_some_and(|it| it.lent == lent);
        let Some((panel, container)) = shown else {
            if let Some(kept) = self.kept.as_mut().filter(|it| is_same && it.is_live) {
                kept.is_live = false;
                cx.notify();
            }
            return;
        };
        let chart = Arc::new(panel.chart.clone());
        let caption = caption.unwrap_or_default().to_owned();
        if let Some(kept) = self.kept.as_mut().filter(|_| is_same) {
            if kept.is_live && kept.panel == panel && kept.caption == caption {
                return;
            }
            kept.view.update(cx, |it, cx| it.set_chart(chart, cx));
            (kept.panel, kept.caption) = (panel, caption);
            (kept.at, kept.is_live) = (wall(), true);
            return cx.notify();
        }
        let theme = self.theme;
        // Its own: the tab's charts aren't beside it.
        let pointer = cx.new(|_| Pointer::default());
        let view = cx.new(|cx| ChartView::new(chart, pointer, zone(), &theme, cx).zooms());
        let _hears = cx.subscribe(&view, |this, _, event, cx| this.said(event, cx));
        let at = wall();
        self.kept = Some(Kept { lent, panel, container, view, caption, at, is_live: true, _hears });
        cx.notify();
    }

    fn said(&mut self, event: &ChartEvent, cx: &mut Cx<Self>) {
        if self.kept.as_ref().is_some_and(|it| it.is_live) {
            self.page.update(cx, |it, cx| it.chart_said(event, cx));
        }
    }

    fn show_page(&self, window: &mut Window, cx: &mut Cx<Self>) {
        let Some(lent) = self.kept.as_ref().map(|it| it.lent.clone()) else { return };
        on_page(window, cx, move |page, _, cx| page.show_lent(lent, cx));
    }

    /// The place is given back, and nothing is kept of the chart.
    fn close(&mut self, window: &mut Window, cx: &mut Cx<Self>) {
        self.kept = None;
        let workspace = self.window.clone();
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| {
                it.close_aside(KUBERNETES_CHART.id, window, cx);
            });
        });
    }

    fn open_menu(&self, event: &MouseDownEvent, window: &mut Window, cx: &mut Cx<Self>) {
        cx.stop_propagation();
        let Some(kept) = &self.kept else { return };
        let (view, lent) = (kept.view.clone(), kept.lent.clone());
        let entries = match kept.is_live {
            true => self.page.update(cx, |it, cx| it.chart_menu(&lent.id, &view, true, cx)),
            false => {
                let text = view.read(cx).chart().csv(&view.read(cx).hidden());
                let page = self.page.clone();
                let copy = move |_: &mut Window, cx: &mut App| {
                    page.update(cx, |it, cx| it.copy(text.clone(), cx));
                };
                vec![Entry::from(MenuItem::new("Copy Values as CSV", copy))]
            }
        };
        let (workspace, at) = (self.window.clone(), event.position);
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| it.open_menu(entries, at, window, cx));
        });
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Cx<Self>) {
        self.page.update(cx, |it, cx| it.touched(cx));
        if event.keystroke.key != "escape" || event.keystroke.modifiers.modified() {
            return;
        }
        cx.stop_propagation();
        // As on the tab: a closer look is left first.
        let is_live = self.kept.as_ref().is_some_and(|it| it.is_live);
        if !is_live || !self.page.update(cx, |it, cx| it.leave_closer(cx)) {
            self.close(window, cx);
        }
    }

    #[cfg(test)]
    pub fn says(&self) -> Option<(String, bool)> {
        self.kept.as_ref().map(|it| (it.lent.id.clone(), it.is_live))
    }
}

impl Render for Apart {
    fn render(&mut self, _: &mut Window, cx: &mut Cx<Self>) -> impl IntoElement {
        let theme = self.theme;
        let whole = div()
            .id("kubernetes chart")
            .role(Role::Group)
            .aria_label("Kubernetes chart")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            // Whoever reads it is there.
            .on_mouse_move(cx.listener(|this, _: &MouseMoveEvent, _, cx| {
                this.page.update(cx, |it, cx| it.touched(cx));
            }))
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.term)
            .text_color(theme.text)
            .text_size(px(12.0));
        let Some(kept) = &self.kept else {
            let none = div().size_full().flex().items_center().justify_center().p(px(24.0));
            return whole.child(none.text_color(theme.text3).child(NONE));
        };
        let of = &kept.lent.place;
        let namespace = of.namespace.as_ref().map(|it| format!("{it}/")).unwrap_or_default();
        let whose = format!("{namespace}{} · {}", of.name, kept.lent.context);
        let title = match &kept.container {
            Some(container) => format!("{container} · {}", kept.panel.chart.title),
            None => kept.panel.chart.title.clone(),
        };
        let head = div()
            .flex_none()
            .h(px(34.0))
            .px(px(12.0))
            .flex()
            .items_center()
            .gap(px(8.0))
            .border_b_1()
            .border_color(theme.border)
            .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).child(title))
            .child(div().flex_1().min_w_0().truncate().text_color(theme.text3).child(whose))
            .child(
                push("Show in Kubernetes", false, &theme)
                    .h(px(22.0))
                    .debug_selector(|| "Show in Kubernetes".into())
                    .tooltip(tip(AGAIN, &theme))
                    .on_click(cx.listener(|this, _, window, cx| this.show_page(window, cx))),
            )
            .child(
                button("close the chart", Icon::CLOSE, px(22.0), "Close  Esc", &theme)
                    .debug_selector(|| "close the chart".into())
                    .on_click(cx.listener(|this, _, window, cx| this.close(window, cx))),
            );
        let headline = kept.panel.headline.clone().filter(|_| kept.is_live);
        let chips = kept.panel.chips.iter().map(|it| {
            let ink = if it.is_alert { theme.orange_text } else { theme.text2 };
            div().text_color(ink).child(it.text.clone())
        });
        let caption = match kept.is_live {
            true => kept.caption.clone(),
            false => format!(
                "As of {}: the page is on something else now, so nothing is read for it. Show \
                 in Kubernetes follows it again.",
                zone().clock(kept.at)
            ),
        };
        let page = self.page.read(cx);
        let closer = page.closer_look().filter(|_| kept.is_live).map(|words| {
            let page = self.page.clone();
            let reset = push("Reset", false, &theme).h(px(22.0)).on_click(move |_, _, cx| {
                page.update(cx, |it, cx| {
                    it.leave_closer(cx);
                });
            });
            div().flex().items_center().gap(px(6.0)).child(words).child(reset)
        });
        let paused = (kept.is_live && page.charting.is_paused).then(|| {
            let page = self.page.clone();
            let resume = push("Resume", false, &theme)
                .h(px(22.0))
                .on_click(move |_, _, cx| page.update(cx, |it, cx| it.resume(cx)));
            let words = div().text_color(theme.orange_text).child("Paused");
            div().flex().items_center().gap(px(6.0)).child(words).child(resume)
        });
        let line = div().flex_none().flex().flex_wrap().items_center().gap(px(8.0));
        let line = line.children(headline).children(chips).children(closer).children(paused);
        let caption = div().flex_none().text_size(px(11.0)).text_color(theme.text3).child(caption);
        let chart = div()
            .flex_1()
            .min_h_0()
            .on_mouse_down(MouseButton::Right, cx.listener(Self::menu_opens))
            .child(kept.view.clone());
        let body = div().flex_1().min_h_0().p(px(12.0)).flex().flex_col().gap(px(8.0));
        whole.child(head).child(body.child(line).child(chart).child(caption))
    }
}

impl Apart {
    fn menu_opens(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Cx<Self>) {
        self.open_menu(event, window, cx);
    }
}

/// The place as a window has it.
pub struct KubernetesChart(pub(crate) Entity<Apart>);

impl KubernetesChart {
    pub fn new(page: &Kubernetes, cx: &mut Cx<Workspace>) -> Self {
        let page = page.0.clone();
        Self(cx.new(|cx| Apart::new(page, cx)))
    }
}

impl Panel for KubernetesChart {
    fn about(&self) -> &'static About {
        &KUBERNETES_CHART
    }

    fn view(&self) -> AnyView {
        self.0.clone().into()
    }

    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.0.read(cx).focus.clone()
    }

    fn set_shown(&self, shown: bool, _: &mut Window, cx: &mut App) {
        self.0.update(cx, |it, cx| {
            let kept = it.kept.as_ref().filter(|_| shown).map(|it| it.lent.clone());
            it.page.update(cx, |page, cx| {
                // One that was just asked for comes before the one that stood here.
                if !shown || page.lent.is_none() {
                    page.lend(kept, cx);
                }
            });
            if let Some(kept) = it.kept.as_mut().filter(|_| !shown) {
                kept.is_live = false;
            }
            it.look(cx);
            cx.notify();
        });
    }

    /// It is about a cluster, whatever tab is in front.
    fn look_at(&self, _: &Front, _: &mut Window, _: &mut App) {}

    fn apply(&self, theme: &ChromeTheme, cx: &mut App) {
        self.0.update(cx, |it, cx| {
            it.theme = *theme;
            if let Some(kept) = &it.kept {
                kept.view.update(cx, |it, cx| it.apply(theme, cx));
            }
            cx.notify();
        });
    }

    /// There is a chart in it, or nothing to press for.
    fn is_offered(&self, cx: &App) -> bool {
        self.0.read(cx).kept.is_some()
    }
}
