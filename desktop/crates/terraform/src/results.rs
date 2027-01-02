//! An init, a validate and tests drawn, in the place that the plans have.

use gpui::{AnyElement, Context, Div, FontWeight, Hsla, SharedString, Window, div, prelude::*, px};
use overterm_terraform::diagnostic::{Diagnostic, Severity, Validation};
use overterm_terraform::stream::Status;
use overterm_terraform_run::session::{How, InitRun, RunEnd, TestRun};
use overterm_terraform_run::{Patience, Scope};
use overterm_window::{color, plain, push, status};

use crate::card::small;
use crate::jobs::{Job, Wanted};
use crate::page::{ago, wide};
use crate::plan::{PlanView, Shows, Want, sentence};
use crate::reading::name;

/// So many runs, and so many things that are wrong, are drawn.
const DRAWN: usize = 400;

/// What a button here does.
type Does = fn(&mut PlanView, Wanted, &mut Window, &mut Context<PlanView>);

pub(crate) fn again(
    view: &mut PlanView,
    wanted: Wanted,
    window: &mut Window,
    cx: &mut Context<PlanView>,
) {
    view.run(wanted, None, window, cx);
}

fn init(view: &mut PlanView, wanted: Wanted, window: &mut Window, cx: &mut Context<PlanView>) {
    view.run(Wanted { job: Job::Init, ..wanted }, None, window, cx);
}

fn plan(view: &mut PlanView, wanted: Wanted, window: &mut Window, cx: &mut Context<PlanView>) {
    let Wanted { overview, path, files, .. } = wanted;
    view.start(
        Want { overview, path, scope: Scope::All, files, patience: Patience::Short, review: None },
        false,
        window,
        cx,
    );
}

impl PlanView {
    pub fn stop_drawn(&self, cx: &mut Context<Self>) -> AnyElement {
        push("Stop", false, &self.theme)
            .debug_selector(|| "stop".into())
            .on_click(cx.listener(|this, _, _, cx| this.stop(cx)))
            .into_any_element()
    }

    /// With what is shown.
    pub fn does(
        &self,
        label: &'static str,
        is_first: bool,
        does: Does,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        push(label, is_first, &self.theme)
            .debug_selector(move || label.to_lowercase())
            .on_click(cx.listener(move |this, _, window, cx| {
                let (Shows::Init(_, wanted)
                | Shows::Checked(_, wanted)
                | Shows::Test(_, wanted)
                | Shows::State(_, wanted)) = &this.shows
                else {
                    return;
                };
                does(this, wanted.clone(), window, cx);
            }))
            .into_any_element()
    }

    fn scrolled(id: &'static str) -> gpui::Stateful<Div> {
        div().id(id).flex_1().min_h_0().px(px(12.0)).py(px(4.0)).overflow_y_scroll()
    }

    /// `is_said`: what was wrong stands below it.
    fn run_ended(&self, end: &RunEnd, passed: &str, is_said: bool) -> Vec<AnyElement> {
        let theme = &self.theme;
        let (words, tone) = match &end.how {
            How::Passed => (passed.to_owned(), theme.green_text),
            How::Failed(_) if is_said => ("Failed.".to_owned(), color(status::FAILED)),
            How::Failed(why) => (sentence(why), color(status::FAILED)),
            How::Stopped => ("Stopped.".to_owned(), theme.text2),
            How::LetGo => ("Overterm quits, and it goes on without it.".into(), theme.orange_text),
        };
        let left = end.left_behind.clone();
        let left = left.map(|it| wide(it, theme.orange_text).into_any_element());
        [wide(words, tone).into_any_element()].into_iter().chain(left).collect()
    }

    /// `run` is the test's that has found it.
    fn wrong(&self, one: &Diagnostic, run: Option<&str>) -> AnyElement {
        let theme = &self.theme;
        let tone = match one.severity {
            Severity::Error => color(status::FAILED),
            Severity::Warning => theme.orange_text,
        };
        let line = one.start.map(|it| format!(":{}", it.line)).unwrap_or_default();
        let place = one.file.as_deref().map(|file| format!("{}{line}", name(file)));
        let run = run.map(|run| format!("run {}", name(run)));
        let place = [place, run].into_iter().flatten().collect::<Vec<_>>().join(" · ");
        let place = (!place.is_empty()).then(|| small(theme).child(place));
        let code = one.code.iter().flat_map(|it| it.lines().take(6));
        let code = code.map(|it| small(theme).font(plain()).truncate().child(it.to_owned()));
        div()
            .flex()
            .flex_col()
            .py(px(4.0))
            .child(div().text_color(tone).child(one.said()))
            .children(place)
            .children(code)
            .into_any_element()
    }

    pub fn init_drawn(&self, run: &InitRun, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = &self.theme;
        let now = run.now();
        let age = run.began().elapsed().map(ago).unwrap_or_default();
        let buttons = match &now.end {
            None => run.stopper().map(|_| self.stop_drawn(cx)).into_iter().collect(),
            Some(RunEnd { how: How::Passed, .. }) => vec![self.does("Plan", true, plan, cx)],
            Some(_) => {
                let why = self.why_button(cx).into_iter();
                why.chain([self.does("Init…", false, init, cx)]).collect()
            }
        };
        let title = self.title(run.place().name(), format!("init · begun {age}"), buttons);
        let mut all = vec![title.into_any_element()];
        match (&now.end, &now.behind) {
            (Some(end), _) => {
                let words = "It has all that it needs, and can be planned.";
                all.extend(self.run_ended(end, words, !now.diagnostics.is_empty()));
            }
            (None, Some(who)) => {
                let words = format!("Waiting: terraform {} is on its way…", who.does);
                all.push(wide(words, theme.text2).into_any_element());
            }
            (None, None) => all.push(wide("Fetching…", theme.text2).into_any_element()),
        }
        let wrong = now.diagnostics.iter().map(|it| self.wrong(it, None));
        let log = now.log.iter().map(|it| small(theme).font(plain()).child(it.clone()));
        all.push(Self::scrolled("init").children(wrong).children(log).into_any_element());
        all
    }

