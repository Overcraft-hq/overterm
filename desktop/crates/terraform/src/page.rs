//! The place at the right drawn: a plan with what holds it back over its rows, and an apply
//! as far as it is.

use std::time::Duration;

use gpui::accesskit::Role;
use gpui::{
    AnyElement, Context, Div, Entity, FontWeight, Hsla, MouseButton, MouseDownEvent, Render,
    SharedString, Window, div, prelude::*, px, uniform_list,
};
use overterm_field::Field;
use overterm_terraform::diagnostic::{Diagnostic, Own, Severity};
use overterm_terraform::drift::Drift;
use overterm_terraform::rows::Chip;

use overterm_terraform_run::session::{Failure, PlanNow, PlanRun, Progress};
use overterm_terraform_run::{ApplyEnd, ApplyHow, ApplyNow, ApplyRun, Row, Scope, State};
use overterm_window::{ChromeTheme, Icon, button, color, panel_header, plain, push, status, tip};

use crate::card::{said, small};
use crate::lines::{Line, Tone};
use crate::plan::{PLAN, Page, PlanView, Shows, sentence};
use crate::reading::name;

pub(crate) const HIGH: f32 = 20.0;
/// So many steps of an apply are drawn, those that run or failed first.
const STEPS: usize = 400;
/// And so many of its last lines.
const SAID: usize = 12;

fn tone(tone: Tone, theme: &ChromeTheme) -> Hsla {
    match tone {
        Tone::Danger => color(status::FAILED),
        Tone::Careful => theme.orange_text,
        Tone::Good => theme.green_text,
        Tone::Plain => theme.text,
        Tone::Quiet => theme.text3,
    }
}

pub(crate) fn wide(words: impl Into<SharedString>, tone: Hsla) -> Div {
    div().px(px(12.0)).py(px(2.0)).text_color(tone).child(words.into())
}

fn chip_name(chip: Chip) -> &'static str {
    match chip {
        Chip::Replace => "Replace",
        Chip::Delete => "Destroy",
        Chip::Update => "Update",
        Chip::Create => "Create",
        Chip::Drift => "Drift",
        Chip::Moved => "Moved",
        Chip::Imported => "Imported",
    }
}

pub(crate) fn ago(age: Duration) -> String {
    match age.as_secs() {
        0..60 => "just now".to_owned(),
        seconds @ 60..3600 => format!("{} min ago", seconds / 60),
        seconds => format!("{} h ago", seconds / 3600),
    }
}

impl PlanView {
    fn header(&self, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let close = button("close the plan", Icon::CLOSE, px(20.0), "Close", theme);
        let close = close.on_click(cx.listener(|this, _, window, cx| this.close(window, cx)));
        let (title, about) = match &self.shows {
            Shows::Init(..) => ("Terraform Init", "What it has fetched"),
            Shows::Checked(..) => ("Terraform Validate", "What is wrong with the code"),
            Shows::Test(..) => ("Terraform Test", "The runs of its tests"),
            Shows::State(..) => ("Terraform State", "What is in it, its secrets masked"),
            Shows::Runs(_) => ("Terraform Runs", "All that was run, for agents too"),
            _ => (PLAN.name, "The last plan of a root, and its apply"),
        };
        let is_list = matches!(self.shows, Shows::Runs(_));
        let runs = (!is_list).then(|| {
            let runs = button("runs", Icon::BACK_IN_TIME, px(20.0), "All Runs", theme);
            let runs = runs.debug_selector(|| "runs".into());
            runs.on_click(cx.listener(|this, _, _, cx| this.show_runs(cx)))
        });
        panel_header(title, about, theme).children(runs).child(close)
    }

