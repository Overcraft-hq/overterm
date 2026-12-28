//! What Overterm has run of terraform since it was started, in every window and for agents
//! too: the last first, and what is still kept opens. Nothing of it is written down.

use std::collections::BTreeSet;
use std::sync::Arc;

use gpui::accesskit::Role;
use gpui::{AnyElement, Context, SharedString, div, prelude::*, px, uniform_list};
use overterm_terraform::said::escaped;
use overterm_terraform_run::{By, Logged, Opened, Scope, Went, What};
use overterm_window::{color, push, status, tip};

use crate::card::{said, small};
use crate::jobs::{Job, Wanted};
use crate::page::ago;
use crate::plan::{PlanView, Shows};
use crate::reading::{Overview, name};

const HIGH: f32 = 40.0;
/// So many of what was asked for are remembered, for an init or a test to be done again.
const ASKED: usize = 40;

pub(crate) fn what(what: &What) -> String {
    match what {
        What::Plan(Scope::All) => "Plan".to_owned(),
        What::Plan(Scope::Destroy) => "Plan to destroy".to_owned(),
        What::Plan(Scope::Drift) => "Drift check".to_owned(),
        What::Plan(Scope::Only(_)) => "Plan of a part".to_owned(),
        What::Plan(Scope::Replacing(_)) => "Plan to replace".to_owned(),
        What::Init => "Init".to_owned(),
        What::Prepare => "Init for validate".to_owned(),
        What::Test(None) => "Tests".to_owned(),
        What::Test(Some(file)) => format!("Tests of {}", escaped(file)),
        What::Apply => "Apply".to_owned(),
        What::Unlock(_) => "Force unlock".to_owned(),
        What::Typed { said, .. } => escaped(said).into_owned(),
    }
}

fn by(by: By) -> &'static str {
    match by {
        By::Person => "you",
        By::Agent => "an agent",
        By::Overterm => "a new worktree",
        By::Before => "before this start",
        By::Terminal => "a terminal",
    }
}

impl PlanView {
    /// The list, over what is shown.
    pub fn show_runs(&mut self, cx: &mut Context<Self>) {
        if matches!(self.shows, Shows::Runs(_) | Shows::Starting(_)) {
            return;
        }
        let before = std::mem::replace(&mut self.shows, Shows::Nothing);
        self.show(Shows::Runs(Box::new(before)), cx);
    }

    /// What was shown before the list.
    fn leave_runs(&mut self, cx: &mut Context<Self>) {
        if let Shows::Runs(before) = std::mem::replace(&mut self.shows, Shows::Nothing) {
            self.show(*before, cx);
            self.set_lines(cx);
        }
    }

    /// Of an init or tests that were begun here.
    pub fn was_asked(&mut self, run: &Opened, wanted: &Wanted) {
        let Some(began) = began(run) else { return };
        self.asked.push((began, wanted.clone()));
        let much = self.asked.len().saturating_sub(ASKED);
        self.asked.drain(..much);
    }

    pub fn open_run(&mut self, line: &Logged, cx: &mut Context<Self>) {
        let Some(run) = self.session(cx).opened(line) else { return };
        let run = match run {
            Opened::Plan(run) => return self.show(Shows::Plan(run, None), cx),
            Opened::Apply(run) => return self.show(Shows::Apply(run), cx),
            run => run,
        };
        let asked = began(&run);
        let known = self.asked.iter().find(|it| Some(it.0) == asked).map(|it| it.1.clone());
        let (shared, place) = (self.app.read(cx).shared.clone(), line.place.clone());
        let job = match &run {
            Opened::Test(run) => Job::Test(run.only().map(str::to_owned)),
            _ => Job::Init,
        };
        // Of an agent's, or another window's.
        let wanted = cx.background_executor().spawn(async move {
            let read = || {
                let overview = Arc::new(Overview::read(&shared, &place.checkout)?);
                let (files, settings) = (Vec::new(), Vec::new());
                Some(Wanted { overview, path: place.root.clone(), files, settings, job })
            };
            known.or_else(read)
        });
        self.starting = Some(cx.spawn(async move |this, cx| {
            let wanted = wanted.await;
            let _ = this.update(cx, |this, cx| {
                this.starting = None;
                match (run, wanted) {
                    (Opened::Init(run), Some(it)) => this.show(Shows::Init(run, it), cx),
                    (Opened::Test(run), Some(it)) => this.show(Shows::Test(run, it), cx),
                    _ => {
                        this.says = Some("Its checkout can’t be read any more.".into());
                        cx.notify();
                    }
                }
            });
        }));
    }