    pub fn checked_drawn(
        &self,
        validation: &Validation,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let theme = &self.theme;
        let Shows::Checked(_, wanted) = &self.shows else { return Vec::new() };
        let needs_init = validation.asks_for_init();
        let again = match needs_init {
            true => self.does("Init…", true, init, cx),
            false => self.does("Again", false, again, cx),
        };
        let title = self.title(&wanted.path, "validate".to_owned(), {
            let why = self.why_button(cx).into_iter();
            why.chain([again]).collect()
        });
        let (errors, warnings) =
            (validation.count(Severity::Error), validation.count(Severity::Warning));
        let (words, tone) = match (errors, warnings) {
            _ if needs_init => ("It needs an init first.".to_owned(), theme.orange_text),
            (0, 0) if validation.is_valid => ("Nothing is wrong.".to_owned(), theme.green_text),
            (0, _) if validation.is_valid => {
                (format!("Valid. {}.", several(warnings, "warning")), theme.orange_text)
            }
            (_, 0) => (format!("{}.", several(errors, "error")), color(status::FAILED)),
            _ => {
                let both = [several(errors, "error"), several(warnings, "warning")];
                (format!("{}.", both.join(", ")), color(status::FAILED))
            }
        };
        let more = validation.unread;
        let more =
            (more > 0).then(|| small(theme).child(format!("and {more} more that can’t be read")));
        let wrong = validation.diagnostics.iter().take(DRAWN).map(|it| self.wrong(it, None));
        let wrong = Self::scrolled("wrong").children(wrong).children(more);
        vec![
            title.into_any_element(),
            wide(words, tone).into_any_element(),
            wrong.into_any_element(),
        ]
    }

    pub fn test_drawn(&self, run: &TestRun, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = &self.theme;
        let now = run.now();
        let report = &now.report;
        let age = run.began().elapsed().map(ago).unwrap_or_default();
        let what = run.only().map_or("all tests".to_owned(), name);
        let how = if run.is_mocked() { "mocked" } else { "with real providers" };
        let buttons = match &now.end {
            None => vec![self.stop_drawn(cx)],
            Some(_) => {
                let why = self.why_button(cx).into_iter();
                why.chain([self.does("Again", false, again, cx)]).collect()
            }
        };
        let says = format!("{what} · {how} · begun {age}");
        let mut all = vec![self.title(run.place().name(), says, buttons).into_any_element()];
        match &now.end {
            Some(end) => {
                let is_said = !report.diagnostics.is_empty();
                all.extend(self.run_ended(end, "All of them passed.", is_said));
            }
            None => {
                let words = match report.runs.len() {
                    0 => "Running…".to_owned(),
                    runs => format!("Running… {} of {runs} runs are done", report.done()),
                };
                all.push(wide(words, theme.text2).into_any_element());
            }
        }
        if let Some(tally) = &report.tally {
            all.push(wide(tally.said(), theme.text2).into_any_element());
        }
        if !report.left.is_empty() {
            let left: Vec<_> = report.left.iter().take(20).map(|it| name(it)).collect();
            let more = report.left.len() - left.len();
            let more = if more > 0 { format!(" and {more} more") } else { String::new() };
            let words = format!("Still there, for you to take away: {}{more}.", left.join(", "));
            all.push(wide(words, color(status::FAILED)).into_any_element());
        }
        let mut file = "";
        let mut rows: Vec<AnyElement> = Vec::new();
        for one in report.runs.iter().take(DRAWN) {
            if one.file != file {
                file = &one.file;
                let title = small(theme).pt(px(6.0)).font_weight(FontWeight::SEMIBOLD);
                rows.push(title.child(name(file)).into_any_element());
            }
            let (words, tone) = self.stands(one.status, now.end.is_some());
            let selector = SharedString::from(format!("run {} {words}", one.name));
            let row = div()
                .debug_selector(move || selector.to_string())
                .flex()
                .gap(px(8.0))
                .py(px(1.0))
                .child(div().flex_1().min_w_0().truncate().child(name(&one.name)))
                .child(div().flex_none().text_color(tone).child(words));
            rows.push(row.into_any_element());
        }
        let wrong =
            report.diagnostics.iter().map(|it| self.wrong(&it.diagnostic, it.run.as_deref()));
        let more = report.runs.len().saturating_sub(DRAWN);
        let more = (more > 0).then(|| small(theme).child(format!("and {more} more runs")));
        all.push(
            Self::scrolled("runs").children(wrong).children(rows).children(more).into_any_element(),
        );
        all
    }

    fn stands(&self, status: Option<Status>, is_over: bool) -> (&'static str, Hsla) {
        let theme = &self.theme;
        match status {
            None | Some(Status::Pending) if is_over => ("not run", theme.text3),
            None | Some(Status::Pending) => ("…", theme.text3),
            Some(Status::Pass) => ("passed", theme.green_text),
            Some(Status::Fail) => ("failed", color(status::FAILED)),
            Some(Status::Error) => ("error", color(status::FAILED)),
            Some(Status::Skip) => ("skipped", theme.text3),
        }
    }
}

pub(crate) fn several(count: usize, one: &str) -> String {
    if count == 1 { format!("1 {one}") } else { format!("{count} {one}s") }
}