    /// Applies that go on or whose end nobody has seen: said whatever else is shown.
    fn applies_drawn(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = &self.theme;
        let shown = match &self.shows {
            Shows::Apply(run) => Some(run.id().to_owned()),
            _ => None,
        };
        let others = self.applies.iter().filter(|it| Some(it.id()) != shown.as_deref());
        let one = |run: &ApplyRun| {
            let how = run.read(|now| match &now.end {
                None => "is being applied".to_owned(),
                Some(end) => format!("was applied: {}", end.how),
            });
            let (words, run) = (format!("{} {how}", name(run.place().name())), run.clone());
            let show = push("Show", false, theme);
            let show = show.id(SharedString::from(format!("show {}", run.id())));
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .px(px(12.0))
                .py(px(4.0))
                .bg(theme.row_selected)
                .child(div().flex_1().min_w_0().truncate().child(words))
                .child(show.on_click(cx.listener(move |this, _, _, cx| {
                    this.show(Shows::Apply(run.clone()), cx);
                })))
                .into_any_element()
        };
        others.map(one).collect()
    }

    /// The root, its workspace and what is done with it.
    pub(crate) fn title(&self, root: &str, says: String, buttons: Vec<AnyElement>) -> Div {
        let theme = &self.theme;
        let name = div().font_weight(FontWeight::SEMIBOLD).truncate().child(name(root));
        let words = div().min_w_0().child(name).child(small(theme).truncate().child(says));
        let title = div().flex().flex_none().gap(px(8.0)).px(px(12.0)).py(px(6.0));
        // Beside more than one there is no room for the words.
        if buttons.len() > 1 {
            let buttons = div().flex().flex_wrap().gap(px(8.0)).children(buttons);
            return title.flex_col().child(words).child(buttons);
        }
        title.items_center().child(words.flex_1()).children(buttons)
    }

    fn plan_drawn(
        &self,
        run: &PlanRun,
        page: Option<&Page>,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let theme = &self.theme;
        let place = run.place();
        let what = match run.scope() {
            Scope::All => "",
            Scope::Destroy => " · to destroy everything",
            Scope::Drift => " · drift only",
            Scope::Only(_) => " · of some addresses alone",
            Scope::Replacing(_) => " · with some made anew",
        };
        let age = run.began().elapsed().map(ago).unwrap_or_default();
        let says = format!("workspace {}{what} · {age}", name(&place.workspace));
        let failed = color(status::FAILED);
        let mut all: Vec<AnyElement> = Vec::new();
        match (run.now(), page) {
            (PlanNow::Waiting(behind), _) => {
                all.push(self.title(place.name(), says, Vec::new()).into_any_element());
                let words = behind.map_or("Waiting for its turn…".to_owned(), |it| {
                    format!("Waiting: terraform {} is on its way at this state…", it.does)
                });
                all.push(wide(words, theme.text2).into_any_element());
            }
            (PlanNow::Running(progress), _) => {
                let stops = run.stopper().map(|_| self.stop_drawn(cx)).into_iter().collect();
                all.push(self.title(place.name(), says, stops).into_any_element());
                all.push(wide(running(progress), theme.text2).into_any_element());
                all.extend(self.waits_drawn(run));
            }
            (PlanNow::Planned(_), None) => {
                all.push(self.title(place.name(), says, Vec::new()).into_any_element());
                all.push(wide("Reading the plan…", theme.text2).into_any_element());
            }
            (PlanNow::Planned(_), Some(page)) => all.extend(self.planned(run, page, says, cx)),
            (PlanNow::Failed(failure), _) => {
                let buttons = [self.why_button(cx), self.unlock_button(cx), self.wait_button(cx)];
                let buttons = buttons.into_iter().flatten().collect();
                all.push(self.title(place.name(), says, buttons).into_any_element());
                for (words, is_error) in problems(&failure) {
                    let tone = if is_error { failed } else { theme.text2 };
                    all.push(wide(words, tone).into_any_element());
                }
                let left = failure.left_behind.clone();
                all.extend(left.map(|it| wide(it, theme.orange_text).into_any_element()));
                all.extend(self.lock_drawn());
            }
            (PlanNow::Stopped, _) => {
                all.push(self.title(place.name(), says, Vec::new()).into_any_element());
                all.push(wide("Stopped. Nothing was changed.", theme.text2).into_any_element());
            }
            (PlanNow::LetGo, _) => {}
        }
        all
    }

