//! Which version of a workload runs in the pinned contexts, on its Overview.
//!
//! One GET in each, once, while that shows, by a way that nothing else has a use for. One of
//! production is read when it is pressed and not before.

use gpui::accesskit::Role;
use gpui::{Context as Cx, Div, FontWeight, Task, div, prelude::*, px};
use overterm_kube::{Answer, Unanswered};
use overterm_kube_detail::JSON;
use overterm_kube_detail::object::{Link, Object, Place};
use overterm_kube_detail::tab::Tab;
use overterm_kube_detail::versions::{Runs, has_one};
use overterm_kube_rows::ask::Ask;
use overterm_kube_rows::slots::For;
use overterm_kube_rows::status::Status;
use overterm_window::{color, push, status, tip};

use super::view::caption;
use crate::clusters::wall;
use crate::going::{Going, To};
use crate::page::Page;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Reading,
    Runs(Runs),
    /// It has none of that name.
    Absent,
    /// Production, that nobody asked to read.
    Held,
    NotRead(String),
}

/// One of the other contexts.
pub struct Cell {
    pub context: String,
    pub title: String,
    is_production: bool,
    pub state: State,
    _read: Option<Task<()>>,
}

/// The other contexts, as they were pinned when they were read.
#[derive(Default)]
pub struct Versions {
    of: Vec<String>,
    pub cells: Vec<Cell>,
}

fn state(answer: Result<Answer, Unanswered>, context: &str) -> State {
    match answer {
        Err(why) => State::NotRead(why.said(context)),
        Ok(it) if it.code == 404 => State::Absent,
        Ok(it) if (200..300).contains(&it.code) => match Object::read(&it.body) {
            Ok(object) => State::Runs(Runs::of(&object)),
            Err(why) => State::NotRead(why.to_string()),
        },
        Ok(it) => {
            State::NotRead(Status::of_answer(it.code, it.retry_after.as_deref(), &it.body).message)
        }
    }
}

/// The kind by its full name, which the page goes by.
fn listed(place: &Place) -> Option<&'static str> {
    ["deployments.apps", "statefulsets.apps", "daemonsets.apps", "rollouts.argoproj.io"]
        .into_iter()
        .find(|it| *it == place.kind.to_string())
}

impl Page {
    /// Asks the pinned contexts that weren't asked yet, while the Overview shows.
    pub(super) fn look_at_versions(&mut self, cx: &mut Cx<Self>) {
        let is_shown = self.is_shown && self.tab == Tab::Overview;
        let Some(opened) = self.opened_detail().filter(|it| is_shown && has_one(&it.place)) else {
            return;
        };
        let Some(own) = self.looks.as_ref().map(|it| it.context.name.clone()) else { return };
        let clusters = self.clusters.read(cx);
        let pinned: Vec<_> =
            clusters.options().pinned.iter().filter(|it| **it != own).cloned().collect();
        if opened.versions.of == pinned {
            return;
        }
        let cells = pinned.iter().filter_map(|name| {
            let context = clusters.contexts.get(name)?;
            let is_production = context.is_as_production();
            Some(Cell {
                context: name.clone(),
                title: context.title().to_owned(),
                is_production,
                state: if is_production { State::Held } else { State::Reading },
                _read: None,
            })
        });
        let cells: Vec<_> = cells.collect();
        let reads: Vec<_> =
            cells.iter().filter(|it| !it.is_production).map(|it| it.context.clone()).collect();
        if let Some(opened) = self.opened_detail_mut() {
            opened.versions = Versions { of: pinned, cells };
        }
        reads.iter().for_each(|it| self.read_version(it, For::Spare, cx));
    }

    fn read_version(&mut self, name: &str, whose: For, cx: &mut Cx<Self>) {
        let clusters = self.clusters.read(cx);
        let (Some(context), Some(ways)) = (clusters.contexts.get(name), clusters.ways()) else {
            return;
        };
        let Some(place) = self.opened_detail().map(|it| it.place.clone()) else { return };
        let gets = ways.get(context, whose, Ask { path: place.path(), accept: JSON });
        let name = name.to_owned();
        let of = name.clone();
        let read = cx.background_executor().spawn(async move { state(gets.await, &of) });
        let own = name.clone();
        let task = cx.spawn(async move |this, cx| {
            let state = read.await;
            let _ = this.update(cx, |this, cx| {
                if let Some(cell) = this.version_of(&own) {
                    cell.state = state;
                    cx.notify();
                }
            });
        });
        // It goes with the object that it is of.
        if let Some(cell) = self.version_of(&name) {
            (cell.state, cell._read) = (State::Reading, Some(task));
        }
        cx.notify();
    }

    fn version_of(&mut self, context: &str) -> Option<&mut Cell> {
        self.opened_detail_mut()?.versions.cells.iter_mut().find(|it| it.context == context)
    }

