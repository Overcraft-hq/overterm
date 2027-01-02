//! `C`: the same object at two places, in another context or another namespace. Each side
//! is asked for once, each by its own context's proxy, and nothing of it is kept.
//!
//! A Secret isn't compared: this version asks for none.

use std::rc::Rc;

use gpui::{
    AnyElement, Context, Div, FontWeight, SharedString, Task, UniformListScrollHandle, Window, div,
    prelude::*, px, uniform_list,
};
use overterm_kube::{Answer, Unanswered};
use overterm_kube_detail::JSON;
use overterm_kube_detail::history::compare::{Change, Line, elsewhere};
use overterm_kube_detail::object::{Object, Place};
use overterm_kube_rows::ask::Ask;
use overterm_kube_rows::slots::For;
use overterm_kube_rows::status::Status;
use overterm_window::push;

use crate::charting::Charting;
use crate::detail::history::line;
use crate::detail::view::alone;
use crate::page::{Over, Page};
use crate::picker::Picker;

const NO_SECRET: &str = "A Secret isn't compared: this version asks for none.";
const NOT_SHOWN: &str = "Without status, managed fields and what names each copy. An \
                         environment's values that look secret are masked.";

pub struct Compared {
    /// `deployment/web: shop ↔ tools`.
    pub title: String,
    /// `None` while they are read.
    pub came: Option<Result<Rc<Vec<Line>>, String>>,
    /// What isn't compared, and what isn't shown.
    pub note: SharedString,
    /// What is said while they are read.
    reads: &'static str,
    /// The checkout's chart that it is of: an upgrade may follow.
    pub chart: Option<Charting>,
    /// What lies there again once this is closed.
    pub under: Option<Box<Over>>,
    scroll: UniformListScrollHandle,
    _reads: Task<()>,
}

impl Compared {
    /// `reads`: both of them, and what isn't the same.
    pub fn new(
        title: String,
        note: &'static str,
        reads: impl Future<Output = Result<Vec<Line>, String>> + 'static,
        cx: &mut Context<Page>,
    ) -> Self {
        let _reads = cx.spawn(async move |this, cx| {
            let came = reads.await;
            let _ = this.update(cx, |this, cx| {
                if let Some(Over::Compared(it)) = &mut this.over {
                    it.came = Some(came.map(Rc::new));
                    cx.notify();
                }
            });
        });
        Self { _reads, ..Self::empty(title, note.into(), "Reading both…") }
    }

    /// Who reads it puts in what came.
    pub fn of_chart(title: String, reads: &'static str, chart: Charting) -> Self {
        Self { chart: Some(chart), ..Self::empty(title, SharedString::default(), reads) }
    }

    fn empty(title: String, note: SharedString, reads: &'static str) -> Self {
        Self {
            title,
            came: None,
            note,
            reads,
            chart: None,
            under: None,
            scroll: UniformListScrollHandle::new(),
            _reads: Task::ready(()),
        }
    }
}

/// Where one is: `fake-dev/shop`.
pub fn side(context: &str, namespace: Option<&str>) -> String {
    namespace.map_or(context.to_owned(), |it| format!("{context}/{it}"))
}

fn object(
    answer: Result<Answer, Unanswered>,
    spoken: &str,
    context: &str,
    namespace: Option<&str>,
) -> Result<Object, String> {
    let at = side(context, namespace);
    let answer = answer.map_err(|why| why.said(context))?;
    match answer.code {
        200..300 => Object::read(&answer.body).map_err(|why| format!("{at}: {why}")),
        404 => Err(format!("{at} has no {spoken}.")),
        code => {
            let why = Status::of_answer(code, answer.retry_after.as_deref(), &answer.body);
            Err(format!("{spoken} of {at} couldn't be read: {}", why.message))
        }
    }
}

/// As it is copied.
fn written(it: &Line) -> String {
    let sign = match it.change {
        Change::Added => "+",
        Change::Removed => "-",
        Change::Same => " ",
        Change::Skipped => "⋯ ",
    };
    format!("{sign}{}", it.text)
}

impl Page {
    /// The one that is chosen alone, else the one whose detail shows.
    fn compares(&self) -> Option<Place> {
        match &overterm_resource_list::chosen_names(self)[..] {
            [] => self.opened_detail().map(|it| it.place.clone()),
            [one] => self.place_of_row(one),
            _ => None,
        }
    }

    pub fn picks_elsewhere(&mut self, cx: &mut Context<Self>) -> Option<Picker> {
        let Some(place) = self.compares() else {
            self.say("Select one object to compare it.", cx);
            return None;
        };
        if place.is("", "namespaces") {
            return self.picks_namespace_elsewhere(&place.name, cx);
        }
        if place.is_secret() {
            self.say(NO_SECRET, cx);
            return None;
        }
        if place.namespace.is_some() {
            self.want_names(cx);
        }
        let shown = self.looks.as_ref()?.context.name.clone();
        let contexts = self.clusters.read(cx).contexts.clone();
        if place.namespace.is_none() && contexts.iter().all(|it| it.name == shown) {
            self.say("There is no other context to compare it with.", cx);
            return None;
        }
        let namespace = place.namespace.as_deref();
        Some(Picker::elsewhere(&contexts, &shown, namespace, &self.names().0))
    }

    /// More namespaces became known while it is picked.
    pub fn learn_elsewhere(&mut self, cx: &mut Context<Self>) {
        let (Some(place), Some(looks)) = (self.compares(), &self.looks) else { return };
        let contexts = &self.clusters.read(cx).contexts;
        let is_one = place.is("", "namespaces");
        let namespace = if is_one { Some(&*place.name) } else { place.namespace.as_deref() };
        let next = Picker::elsewhere(contexts, &looks.context.name, namespace, &self.names().0);
        if let Some(Over::Picker { picker, .. }) = &mut self.over {
            picker.take(next);
        }
    }