    fn planned(
        &self,
        run: &PlanRun,
        page: &Page,
        says: String,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let theme = &self.theme;
        let plan = &page.shown.plan;
        let held = self.held_back();
        let may = held.is_none() && !self.is_applying;
        let words = match (run.scope(), self.is_applying && !self.is_asking) {
            (_, true) => "Looking…",
            (Scope::Drift, _) => "Accept…",
            (Scope::Destroy, _) => "Destroy…",
            _ => "Apply…",
        };
        let apply = push(words, may, theme)
            .debug_selector(|| "apply".into())
            .when(!may, |it| it.opacity(0.5))
            .when_some(held, |it, why| it.tooltip(tip(why, theme)))
            .on_click(cx.listener(|this, _, window, cx| this.apply(window, cx)));
        let counts = plan.counts();
        let mut all: Vec<AnyElement> = Vec::new();
        let buttons = self.compare_button(run, page, cx).into_iter();
        let copy = push("Copy Summary", false, theme)
            .debug_selector(|| "summary".into())
            .on_click(cx.listener(|this, _, window, cx| this.copy_summary(window, cx)));
        let buttons = buttons.chain([copy.into_any_element(), apply.into_any_element()]).collect();
        let title = self.title(run.place().name(), says, buttons);
        all.push(title.into_any_element());
        let drift = Some(run.scope()).filter(|it| **it == Scope::Drift).and(Drift::of(plan));
        let words = match drift {
            Some(drift) => sentence(&drift.to_string()),
            None => format!("{}   {}", counts.bar(), counts.sentence()),
        };
        let sum = words.clone();
        let words = wide(words, theme.text).debug_selector(move || format!("sum {sum}"));
        all.push(words.into_any_element());
        // What holds it back.
        let mut warns = |words: String| all.push(wide(words, theme.orange_text).into_any_element());
        if let Some(old) = self.old {
            warns(format!("{}: plan again.", sentence(&old.to_string()).trim_end_matches('.')));
        }
        if !plan.is_complete || matches!(run.scope(), Scope::Only(_)) {
            warns("It is a part of the changes only.".to_owned());
        }
        if plan.prior_state.is_none() && counts.create > 0 {
            warns("There is no state yet: it creates everything.".to_owned());
        }
        if !plan.not_understood.is_empty() {
            warns(format!("Overterm doesn’t read all of it: {}.", plan.not_understood.join(", ")));
        }
        for check in plan.checks.iter().filter(|it| it.status == "fail" || it.status == "error") {
            warns(format!("The check {} failed.", name(&check.address)));
        }
        all.push(self.filters(cx).into_any_element());
        if self.lines.is_empty() {
            let is_filtered = !self.chips.is_empty() || !self.filter.read(cx).text().is_empty();
            let words = if is_filtered { "Nothing matches." } else { "Nothing changes." };
            all.push(said(words, theme).into_any_element());
        }
        let rows = uniform_list("changes", self.lines.len(), cx.processor(Self::rows));
        let rows = rows.track_scroll(&self.scroll).flex_1().min_h_0();
        all.push(rows.into_any_element());
        all
    }