    /// Reads what wasn't yet, and goes to what was.
    fn press_version(&mut self, context: &str, cx: &mut Cx<Self>) {
        let Some(state) = self.version_of(context).map(|it| it.state.clone()) else { return };
        match state {
            State::Reading => {}
            State::Held | State::NotRead(_) => self.read_version(context, For::Asked, cx),
            State::Absent => self.say(format!("{context} has none of that name."), cx),
            State::Runs(_) => {
                let Some(place) = self.opened_detail().map(|it| it.place.clone()) else { return };
                let (Some(kind), Some(namespace)) = (listed(&place), place.namespace.clone())
                else {
                    return;
                };
                let version = format!("{}/{}", place.kind.group, place.kind.version);
                let link = Link::new(&version, &place.title, Some(&namespace), &place.name);
                let context = context.to_owned();
                self.go_to(Going { context, namespace, to: To::Object(kind, link) }, cx);
            }
        }
    }

    pub(super) fn versions_drawn(&self, cx: &mut Cx<Self>) -> Option<Div> {
        let (theme, now) = (&self.theme, wall());
        let opened = self.opened_detail().filter(|it| !it.versions.cells.is_empty())?;
        let here = opened.kept.read(|it| it.object().map(Runs::of));
        let own = &self.looks.as_ref()?.context;
        let small = || div().flex_none().text_size(px(11.0)).text_color(theme.text3);
        let row = |title: &str, is_production: bool| {
            let ink = if is_production { color(status::FAILED) } else { theme.text2 };
            let title =
                div().w(px(150.0)).flex_none().truncate().text_color(ink).child(title.to_owned());
            div().flex().items_center().gap(px(8.0)).min_h(px(24.0)).px(px(6.0)).child(title)
        };
        let runs = |it: &Runs| {
            let said = div().flex_1().min_w_0().truncate().child(it.said());
            let age = it.age(now).map(|it| small().child(format!("{it} ago")));
            div().flex_1().min_w_0().flex().items_center().gap(px(8.0)).child(said).children(age)
        };
        let first = row(own.title(), own.is_production());
        let first = first.children(here.as_ref().map(runs)).child(small().child("shown"));
        let others = opened.versions.cells.iter().map(|cell| {
            let grey =
                |words: String| div().flex_1().min_w_0().text_color(theme.text3).child(words);
            let (body, says) = match &cell.state {
                State::Reading => (grey("Reading it…".into()), ""),
                State::Held => (grey("Production: read when you press it".into()), "Read"),
                State::Absent => (grey("none of that name".into()), ""),
                State::NotRead(why) => (grey(format!("Not read: {why}")), "Try Again"),
                State::Runs(it) => match &here {
                    Some(here) if here.images != it.images => (runs(it), "differs"),
                    Some(_) => (runs(it), "the same"),
                    None => (runs(it), ""),
                },
            };
            let (name, selector) = (cell.context.clone(), format!("version in {}", cell.context));
            let ink = if says == "differs" { theme.orange_text } else { theme.text3 };
            let says = small().text_color(ink).font_weight(FontWeight::MEDIUM).child(says);
            row(&cell.title, cell.is_production)
                .id(gpui::SharedString::from(selector.clone()))
                .debug_selector(move || selector)
                .role(Role::Button)
                .aria_label(format!("{} {}", cell.title, cell.said()))
                .rounded(px(5.0))
                .hover(|it| it.bg(theme.row_hovered))
                .tooltip(tip(cell.context.clone(), theme))
                .child(body)
                .child(says)
                .on_click(cx.listener(move |this, _, _, cx| this.press_version(&name, cx)))
        });
        let again = push("Read Again", false, theme).on_click(cx.listener(|this, _, _, cx| {
            let cells = this.opened_detail().into_iter().flat_map(|it| &it.versions.cells);
            let read = cells.filter(|it| !matches!(it.state, State::Held | State::Reading));
            let read: Vec<_> = read.map(|it| it.context.clone()).collect();
            read.iter().for_each(|it| this.read_version(it, For::Asked, cx));
        }));
        let head = div().flex().items_center().gap(px(8.0));
        let head = head.child(caption("Which version runs where", theme)).child(again);
        let all = div().flex_none().flex().flex_col().gap(px(3.0)).child(head).child(first);
        Some(all.children(others.collect::<Vec<_>>()))
    }
}

impl Cell {
    pub fn said(&self) -> String {
        match &self.state {
            State::Reading => "is read".into(),
            State::Runs(it) => it.said(),
            State::Absent => "has none of that name".into(),
            State::Held => "is production, read when it is pressed".into(),
            State::NotRead(why) => format!("wasn't read: {why}"),
        }
    }
}