    pub fn compare(
        &mut self,
        context: Option<String>,
        namespace: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(here), Some(looks)) = (self.compares(), &self.looks) else { return };
        let mine = looks.context.clone();
        let clusters = self.clusters.read(cx);
        let theirs = context.as_deref().map_or(Some(&mine), |it| clusters.contexts.get(it));
        let Some(theirs) = theirs.cloned() else {
            return self.say("The context is gone.", cx);
        };
        if here.is("", "namespaces") {
            let there = namespace.unwrap_or_else(|| here.name.clone());
            return self.compare_namespaces((mine, here.name), (theirs, there), window, cx);
        }
        self.compare_at(here, &mine, &theirs, namespace, cx);
    }

    /// One object of `mine` against the one that is called so in a namespace of `theirs`.
    pub fn compare_at(
        &mut self,
        here: Place,
        mine: &overterm_kube::Context,
        theirs: &overterm_kube::Context,
        namespace: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let Some(ways) = self.clusters.read(cx).ways().cloned() else {
            return self.say("The context is gone.", cx);
        };
        if theirs.name == mine.name && namespace == here.namespace {
            return self.say("That is the object itself: pick another context or namespace.", cx);
        }
        let there = Place { namespace, ..here.clone() };
        let spoken = format!("{}/{}", here.title.to_lowercase(), here.name);
        let said = |context: &str, place: &Place| match &place.namespace {
            Some(namespace) if mine.name == theirs.name => namespace.clone(),
            namespace => side(context, namespace.as_deref()),
        };
        let (from, to) = (said(&mine.name, &here), said(&theirs.name, &there));
        let title = format!("{spoken}: {from} ↔ {to}");
        let ask = |place: &Place| Ask { path: place.path(), accept: JSON };
        let first = ways.get(mine, For::Page, ask(&here));
        let second = ways.get(theirs, For::Asked, ask(&there));
        let (mine, theirs) = (mine.name.clone(), theirs.name.clone());
        let reads = cx.background_executor().spawn(async move {
            let (first, second) = futures::join!(first, second);
            let first = object(first, &spoken, &mine, here.namespace.as_deref())?;
            let second = object(second, &spoken, &theirs, there.namespace.as_deref())?;
            Ok(elsewhere(&first, &second))
        });
        let under = self.over.take().filter(|it| matches!(it, Over::Namespaces(_))).map(Box::new);
        let compared = Compared::new(title, NOT_SHOWN, reads, cx);
        self.over = Some(Over::Compared(Compared { under, ..compared }));
        cx.notify();
    }

    pub fn compared_drawn(&self, it: &Compared, cx: &mut Context<Self>) -> Div {
        let theme = self.theme;
        let small = || div().text_size(px(11.0)).text_color(theme.text3);
        let lines = it.came.as_ref().and_then(|it| it.as_ref().ok()).filter(|it| !it.is_empty());
        let body: AnyElement = match (&it.came, lines) {
            (None, _) => alone(it.reads, &theme).into_any_element(),
            (Some(Err(why)), _) => alone(why.clone(), &theme).into_any_element(),
            (Some(Ok(_)), None) => alone(
                if it.chart.is_some() { "Nothing would change." } else { "Both are the same." },
                &theme,
            )
            .into_any_element(),
            (Some(Ok(_)), Some(lines)) => {
                let (lines, count) = (lines.clone(), lines.len());
                let draw = move |range: std::ops::Range<usize>,
                                 _: &mut gpui::Window,
                                 _: &mut gpui::App| {
                    range.map(|at| line(&lines[at], &theme)).collect::<Vec<_>>()
                };
                let height = (count as f32 * 17.0).min(480.0);
                let list = uniform_list("compared", count, draw).track_scroll(&it.scroll);
                list.h(px(height)).into_any_element()
            }
        };
        let counts = lines.map(|lines| {
            let count = |change| lines.iter().filter(|it| it.change == change).count();
            small().child(format!("+{} −{}", count(Change::Added), count(Change::Removed)))
        });
        let copy = lines.map(|lines| {
            let lines = lines.clone();
            push("Copy", false, &theme).on_click(cx.listener(move |this, _, _, cx| {
                this.copy(lines.iter().map(written).collect::<Vec<_>>().join("\n"), cx);
            }))
        });
        // By a chart that is rendered anew: somebody may be at work in the checkout.
        let chart = it.chart.clone().filter(|_| matches!(it.came, Some(Ok(_))));
        let upgrade = chart.map(|chart| {
            let chart = Charting { upgrades: true, ..chart };
            push("Upgrade in a Tab…", false, &theme).debug_selector(|| "upgrade".into()).on_click(
                cx.listener(move |this, _, window, cx| {
                    this.compares_chart(chart.clone(), window, cx);
                }),
            )
        });
        let title = div().flex_1().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD);
        let head = div().flex().items_center().gap(px(8.0)).px(px(12.0)).pt(px(10.0));
        let head = head
            .child(title.child(it.title.clone()))
            .children(counts)
            .children(copy)
            .children(upgrade);
        div()
            .debug_selector(|| "compared".into())
            .flex()
            .flex_col()
            .min_h_0()
            .gap(px(6.0))
            .pb(px(10.0))
            .child(head)
            .child(small().px(px(12.0)).child(it.note.clone()))
            .child(body)
            .child(small().px(px(12.0)).child("Any key closes this"))
    }
}