    pub(crate) fn framed(&self, field: &Entity<Field>) -> Div {
        let theme = &self.theme;
        div()
            .px(px(8.0))
            .py(px(4.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(theme.menu_edge)
            .bg(theme.term)
            // Its presses are its own.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(field.clone())
    }

    fn filters(&self, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let chip = |chip: Chip| {
            let is_on = self.chips.contains(&chip);
            div()
                .id(chip_name(chip))
                .role(Role::CheckBox)
                .aria_label(chip_name(chip))
                .tab_index(0)
                .px(px(7.0))
                .py(px(1.0))
                .rounded(px(9.0))
                .border_1()
                .border_color(if is_on { theme.accent } else { theme.menu_edge })
                .text_size(px(11.0))
                .cursor_pointer()
                .child(chip_name(chip))
                .on_click(cx.listener(move |this, _, _, cx| this.press_chip(chip, cx)))
        };
        let chips: Vec<_> = Chip::ALL.into_iter().map(chip).collect();
        let field = self.framed(&self.filter);
        div()
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(6.0))
            .px(px(12.0))
            .py(px(6.0))
            .child(field)
            .child(div().flex().flex_wrap().gap(px(4.0)).children(chips))
    }

    pub(crate) fn rows(
        &mut self,
        range: std::ops::Range<usize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let theme = self.theme;
        let line = |line: &Line| match line {
            Line::Title(words) => {
                let words = small(&theme).font_weight(FontWeight::SEMIBOLD).child(*words);
                div().h(px(HIGH)).px(px(12.0)).flex().items_end().child(words).into_any_element()
            }
            Line::Said { sign, text, tone: is } => div()
                .h(px(HIGH))
                .flex()
                .items_center()
                .gap(px(6.0))
                .px(px(12.0))
                .text_color(tone(*is, &theme))
                .child(div().flex_none().w(px(20.0)).child(sign.to_string()))
                .child(div().flex_1().min_w_0().truncate().child(text.clone()))
                .into_any_element(),
            Line::Under { text, tone: is } => div()
                .h(px(HIGH))
                .pl(px(38.0))
                .pr(px(12.0))
                .text_size(px(11.0))
                .font(plain())
                .truncate()
                .text_color(tone(*is, &theme))
                .child(text.clone())
                .into_any_element(),
            Line::Row { id, sign, address, count, what, tone: is, is_open } => {
                let (id, hovered) = (*id, theme.row_hovered);
                // Some words have the number in them.
                let times = (*count > 1 && !what.contains("same change"))
                    .then(|| div().flex_none().text_color(theme.text2).child(format!("×{count}")));
                let (said, whole) =
                    (format!("{sign} {address} {what}"), format!("{address}\n{what}"));
                let selector = address.clone();
                div()
                    .id(SharedString::from(format!("{id:?}")))
                    .debug_selector(move || format!("change {selector}"))
                    .role(Role::ListItem)
                    .aria_label(said)
                    .aria_expanded(*is_open)
                    .h(px(HIGH))
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .pl(px(12.0))
                    .pr(px(12.0))
                    .cursor_pointer()
                    .hover(move |style| style.bg(hovered))
                    .child(
                        div()
                            .flex_none()
                            .w(px(20.0))
                            .text_color(tone(*is, &theme))
                            .child(sign.to_string()),
                    )
                    .child(div().flex_none().max_w(px(360.0)).truncate().child(address.clone()))
                    .children(times)
                    .child(small(&theme).flex_1().min_w_0().truncate().child(what.clone()))
                    .tooltip(tip(whole, &theme))
                    .on_click(cx.listener(move |this, _, _, cx| this.press_row(id, cx)))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            this.row_menu(id, event.position, window, cx);
                        }),
                    )
                    .into_any_element()
            }
        };
        self.lines[range].iter().map(line).collect()
    }

    // An apply.

    fn apply_drawn(&self, run: &ApplyRun, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = &self.theme;
        let place = run.place();
        let now = run.now();
        let age = run.began().elapsed().map(ago).unwrap_or_default();
        let says = format!("workspace {} · apply, begun {age}", name(&place.workspace));
        let buttons = match &now.end {
            None => {
                let reach = now.out_of_reach.clone();
                let words = if run.was_stopped() { "Cut Off…" } else { "Stop" };
                let may = reach.is_none();
                push(words, false, theme)
                    .debug_selector(|| "stop".into())
                    .when(!may, |it| it.opacity(0.5))
                    .when_some(reach, |it, why| it.tooltip(tip(why, theme)))
                    .when(may, |it| {
                        it.on_click(cx.listener(|this, _, window, cx| this.stop_apply(window, cx)))
                    })
            }
            Some(end) => {
                let words = if end.unsaved.is_some() { "The State Is Saved" } else { "Done" };
                push(words, end.unsaved.is_none(), theme)
                    .debug_selector(|| "done".into())
                    .on_click(cx.listener(|this, _, _, cx| this.done(cx)))
            }
        };
        let why = self.why_button(cx).into_iter();
        let buttons = why.chain([buttons.into_any_element()]).collect();
        let title = self.title(place.name(), says, buttons);
        let mut all = vec![title.into_any_element()];
        match &now.end {
            Some(end) => all.extend(self.ended(end)),
            None if run.was_stopped() => {
                let words = "It was asked to stop, and ends in its own time.";
                all.push(wide(words, theme.orange_text).into_any_element());
            }
            None => {
                let words = "It goes on if Overterm quits, and is found again.";
                all.push(wide(words, theme.text3).into_any_element());
            }
        }
        all.push(self.steps(&now));
        all
    }

    fn ended(&self, end: &ApplyEnd) -> Vec<AnyElement> {
        let theme = &self.theme;
        let (tone, words) = match &end.how {
            ApplyHow::Applied => (theme.green_text, "Applied.".to_owned()),
            ApplyHow::StillLocked => (
                theme.orange_text,
                "All of it was applied, and the state is saved. terraform couldn’t release the \
                 state’s lock: the next plan says who has it."
                    .to_owned(),
            ),
            how => (color(status::FAILED), sentence(&how.to_string())),
        };
        let mut all = vec![wide(words, tone).into_any_element()];
        if let Some(it) = &end.counts {
            let words =
                format!("{} added, {} changed, {} destroyed.", it.add, it.change, it.remove);
            all.push(wide(words, theme.text2).into_any_element());
        }
        let left = end.left_behind.clone();
        all.extend(left.map(|it| wide(it, theme.orange_text).into_any_element()));
        if !end.still_running.is_empty() {
            let words =
                format!("Still running, and nobody ends it: {}.", end.still_running.join(", "));
            all.push(wide(words, theme.orange_text).into_any_element());
        }
        all
    }

    fn steps(&self, now: &ApplyNow) -> AnyElement {
        let theme = &self.theme;
        let progress = &now.progress;
        let mut rows: Vec<_> = progress.rows.iter().collect();
        rows.sort_by_key(|it| match it.state {
            State::Failed => 0,
            State::Running => 1,
            State::Waiting => 2,
            State::Done => 3,
        });
        let more = rows.len().saturating_sub(STEPS);
        let one = |row: &&Row| {
            let (words, is) = match row.state {
                State::Waiting => ("waits".to_owned(), theme.text3),
                State::Running => match row.seconds {
                    Some(seconds) => (format!("{seconds} s…"), theme.accent_text),
                    None => ("…".to_owned(), theme.accent_text),
                },
                State::Done => ("done".to_owned(), theme.green_text),
                State::Failed => ("failed".to_owned(), color(status::FAILED)),
            };
            let error = row
                .error
                .as_ref()
                .map(|it| div().pl(px(26.0)).text_color(color(status::FAILED)).child(it.said()));
            let output = row
                .output
                .iter()
                .map(|it| small(theme).pl(px(26.0)).font(plain()).truncate().child(it.clone()));
            let sign = row.action.map_or(' ', overterm_terraform::plan::Action::sign);
            div()
                .flex()
                .flex_col()
                .py(px(1.0))
                .child(
                    div()
                        .flex()
                        .gap(px(6.0))
                        .child(div().flex_none().w(px(20.0)).child(sign.to_string()))
                        .child(div().flex_1().min_w_0().truncate().child(name(&row.address)))
                        .child(div().flex_none().text_color(is).child(words)),
                )
                .children(error)
                .children(output)
        };
        let drawn: Vec<_> = rows.iter().take(STEPS).map(one).collect();
        let more = (more > 0).then(|| small(theme).child(format!("and {more} more")));
        let problems = progress
            .diagnostics
            .iter()
            .map(|it| div().pt(px(4.0)).text_color(theme.orange_text).child(it.said()));
        let skipped = progress.log.len().saturating_sub(SAID);
        let log = progress
            .log
            .iter()
            .skip(skipped)
            .map(|it| small(theme).font(plain()).truncate().child(it.clone()));
        let held = (progress.held_back > 0).then(|| {
            let words = format!(
                "{} lines may have a secret in them, and aren’t shown.",
                progress.held_back
            );
            small(theme).child(words)
        });
        div()
            .id("steps")
            .flex_1()
            .min_h_0()
            .px(px(12.0))
            .overflow_y_scroll()
            .children(drawn)
            .children(more)
            .children(problems)
            .child(div().h(px(8.0)))
            .children(log)
            .children(held)
            .into_any_element()
    }
}

