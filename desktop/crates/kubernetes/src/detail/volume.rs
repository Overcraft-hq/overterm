//! What is in a claim's volume, on its Overview: against its size, when it is full if it goes
//! on, and how many files it has room for. Prometheus' word, where the person said that the
//! context has one; asked for only while that shows.

use std::sync::Arc;

use gpui::{Context as Cx, Div, Entity, div, prelude::*, px};
use overterm_chart_view::{ChartView, Pointer};
use overterm_kube::settings::Use;
use overterm_kube_charts::{Panel, volume};
use overterm_kube_detail::tab::Tab;
use overterm_kube_prometheus::reads::{Reading, Shown as Read, What, When};
use overterm_kube_prometheus::span::Range;
use overterm_window::{push, tip};

use super::metrics::span::{self, Has, Source};
use super::metrics::view::{column, help, note, title};
use super::metrics::zone;
use super::view::caption;
use crate::numbers::Stands;
use crate::page::Page;

const INODES: &str = "kubelet_volume_stats_inodes_used against _inodes. Read only while shown.";
/// Without samples of our own there is nothing newer than what Prometheus has.
const HAS: Has = Has { samples: false, prometheus: true };

/// What was made of it.
#[derive(Default)]
pub struct Filled {
    pub has_inodes: bool,
    panels: Vec<Panel>,
    views: Vec<(String, Entity<ChartView>)>,
    pointer: Option<Entity<Pointer>>,
    /// Why it couldn't be read.
    trouble: Option<String>,
}

impl Filled {
    pub fn panels(&self) -> &[Panel] {
        &self.panels
    }
}

impl Page {
    /// The claim whose volume the Overview says: its namespace and its name.
    fn claim_shown(&self) -> Option<(String, String)> {
        let looks = self.looks.as_ref()?;
        if !self.is_shown
            || self.tab != Tab::Overview
            || Use::of(&looks.context.settings) == Use::Off
        {
            return None;
        }
        let place = &self.opened_detail()?.place;
        let is_claim =
            place.kind.group.is_empty() && place.kind.resource == "persistentvolumeclaims";
        Some((place.namespace.clone().filter(|_| is_claim)?, place.name.clone()))
    }

    fn volume_when(&self) -> When {
        When::Last(HAS.range(self.charting.range))
    }

    /// What Prometheus is asked of it.
    pub(super) fn volume_wanted(&self) -> Vec<Read> {
        let Some((namespace, claim)) = self.claim_shown() else { return Vec::new() };
        let when = self.volume_when();
        let has_inodes = self.opened_detail().is_some_and(|it| it.volume.has_inodes);
        let of = |what| Read { what, when };
        let inodes = What::Inodes { namespace: namespace.clone(), claim: claim.clone() };
        let filled = of(What::Volume { namespace, claim });
        std::iter::once(filled).chain(has_inodes.then(|| of(inodes))).collect()
    }

    /// Makes the charts of what was read so far.
    pub(super) fn draw_volume(&mut self, cx: &mut Cx<Self>) {
        let wanted = self.volume_wanted();
        let Some((namespace, claim)) = self.claim_shown() else { return };
        let (id, theme) = (format!("{namespace}/{claim}"), self.theme);
        let Some(looks) = &mut self.looks else { return };
        let numbers = looks.numbers.read(cx);
        let (mut panels, mut trouble) = (Vec::new(), None);
        if let Some(reads) = numbers.reads() {
            reads.read(|reads| {
                let from = reads.profile().and_then(|it| it.kept_from);
                let readings = wanted.iter().filter_map(|it| Some((&it.what, reads.reading(it)?)));
                for (what, reading) in readings {
                    let problem = reading.problem.as_ref();
                    let problem = problem.map(|it| format!("Prometheus couldn't be read: {it}"));
                    trouble = trouble.take().or(problem);
                    if reading.span.is_none() {
                        continue;
                    }
                    let made: fn(&Reading, &str, _, _) -> Panel = match what {
                        What::Inodes { .. } => volume::inodes,
                        _ => volume::filled,
                    };
                    panels.push(made(reading, &id, from, zone()));
                }
                trouble = reads.why_not().map(ToOwned::to_owned).or(trouble.take());
            });
        } else if let Stands::Not(why) = numbers.stands() {
            trouble = Some(why);
        }
        let Some(opened) = &mut looks.opened else { return };
        let filled = &mut opened.volume;
        let pointer = filled.pointer.get_or_insert_with(|| cx.new(|_| Pointer::default())).clone();
        filled.views.retain(|(id, _)| panels.iter().any(|it| it.id == *id));
        for panel in &panels {
            let chart = Arc::new(panel.chart.clone());
            if let Some((_, view)) = filled.views.iter().find(|it| it.0 == panel.id) {
                view.update(cx, |view, cx| view.set_chart(chart, cx));
                continue;
            }
            let view = cx.new(|cx| ChartView::new(chart, pointer.clone(), zone(), &theme, cx));
            filled.views.push((panel.id.clone(), view));
        }
        (filled.panels, filled.trouble) = (panels, trouble);
        cx.notify();
    }

