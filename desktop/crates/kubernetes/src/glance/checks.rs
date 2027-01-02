//! The Overview's health checks: read once when it is shown, and again when somebody asks.

use std::collections::HashSet;

use gpui::accesskit::Role;
use gpui::{Context, Div, FontWeight, SharedString, Task, div, prelude::*, px};
use overterm_kube::Kept;
use overterm_kube_detail::health::ignored::Ignored;
use overterm_kube_detail::health::report::{Checkup, Report};
use overterm_kube_detail::health::{Check, Finding, Severity};
use overterm_kube_rows::health::Tone;
use overterm_kube_rows::time;
use overterm_window::{Icon, button, tip};

use super::Glance;
use crate::clusters::wall;
use crate::health;

/// Of each check so many findings are drawn.
const SHOWN: usize = 8;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum When {
    /// Whatever was read before.
    Anew,
    /// Where nothing was read yet.
    Missing,
}

#[derive(Default)]
pub(super) struct Checks {
    asks: Option<(Kept<Checkup>, Task<()>)>,
    /// As it was read.
    whole: Option<Report>,
    /// Without what was accepted, which is apart.
    pub report: Option<Report>,
    ignored: Vec<Finding>,
    rules: Vec<Ignored>,
    context: String,
    /// When it was read.
    at: i64,
    /// The checks that were opened or closed by hand.
    toggled: HashSet<Check>,
}

impl Checks {
    /// Whether the report is in now. What it was made from goes with who asked.
    pub fn heard(&mut self) -> bool {
        let Some((asks, _)) = &self.asks else { return false };
        let Some(report) = asks.read(|it| it.report().cloned()) else { return false };
        (self.asks, self.whole, self.at) = (None, Some(report), wall());
        self.leaves_out(None);
        true
    }

    /// `None`: by the same rules as before.
    fn leaves_out(&mut self, rules: Option<(Vec<Ignored>, &str)>) {
        if let Some((rules, context)) = rules {
            (self.rules, self.context) = (rules, context.to_owned());
        }
        if let Some(report) = self.whole.clone() {
            let (report, ignored) = report.without(&self.rules, &self.context);
            (self.report, self.ignored) = (Some(report), ignored);
        }
    }

    fn is_open(&self, check: Check) -> bool {
        (check.severity() == Severity::Error) != self.toggled.contains(&check)
    }
}

pub(super) fn tone(severity: Severity) -> Tone {
    if severity == Severity::Error { Tone::Failed } else { Tone::Waiting }
}

impl Glance {
    /// What the person ignores, or not any more.
    pub(super) fn ignores(&mut self, cx: &mut Context<Self>) {
        let Some((clusters, own)) = &self.pinned.of else { return };
        let rules = clusters.read(cx).ignored.all.iter().filter(|it| it.context == *own);
        let rules: Vec<_> = rules.cloned().collect();
        if rules != self.checks.rules {
            let own = own.clone();
            self.checks.leaves_out(Some((rules, &own)));
            cx.notify();
        }
    }

    pub(super) fn check(&mut self, when: When, cx: &mut Context<Self>) {
        // Nobody waits for what isn't looked at.
        self.checks.asks = None;
        if when == When::Anew {
            (self.checks.report, self.checks.whole) = (None, None);
        }
        let Some(discovery) = self.discovery.as_ref().filter(|_| self.is_shown) else { return };
        if self.checks.report.is_some() {
            return;
        }
        let checkup = Checkup::new(self.scope.clone(), discovery);
        let tells = self.tells.clone();
        let (asks, runs) = self.client.checkup(checkup, move || drop(tells.unbounded_send(())));
        self.checks.asks = Some((asks, cx.background_executor().spawn(runs)));
    }

    /// `Health: 3 problems, 12 warnings`.
    pub(super) fn health_pill(&self) -> Option<Div> {
        let report = self.checks.report.as_ref()?;
        let worst = report.findings.first().map_or(Tone::Done, |it| tone(it.check.severity()));
        Some(self.pill(format!("Health: {}", report.said()), worst))
    }

    /// `GitOps living in shop`: what Argo CD and Flux say of what is here, by the checks.
    pub(super) fn deploys(&self) -> Option<Div> {
        let (failed, behind) = self.checks.report.as_ref()?.deploys();
        let of = |count: usize, words: &str, tone| {
            (count > 0).then(|| self.pill(format!("{count} {words}"), tone))
        };
        let pills =
            [of(failed, "failing", Tone::Failed), of(behind, "drifted or stuck", Tone::Waiting)];
        let place = match self.scope.is_all() {
            true => "GitOps across the cluster".to_owned(),
            false => format!("GitOps living in {}", self.scope.title()),
        };
        let title = div().text_size(px(12.0)).font_weight(FontWeight::SEMIBOLD).child(place);
        let line = div().flex().flex_wrap().items_center().gap(px(8.0)).child(title);
        let line = line.debug_selector(|| "gitops line".into());
        (failed + behind > 0).then(|| self.card().child(line.children(pills.into_iter().flatten())))
    }