/// Why it has failed, each thing once, and whether it is an error. Who has the lock is said
/// below them, in fewer words than terraform's.
pub(crate) fn problems(failure: &Failure) -> Vec<(String, bool)> {
    let told = &failure.told;
    let said = |one: &Diagnostic| {
        let said = one.said();
        let is_lock = one.own == Some(Own::Locked) && told.lock.is_some();
        let said = said.split("Lock Info:").next().filter(|_| is_lock).unwrap_or(&said);
        (sentence(said.trim_end()), one.severity == Severity::Error)
    };
    let mut all: Vec<_> = told.diagnostics.iter().map(said).collect();
    let why = sentence(&failure.why);
    let begins = why.trim_end_matches('.');
    if !all.iter().any(|(said, _)| said.starts_with(begins)) {
        all.insert(0, (why, true));
    }
    all
}

fn running(progress: Progress) -> String {
    let Progress { refreshed, planned, was_overtaken } = progress;
    let mut words = match (refreshed, planned) {
        (0, 0) => "Planning…".to_owned(),
        (refreshed, 0) => format!("Planning… {refreshed} read"),
        (refreshed, planned) => format!("Planning… {refreshed} read, {planned} changes so far"),
    };
    if was_overtaken {
        words.push_str(". The state was written while it waited: it is of what is there now.");
    }
    words
}