    /// The theme is another.
    pub(super) fn color_volume(&self, cx: &mut Cx<Self>) {
        let theme = self.theme;
        for (_, view) in self.opened_detail().iter().flat_map(|it| &it.volume.views) {
            view.update(cx, |view, cx| view.apply(&theme, cx));
        }
    }

    fn toggle_inodes(&mut self, cx: &mut Cx<Self>) {
        let Some(opened) = self.opened_detail_mut() else { return };
        opened.volume.has_inodes ^= true;
        self.chart_again(cx);
    }

    /// What was asked for one of its charts.
    pub(super) fn volume_promql(&self, panel: &str, cx: &gpui::App) -> Option<String> {
        let is_inodes = panel.strip_prefix("volume/")?.ends_with("/inodes");
        let mut wanted = self.volume_wanted().into_iter();
        let wanted = wanted.find(|it| matches!(it.what, What::Inodes { .. }) == is_inodes)?;
        self.looks.as_ref()?.numbers.read(cx).reads()?.read(|reads| {
            let queries = &reads.reading(&wanted)?.plan.queries;
            Some(queries.iter().map(|it| &*it.text).collect::<Vec<_>>().join("\n"))
        })
    }

    pub(super) fn volume_drawn(&self, cx: &mut Cx<Self>) -> Option<Div> {
        self.claim_shown()?;
        let (theme, filled) = (&self.theme, &self.opened_detail()?.volume);
        let shown = HAS.range(self.charting.range);
        let ranges = Range::ALL.map(|range| {
            push(title(range), shown == range, theme)
                .h(px(22.0))
                .aria_selected(shown == range)
                .tooltip(tip(help(range, HAS), theme))
                .on_click(cx.listener(move |this, _, _, cx| this.pick_range(range, cx)))
        });
        let inodes = push("Inodes", filled.has_inodes, theme)
            .h(px(22.0))
            .debug_selector(|| "volume inodes".into())
            .aria_selected(filled.has_inodes)
            .tooltip(tip(INODES, theme))
            .on_click(cx.listener(|this, _, _, cx| this.toggle_inodes(cx)));
        let head = div().flex().flex_wrap().items_center().gap(px(8.0));
        let head = head.child(caption("Volume usage", theme));
        let head = head.child(div().flex().gap(px(2.0)).children(ranges)).child(inodes);
        let panels = filled.panels.iter().map(|panel| {
            let view = filled.views.iter().find(|it| it.0 == panel.id).map(|it| &it.1);
            self.panel_with(panel, view, cx)
        });
        let panels: Vec<_> = panels.collect();
        let trouble = filled.trouble.clone();
        let waits = (panels.is_empty() && trouble.is_none()).then(|| "Asking Prometheus…".into());
        let said = trouble.or(waits).map(|it| note(it, theme));
        let from = (!panels.is_empty())
            .then(|| note(span::caption(Source::Prometheus(self.volume_when()), shown), theme));
        Some(column().flex_none().child(head).children(panels).children(said).children(from))
    }

    #[cfg(test)]
    pub fn volume_said(&self) -> Vec<String> {
        let filled = self.opened_detail().map(|it| &it.volume);
        let panels = filled.iter().flat_map(|it| &it.panels);
        panels.map(|it| format!("{} {}", it.id, it.headline.as_deref().unwrap_or("–"))).collect()
    }
}