    pub fn runs_drawn(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = &self.theme;
        let back = push("Back", false, theme)
            .debug_selector(|| "back".into())
            .on_click(cx.listener(|this, _, _, cx| this.leave_runs(cx)));
        let title = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.0))
            .px(px(12.0))
            .py(px(6.0))
            .child(small(theme).flex_1().min_w_0().child("Since Overterm was started"))
            .child(back);
        if self.runs.is_empty() {
            let words = "Nothing was run since Overterm was started.";
            return vec![title.into_any_element(), said(words, theme).into_any_element()];
        }
        let rows = uniform_list("runs", self.runs.len(), cx.processor(Self::run_rows));
        let rows = rows.track_scroll(&self.scroll).flex_1().min_h_0();
        vec![title.into_any_element(), rows.into_any_element()]
    }

    fn run_rows(
        &mut self,
        range: std::ops::Range<usize>,
        _: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let (theme, session) = (self.theme, self.session(cx));
        let tops: BTreeSet<_> = self.runs.iter().map(|it| &it.place.checkout).collect();
        let row = |line: &Logged| {
            let (place, is_kept) = (&line.place, session.opened(line).is_some());
            let checkout = place.checkout.file_name().unwrap_or_default().to_string_lossy();
            let checkout = escaped(&checkout).into_owned();
            let (kind, root) = (what(&line.what), name(place.name()));
            let (is_typed, is_whole) = match &line.what {
                What::Typed { is_whole, .. } => (true, *is_whole),
                _ => (false, false),
            };
            let of = match tops.len() {
                _ if is_whole => format!("{checkout} · which root isn’t known"),
                0 | 1 => format!("{root} · {}", name(&place.workspace)),
                _ => format!("{checkout} · {root} · {}", name(&place.workspace)),
            };
            let (tone, how) = match &line.end {
                None => (theme.accent_text, "goes on…".to_owned()),
                Some((Went::Well, words)) => (theme.text2, words.clone()),
                Some((Went::NotSaid, words)) => (theme.orange_text, words.clone()),
                Some((Went::Stopped, words)) => (theme.text3, words.clone()),
                Some((Went::Badly, words)) => (color(status::FAILED), words.clone()),
            };
            let age = line.began.elapsed().map(ago).unwrap_or_default();
            let more = match is_typed {
                _ if is_whole => "\nEvery plan of this checkout from before is old.",
                true => "\nEvery plan of its state from before is old.",
                false if is_kept => "",
                false => "\nIt isn’t kept any more.",
            };
            let of_which = match is_whole {
                true => format!("{kind} in {checkout}: which state it was at isn’t known"),
                false => {
                    format!("{kind} of {root}, workspace {}, in {checkout}", name(&place.workspace))
                }
            };
            let whole = format!("{of_which}\nBegun by {}, {age}\n{how}{more}", by(line.by));
            let (number, opened, hovered) = (line.number(), line.clone(), theme.row_hovered);
            let first = div()
                .flex()
                .gap(px(6.0))
                .child(div().flex_none().child(kind.clone()))
                .child(div().flex_1().min_w_0().truncate().text_color(theme.text2).child(of))
                .child(small(&theme).flex_none().child(age));
            let second = small(&theme)
                .flex()
                .gap(px(6.0))
                .child(div().flex_1().min_w_0().truncate().text_color(tone).child(how))
                .child(div().flex_none().text_color(theme.text3).child(by(line.by)));
            div()
                .id(SharedString::from(format!("run {number}")))
                .debug_selector(move || format!("run {number}"))
                .role(Role::ListItem)
                .aria_label(whole.clone())
                .w_full()
                .h(px(HIGH))
                .flex()
                .flex_col()
                .justify_center()
                .px(px(12.0))
                .when(is_kept, |it| {
                    it.cursor_pointer()
                        .hover(move |style| style.bg(hovered))
                        .on_click(cx.listener(move |this, _, _, cx| this.open_run(&opened, cx)))
                })
                .tooltip(tip(whole, &theme))
                .child(first)
                .child(second)
                .into_any_element()
        };
        self.runs[range].iter().map(row).collect()
    }
}

fn began(run: &Opened) -> Option<std::time::SystemTime> {
    match run {
        Opened::Init(run) => Some(run.began()),
        Opened::Test(run) => Some(run.began()),
        Opened::Plan(_) | Opened::Apply(_) => None,
    }
}