impl Render for PlanView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let body = match &self.shows {
            Shows::Nothing => {
                let words = "No plan yet: open a root in the sidebar’s Terraform, and press Plan.";
                vec![said(words, &theme).into_any_element()]
            }
            Shows::Starting(words) => {
                vec![said(words.clone(), &theme).into_any_element()]
            }
            Shows::Refused(root, why) => vec![
                self.title(root, "nothing was run".to_owned(), Vec::new()).into_any_element(),
                wide(why.clone(), theme.orange_text).into_any_element(),
            ],
            Shows::Plan(run, page) => {
                let (run, page) = (run.clone(), page.clone());
                self.plan_drawn(&run, page.as_deref(), cx)
            }
            Shows::Compared(it) => self.compared_drawn(it, cx),
            Shows::Runs(_) => self.runs_drawn(cx),
            Shows::Apply(run) => self.apply_drawn(&run.clone(), cx),
            Shows::Init(run, _) => self.init_drawn(run, cx),
            Shows::Checked(validation, _) => self.checked_drawn(validation, cx),
            Shows::Test(run, _) => self.test_drawn(run, cx),
            Shows::State(read, _) => self.state_drawn(read, cx),
        };
        let applies = self.applies_drawn(cx);
        let says = self.says.clone().map(|it| {
            div()
                .flex_none()
                .px(px(12.0))
                .py(px(8.0))
                .border_t_1()
                .border_color(theme.border)
                .text_color(theme.orange_text)
                .debug_selector(|| "says".into())
                .child(it)
        });
        let press = cx.listener(|this, _: &MouseDownEvent, window: &mut Window, cx| {
            window.focus(&this.focus, cx);
            window.prevent_default();
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .track_focus(&self.focus)
            .key_context("TerraformPlan")
            .text_size(px(12.5))
            .text_color(theme.text)
            .on_mouse_down(MouseButton::Left, press)
            .child(self.header(cx))
            .children(applies)
            .child(div().flex_1().min_h_0().flex().flex_col().children(body))
            .children(says)
    }
}