    pub(super) fn health(&self, cx: &mut Context<Self>) -> Option<Div> {
        let head = div().flex().items_center().gap(px(8.0)).child(self.title("Health checks"));
        let Some(report) = &self.checks.report else {
            let is_asked = self.checks.asks.is_some();
            return is_asked.then(|| self.card().child(head.child(self.small("Reading…"))));
        };
        let of = |severity, one| {
            let count = report.count(severity);
            let s = if count == 1 { "" } else { "s" };
            (count > 0).then(|| self.pill(format!("{count} {one}{s}"), tone(severity)))
        };
        let pills = [of(Severity::Error, "problem"), of(Severity::Warning, "warning")];
        let nothing = report.findings.is_empty().then(|| self.small(report.said()));
        let passed = report.passed;
        let passed = (passed > 0).then(|| self.pill(format!("✓ {passed} pass"), Tone::Good));
        let again = button("check again", Icon::REFRESH, px(20.0), "Check again", &self.theme)
            .on_click(cx.listener(|this, _, _, cx| {
                this.check(When::Anew, cx);
                cx.notify();
            }));
        let head = head.children(nothing).child(div().flex_1());
        let hidden = &self.checks.ignored;
        let ignored = (!hidden.is_empty()).then(|| {
            let (words, hidden) = (format!("{} ignored", hidden.len()), hidden.clone());
            let pill = self.pill(words, Tone::Done).id("ignored").cursor_pointer();
            let pill = pill.debug_selector(|| "ignored".into()).role(Role::Button);
            let pill = pill.tooltip(tip("Accepted: stop ignoring them here", &self.theme));
            pill.on_click(self.menus(move |page, cx| page.ignored_menu(&hidden, cx)))
        });
        let head = head.children(ignored);
        let head = head.children(pills.into_iter().flatten()).children(passed).child(again);
        let checks = report.by_check().enumerate();
        let checks: Vec<_> =
            checks.map(|(at, (check, all))| self.one_check(at, check, all, cx)).collect();
        let checks = div().flex().flex_col().children(checks);
        let notes = report.notes.iter().map(|it| self.small(it.clone()));
        let ago = time::said((wall() - self.checks.at).max(0) / 1_000);
        let read = format!(
            "Read once, {ago} ago — nothing written, nothing installed, no Secret or ConfigMap \
             read."
        );
        Some(self.card().child(head).child(checks).children(notes).child(self.small(read)))
    }

    /// One check and what it found.
    fn one_check(&self, at: usize, check: Check, all: &[Finding], cx: &mut Context<Self>) -> Div {
        let (theme, is_open) = (&self.theme, self.checks.is_open(check));
        let id = SharedString::from(format!("check {}", check.code()));
        let hovered = theme.row_hovered;
        let sign = div().flex_none().w(px(10.0)).text_size(px(11.0)).text_color(theme.text3);
        let title = div().min_w_0().truncate().text_size(px(12.0)).text_color(theme.text);
        let code = self.small(check.code()).flex_none().font_family(overterm_fonts::TEXT);
        let head = div()
            .id(id.clone())
            .debug_selector(move || id.to_string())
            .role(Role::Button)
            .aria_expanded(is_open)
            .aria_label(format!("{}: {}", check.title(), all.len()))
            .tooltip(tip(check.title(), theme))
            .flex()
            .items_center()
            .gap(px(8.0))
            .h(px(28.0))
            .mx(px(-8.0))
            .px(px(8.0))
            .rounded(px(6.0))
            .hover(move |it| it.bg(hovered))
            .on_click(cx.listener(move |this, _, _, cx| {
                let toggled = &mut this.checks.toggled;
                if !toggled.remove(&check) {
                    toggled.insert(check);
                }
                cx.notify();
            }))
            .child(sign.child(if is_open { "▾" } else { "▸" }))
            .child(health::mark(check.severity(), theme))
            .child(title.child(check.title()))
            .child(code)
            .child(div().flex_1())
            .child(self.pill(all.len().to_string(), tone(check.severity())));
        let found = all.iter().enumerate().take(if is_open { SHOWN } else { 0 });
        let found = found.map(|(at, it)| {
            let (about, id) = (it.about.clone(), format!("{} {at}", check.code()));
            let opens = self.presses(move |page, cx| page.open_finding(&about, cx));
            let top = self.page.upgrade().and_then(|page| page.read(cx).mended_in(it, cx));
            let fixes = top.map(|top| {
                let fixed = it.clone();
                let does = self.presses(move |page, cx| page.fix_in_checkout(&fixed, cx));
                crate::mending::fixes(&id, &top, theme, does)
            });
            let finding = it.clone();
            let ignores = self.menus(move |page, _| page.ignore_menu(&finding));
            health::finding(id, it, Some(Box::new(opens)), fixes, Box::new(ignores), theme)
        });
        let more = all.len().saturating_sub(SHOWN);
        let more = (is_open && more > 0).then(|| self.small(format!("and {more} more")));
        let found = div().flex().flex_col().gap(px(4.0)).pl(px(18.0)).children(found);
        let found = is_open.then(|| found.children(more).pb(px(6.0)));
        div()
            .py(px(2.0))
            .when(at > 0, |it| it.border_t_1().border_color(theme.border))
            .child(head)
            .children(found)
    }
}
