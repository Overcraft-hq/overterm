//! A CronJob's runs: when it comes round next, and how the Jobs it made went.

use gpui::{AnyElement, Context, FontWeight, SharedString, div, prelude::*, px};
use overterm_kube_detail::health::Severity;
use overterm_kube_detail::object::Link;
use overterm_kube_detail::runs::{Outcome, Run};
use overterm_kube_detail::schedule::Next;
use overterm_kube_detail::tab::Tab;
use overterm_kube_rows::time;
use overterm_window::{Icon, color, icon, push, status, tip};

use super::events::counted;
use super::view::{alone, bar, failed};
use crate::clusters::wall;
use crate::page::Page;

const NONE: &str = "No runs kept: none of the namespace's Jobs is this CronJob's.";

fn when(next: Option<Next>, now: i64) -> String {
    match next {
        Some(Next::At { at, said, zone, is_assumed }) => {
            let zone = match is_assumed {
                true => "UTC, assumed: no time zone is set, the controller's own counts".into(),
                false => zone,
            };
            let left = time::said((at - now).max(0) / 1_000);
            format!("Next run in {left} · {said} ({zone})")
        }
        Some(Next::Suspended) => "Suspended: no run is scheduled".into(),
        Some(Next::Unreadable(written)) => {
            format!("Its schedule ({written}) can't be read here: next run unknown")
        }
        Some(Next::Never) => "Its schedule never comes round in the next five years".into(),
        None => "Its runs, newest first".into(),
    }
}

/// `started 5m ago · ran 42s · pods: 1 failed`.
fn about(run: &Run, now: i64) -> String {
    let said = |millis: i64| time::said(millis.max(0) / 1_000);
    let mut parts = Vec::new();
    if let Some(at) = run.started.or_else(|| run.at()) {
        let began = if run.started.is_some() { "started" } else { "made" };
        parts.push(format!("{began} {} ago", said(now - at)));
    }
    if let Some(took) = run.took(now) {
        let ran = if run.is_finished() { "ran" } else { "running" };
        parts.push(format!("{ran} {}", said(took)));
    }
    let pods = run.pods.into_iter().zip(["active", "succeeded", "failed"]);
    let pods: Vec<_> = pods.filter(|it| it.0 > 0).map(|it| format!("{} {}", it.0, it.1)).collect();
    if !pods.is_empty() {
        parts.push(format!("pods: {}", pods.join(", ")));
    }
    if parts.is_empty() { "not started".into() } else { parts.join(" · ") }
}

fn word(outcome: &Outcome) -> String {
    match outcome {
        Outcome::Running => "Running".into(),
        Outcome::Succeeded => "Succeeded".into(),
        Outcome::Failed(why) if why.is_empty() => "Failed".into(),
        Outcome::Failed(why) => format!("Failed: {why}"),
        Outcome::Suspended => "Suspended".into(),
    }
}

impl Page {
    /// A run's logs: those of its Job's pods, together.
    pub fn open_run(&mut self, name: &str, cx: &mut Context<Self>) {
        let Some(place) = self.opened_detail().map(|it| it.place.clone()) else { return };
        let link = Link::new("batch/v1", "Job", place.namespace.as_deref(), name);
        self.tab = Tab::Logs;
        self.follow_link(&link, cx);
    }

