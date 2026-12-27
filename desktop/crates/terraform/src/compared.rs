//! Two plans of one root and workspace side by side: the one that is shown, and another of
//! this checkout or of another worktree. What is sensitive in both isn't compared.

use std::path::PathBuf;
use std::sync::Arc;

use gpui::{AnyElement, Context, Div, SharedString, div, prelude::*, px, uniform_list};
use overterm_terraform::compare::{Changed, Comparison, Difference};
use overterm_terraform::plan::{Action, OutputChange};
use overterm_terraform::said::escaped;
use overterm_terraform::value::{Path, Value};
use overterm_terraform_run::session::{PlanNow, PlanRun};
use overterm_window::push;

use crate::card::said;
use crate::lines::{LONG, Line, Tone};
use crate::page::{ago, wide};
use crate::plan::{Page, PlanView, Shows, sentence};
use crate::reading::name;

pub(crate) struct Compared {
    run: PlanRun,
    page: Arc<Page>,
    pub other: PlanRun,
    /// `None` until they are compared.
    pub said: Option<String>,
}

/// So many values of one resource, and so many names of what isn't compared.
const VALUES: usize = 12;
const NAMES: usize = 8;

impl PlanView {
    /// The other plans that `run` can be laid beside, the last first, each with the folder
    /// that it is of. Only of this repository: another's root may have the same name.
    pub fn comparable(
        &self,
        run: &PlanRun,
        page: &Page,
        cx: &Context<Self>,
    ) -> Vec<(String, PlanRun)> {
        let its = run.place();
        let tree = |other: &PlanRun| {
            let place = other.place();
            let is_it = other.id() != run.id()
                && (&place.root, &place.workspace) == (&its.root, &its.workspace)
                && other.scope() == run.scope()
                && matches!(other.now(), PlanNow::Planned(_));
            let is_its = |(_, top): &&(String, PathBuf)| *top == place.checkout;
            page.trees.iter().find(is_its).filter(|_| is_it).map(|(name, _)| name.clone())
        };
        let all = self.session(cx).all_plans();
        all.into_iter().filter_map(|other| Some((tree(&other)?, other))).collect()
    }

    /// Lays `other` beside the plan that is shown, or the last one there is.
    pub fn compare(&mut self, other: Option<PlanRun>, cx: &mut Context<Self>) {
        let (run, page) = match &self.shows {
            Shows::Plan(run, Some(page)) => (run.clone(), page.clone()),
            Shows::Compared(it) => (it.run.clone(), it.page.clone()),
            _ => return,
        };
        let last = || self.comparable(&run, &page, cx).into_iter().next().map(|(_, it)| it);
        let Some(other) = other.or_else(last) else { return };
        let PlanNow::Planned(theirs) = other.now() else { return };
        let (ours, is_older) = (page.shown.clone(), other.began() <= run.began());
        let compared = cx.background_executor().spawn(async move {
            let (older, newer) = if is_older { (theirs, ours) } else { (ours, theirs) };
            let comparison = Comparison::of(&older.plan, &newer.plan);
            (comparison.said(), lines(&comparison))
        });
        let id = other.id().to_owned();
        self.show(Shows::Compared(Compared { run, page, other, said: None }), cx);
        self.starting = Some(cx.spawn(async move |this, cx| {
            let (said, lines) = compared.await;
            let _ = this.update(cx, |this, cx| {
                this.starting = None;
                let Shows::Compared(now) = &mut this.shows else { return };
                if now.other.id() == id {
                    now.said = Some(said);
                    this.lines = lines;
                    cx.notify();
                }
            });
        }));
    }

    pub fn compare_button(
        &self,
        run: &PlanRun,
        page: &Page,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        (!self.comparable(run, page, cx).is_empty()).then(|| {
            let button = push("Compare", false, &self.theme).debug_selector(|| "compare".into());
            button.on_click(cx.listener(|this, _, _, cx| this.compare(None, cx))).into_any_element()
        })
    }