    /// `⇥` goes into the runs and out again, `↑` and `↓` along them, `↩` opens the logs of
    /// one. Whether that is what the key did.
    pub(crate) fn runs_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        if self.tab != Tab::Runs {
            return false;
        }
        let Some(opened) = self.opened_detail_mut() else { return false };
        let names: Vec<_> = opened.kept.read(|it| {
            let runs = it.runs().map(|it| &it.all[..]).unwrap_or_default();
            runs.iter().map(|it| it.name.clone()).collect()
        });
        let at = opened.run.as_ref().map(|of| names.iter().position(|it| it == of));
        let last = names.len().saturating_sub(1);
        let to = match (key, at) {
            ("tab", None) => Some(0),
            ("tab" | "escape", Some(_)) => None,
            ("up", Some(at)) => Some(at.unwrap_or(1).saturating_sub(1)),
            ("down", Some(at)) => Some(at.map_or(0, |at| (at + 1).min(last))),
            ("enter", Some(at)) => {
                if let Some(at) = at {
                    self.open_run(&names[at], cx);
                }
                return true;
            }
            _ => return false,
        };
        if key == "tab" && names.is_empty() {
            return false;
        }
        opened.run = to.and_then(|at| names.get(at).cloned());
        if let Some(at) = to {
            opened.scroll.scroll_to_item(at);
        }
        cx.notify();
        true
    }

    pub(super) fn runs_drawn(&self, cx: &mut Context<Self>) -> AnyElement {
        let (theme, now) = (&self.theme, wall());
        let Some(opened) = self.opened_detail() else { return div().into_any_element() };
        let (runs, next) = opened.kept.read(|it| (it.runs().cloned(), it.next_run(now)));
        let again = push("Refresh", false, theme)
            .h(px(20.0))
            .on_click(cx.listener(|this, _, _, cx| this.read_again(cx)));
        let words = div().flex_1().min_w_0().truncate().debug_selector(|| "next run".into());
        let bar = bar(theme).child(words.child(when(next, now))).child(again);
        let all = div().size_full().flex().flex_col().child(bar);
        let Some(runs) = runs else {
            return all.child(alone("Reading its runs…", theme)).into_any_element();
        };
        let quiet = |words: String| div().text_size(px(11.0)).text_color(theme.text3).child(words);
        let finding = runs.finding.as_ref().map(|it| {
            let ink =
                if it.check.severity() == Severity::Error { failed() } else { theme.orange_text };
            let words = quiet(format!("{} · {}", it.check.code(), it.sentence)).text_color(ink);
            let sign = icon(Icon::FAILED, px(11.0), ink);
            div().flex().items_center().gap(px(6.0)).child(sign).child(words)
        });
        let notes = runs.notes.iter().map(|it| quiet(it.clone()).text_color(theme.orange_text));
        let [succeeded, ended] = runs.kept;
        let kept = counted(runs.all.len(), "run");
        let kept = quiet(format!(
            "{kept} kept, newest first · it keeps {succeeded} succeeded and {ended} failed"
        ));
        let is_none = runs.all.is_empty() && runs.notes.is_empty();
        let rows = runs.all.iter().map(|run| {
            let (sign, ink) = match run.outcome {
                Outcome::Succeeded => (Icon::DONE, color(status::DONE)),
                Outcome::Failed(_) => (Icon::FAILED, failed()),
                Outcome::Running => (Icon::WAITS, theme.orange_text),
                Outcome::Suspended => (Icon::PAUSED, theme.text3),
            };
            let name = run.name.clone();
            let title = div().flex_1().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD);
            let first = div()
                .flex()
                .gap(px(6.0))
                .child(title.child(run.name.clone()))
                .child(quiet(word(&run.outcome)).flex_none().text_color(ink));
            let words = div().flex_1().min_w_0().flex().flex_col().gap(px(2.0));
            let words = words.child(first).child(quiet(about(run, now)).truncate());
            div()
                .id(SharedString::from(format!("run {name}")))
                .debug_selector(|| format!("run {name}"))
                .flex()
                .gap(px(8.0))
                .p(px(6.0))
                .rounded(px(6.0))
                .when(opened.run.as_ref() == Some(&run.name), |it| it.bg(theme.row_selected))
                .hover(|it| it.bg(theme.row_hovered))
                .tooltip(tip(format!("Its logs: the pods of job/{name}, merged"), theme))
                .on_click(cx.listener(move |this, _, _, cx| this.open_run(&name, cx)))
                .child(div().flex_none().pt(px(3.0)).child(icon(sign, px(11.0), ink)))
                .child(words)
        });
        let rows: Vec<_> = rows.collect();
        let above = div().flex_none().p(px(12.0)).pb(px(4.0)).flex().flex_col().gap(px(6.0));
        let above = above
            .children(finding)
            .children(notes)
            .child(kept)
            .children(is_none.then(|| div().text_color(theme.text3).child(NONE)));
        let list = div()
            .id("runs")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&opened.scroll)
            .px(px(6.0))
            .pb(px(12.0))
            .children(rows);
        all.child(above).child(list).into_any_element()
    }
}