    pub fn compared_drawn(&self, it: &Compared, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = &self.theme;
        let (run, page) = (it.run.clone(), it.page.clone());
        let others = self.comparable(&run, &page, cx);
        let back = {
            let (run, page) = (run.clone(), page.clone());
            push("Back", false, theme).debug_selector(|| "back".into()).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.show(Shows::Plan(run.clone(), Some(page.clone())), cx);
                    this.set_lines(cx);
                },
            ))
        };
        let place = run.place();
        let says = format!("workspace {} · two plans", name(&place.workspace));
        let title = self.title(place.name(), says, vec![back.into_any_element()]);
        let age = |run: &PlanRun| run.began().elapsed().map(ago).unwrap_or_default();
        let of = |other: &PlanRun| {
            let top = &other.place().checkout;
            let tree = page.trees.iter().find(|(_, its)| its == top);
            let tree = tree.map(|(name, _)| escaped(name)).unwrap_or_default();
            format!("{tree}, {}", age(other))
        };
        let (older, newer) = match it.other.began() <= run.began() {
            true => (&it.other, &run),
            false => (&run, &it.other),
        };
        let both = format!("From the older one ({}) to the newer ({})", of(older), of(newer));
        let mut all = vec![title.into_any_element()];
        all.push(wide(both, theme.text2).into_any_element());
        if others.len() > 1 {
            all.push(self.choices(others, it, cx).into_any_element());
        }
        let Some(words) = &it.said else {
            all.push(wide("Comparing…", theme.text2).into_any_element());
            return all;
        };
        let sum = words.clone();
        let words = wide(sentence(words), theme.text);
        all.push(words.debug_selector(move || format!("sum {sum}")).into_any_element());
        if self.lines.is_empty() {
            all.push(said("Both do the same.", theme).into_any_element());
        }
        let rows = uniform_list("compared", self.lines.len(), cx.processor(Self::rows));
        let rows = rows.track_scroll(&self.scroll).flex_1().min_h_0();
        all.push(rows.into_any_element());
        all
    }

    /// Which one it is laid beside.
    fn choices(
        &self,
        others: Vec<(String, PlanRun)>,
        it: &Compared,
        cx: &mut Context<Self>,
    ) -> Div {
        let choice = |(tree, other): (String, PlanRun)| {
            let age = other.began().elapsed().map(ago).unwrap_or_default();
            let (id, is_it) = (other.id().to_owned(), other.id() == it.other.id());
            push(format!("{}, {age}", escaped(&tree)), is_it, &self.theme)
                .id(SharedString::from(format!("beside {id}")))
                .debug_selector(move || format!("beside {id}"))
                .on_click(cx.listener(move |this, _, _, cx| this.compare(Some(other.clone()), cx)))
        };
        let choices: Vec<_> = others.into_iter().map(choice).collect();
        div().flex().flex_none().flex_wrap().gap(px(4.0)).px(px(12.0)).py(px(4.0)).children(choices)
    }
}

/// What the newer one does that the older one didn't, as lines.
pub(crate) fn lines(comparison: &Comparison) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut title = None;
    let mut under = |title_of: &'static str, lines: &mut Vec<Line>| {
        if title.replace(title_of) != Some(title_of) {
            lines.push(Line::Title(title_of));
        }
    };
    for one in &comparison.resources {
        under(group(one), &mut lines);
        resource(one, &mut lines);
    }
    for one in &comparison.outputs {
        under("Outputs", &mut lines);
        let of = |output: &Option<OutputChange>| {
            let Some(output) = output else { return "—".to_owned() };
            let value = match output.is_sensitive {
                true => "(sensitive)".to_owned(),
                false => side(output.after.as_ref()),
            };
            format!("{} {value}", output.action.word())
        };
        let text = format!("{}: {} → {}", escaped(&one.name), of(&one.before), of(&one.now));
        lines.push(Line::Said { sign: ' ', text, tone: Tone::Plain });
    }
    lines
}

fn group(one: &Changed) -> &'static str {
    match one.what {
        _ if one.is_riskier() => "Riskier than before",
        Difference::New => "Planned now, and not before",
        Difference::Action => "Planned in both, to be done otherwise",
        Difference::Values => "The same with other values",
        Difference::Gone => "Planned before, and no more",
    }
}

fn side(value: Option<&Value>) -> String {
    value.map_or("—".to_owned(), |it| it.said(LONG))
}

fn resource(one: &Changed, lines: &mut Vec<Line>) {
    let word = |action: Option<Action>| action.map_or("—", Action::word);
    let becomes = match one.what {
        Difference::New => word(one.now).to_owned(),
        Difference::Gone => format!("{} no more", word(one.before)),
        Difference::Values => word(one.now).to_owned(),
        Difference::Action => format!("{} → {}", word(one.before), word(one.now)),
    };
    let tone = match one.what {
        _ if one.is_riskier() => Tone::Danger,
        Difference::Gone => Tone::Quiet,
        _ => Tone::Plain,
    };
    let sign = one.now.or(one.before).map_or(' ', Action::sign);
    let text = format!("{}   {becomes}", escaped(&one.address));
    lines.push(Line::Said { sign, text, tone });
    let mut under = |text: String, tone| lines.push(Line::Under { text, tone });
    for (path, before, now) in one.values.iter().take(VALUES) {
        let (path, before, now) = (at(path), side(before.as_ref()), side(now.as_ref()));
        under(format!("{path}: {before} → {now}"), Tone::Plain);
    }
    if one.values.len() > VALUES || one.has_more {
        under("and more values".to_owned(), Tone::Quiet);
    }
    let is_nameless = one.values.is_empty() && one.in_one_alone.is_empty();
    if one.what == Difference::Values && is_nameless {
        under("what changes in it is another".to_owned(), Tone::Quiet);
    }
    let named = |paths: &[Path]| {
        let more = if paths.len() > NAMES { ", …" } else { "" };
        paths.iter().take(NAMES).map(at).collect::<Vec<_>>().join(", ") + more
    };
    if !one.in_one_alone.is_empty() {
        let text = format!("sensitive in one of them alone: {}", named(&one.in_one_alone));
        under(text, Tone::Careful);
    }
    if !one.not_compared.is_empty() {
        let text = format!("sensitive, not compared: {}", named(&one.not_compared));
        under(text, Tone::Quiet);
    }
}

fn at(path: &Path) -> String {
    if path.0.is_empty() { "all of it".to_owned() } else { path.to_string() }
}
