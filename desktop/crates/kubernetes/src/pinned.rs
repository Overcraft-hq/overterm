//! The pinned contexts beside each other: a card for each on the Overview, and one kind's
//! rows of all of them in one list (`P`).
//!
//! - **They are read by ways that nothing else needs** ([`For::Spare`]): none is closed for
//!   them, and nobody is asked to sign in. One that finds no way says so.
//! - One context after the other, the first page of each list, again after [`APART`], and
//!   only while it shows.
//! - **Nothing is done from here**: a row and a card lead to their own context's page.

use std::ops::Range;
use std::time::Duration;

use futures::FutureExt as _;
use futures::future::BoxFuture;
use gpui::accesskit::Role;
use gpui::{
    AnyElement, Context as Cx, Div, FontWeight, ScrollStrategy, Stateful, Task,
    UniformListScrollHandle, Window, div, prelude::*, px, uniform_list,
};
use overterm_kube::{Context, Unanswered, Ways};
use overterm_kube_rows::health::Tone;
use overterm_kube_rows::kind::Kind;
use overterm_kube_rows::pinned::{First, MOST, Merged, Shows as Merges};
use overterm_kube_rows::row::RowId;
use overterm_kube_rows::scope::Scope;
use overterm_kube_rows::slots::For;
use overterm_kube_rows::status::Status;
use overterm_resource_list::{filter_box, head};
use overterm_window::{Icon, color, push, status, tip};

use crate::clusters::{Clusters, wall};
use crate::detail::view::alone;
use crate::going::{Going, To};
use crate::page::{Page, Shows};
use crate::view::chip;

pub const APART: Duration = Duration::from_secs(30);
const ROW: f32 = 26.0;
/// How wide the context, the namespace and what isn't the name are.
const WIDE: [f32; 3] = [150.0, 130.0, 110.0];

const NONE: &str = "No context is pinned: a context's menu pins it.";
const NO_LIST: &str = "A kind's list is what shows of all pinned contexts: open one first.";
const NOTHING_HERE: &str =
    "Nothing is done to several contexts at once: ↩ opens the row in its own.";

/// Why there are no rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Not {
    /// There is no way to the cluster: there is none for its other lists either.
    Reached(String),
    Listed(String),
}

impl Not {
    pub fn said(&self) -> &str {
        let (Self::Reached(why) | Self::Listed(why)) = self;
        why
    }
}

/// The namespaces that the page would show it in.
pub fn begins_in(clusters: &Clusters, context: &Context) -> Scope {
    let begins = || Scope::of([context.opens_in().unwrap_or("default")]);
    clusters.remembered.scope(&context.name).unwrap_or_else(begins)
}

/// Those of the pinned contexts that there are.
pub fn pinned(clusters: &Clusters) -> impl Iterator<Item = &Context> {
    clusters.options().pinned.iter().filter_map(|it| clusters.contexts.get(it))
}

pub fn reads(
    ways: &Ways,
    context: &Context,
    kind: &Kind,
    scope: &Scope,
) -> BoxFuture<'static, Result<First, Not>> {
    let asks = First::asks(kind, scope).into_iter();
    let asks: Vec<_> = asks.map(|(of, ask)| (of, ways.get(context, For::Spare, ask))).collect();
    let (name, kind, scope) = (context.name.clone(), kind.clone(), scope.clone());
    async move {
        let mut first = First::new(kind);
        for (namespace, gets) in asks {
            let answer = gets.await.map_err(|why| match why {
                Unanswered::NoWay(_) => Not::Reached(why.said(&name)),
                Unanswered::TooLong { .. } => Not::Listed(why.said(&name)),
            })?;
            if !(200..300).contains(&answer.code) {
                if answer.code == 404 {
                    return Err(Not::Listed(format!("serves no {}", first.rows.kind())));
                }
                let after = answer.retry_after.as_deref();
                let why = Status::of_answer(answer.code, after, &answer.body);
                return Err(Not::Listed(why.message));
            }
            let read = first.take(namespace.as_deref(), &scope, &answer.body, wall());
            read.map_err(|_| Not::Listed("the answer is no list of rows".into()))?;
        }
        Ok(first)
    }
    .boxed()
}

struct Source {
    context: String,
    title: String,
    is_production: bool,
    came: Option<Result<First, Not>>,
}

impl Source {
    fn said(&self) -> String {
        let words = match &self.came {
            None => "reading…".into(),
            Some(Err(why)) => why.said().to_owned(),
            Some(Ok(it)) if it.is_cut => format!("the first {MOST}"),
            Some(Ok(it)) => it.rows.len().to_string(),
        };
        format!("{}: {words}", self.title)
    }
}

/// One kind in all of them.
pub struct Everywhere {
    kind: Kind,
    title: String,
    sources: Vec<Source>,
    pub merged: Merged,
    /// The row that the keys are on, by its context's place.
    chosen: Option<(usize, RowId)>,
    sort: Option<(usize, bool)>,
    is_wide: bool,
    scroll: UniformListScrollHandle,
    _reads: Option<Task<()>>,
}

impl Everywhere {
    fn at(&self) -> Option<usize> {
        let (source, id) = self.chosen.as_ref()?;
        self.merged.lines.iter().position(|it| it.source == *source && it.id == *id)
    }

    fn choose(&mut self, at: usize) {
        self.chosen = self.merged.lines.get(at).map(|it| (it.source, it.id.clone()));
        self.scroll.scroll_to_item(at, ScrollStrategy::Nearest);
    }

    #[cfg(test)]
    pub fn said(&self) -> Vec<String> {
        self.sources.iter().map(Source::said).collect()
    }
}

impl Page {
    /// `P`: the kind that shows, of all pinned contexts, and back.
    pub fn show_all_pinned(&mut self, cx: &mut Cx<Self>) {
        if self.shows == Shows::Pinned {
            let kind = self.kind.clone();
            return self.show_kind(&kind, cx);
        }
        if self.offered().is_none() {
            return self.say(NO_LIST, cx);
        }
        if pinned(self.clusters.read(cx)).next().is_none() {
            return self.say(NONE, cx);
        }
        self.show_apart(Shows::Pinned, cx);
    }

    /// Reads them while they show, by what is known now.
    pub fn look_at_all_pinned(&mut self, cx: &mut Cx<Self>) {
        let catalog = self.looks.as_ref().map(|it| &it.catalog);
        let Some(offered) = catalog.and_then(|it| it.by_full_name(&self.kind)) else { return };
        let (kind, title) = (offered.kind().clone(), offered.title.clone());
        let clusters = self.clusters.read(cx);
        let sources = pinned(clusters).map(|it| Source {
            context: it.name.clone(),
            title: it.title().to_owned(),
            is_production: it.is_production(),
            came: None,
        });
        let sources: Vec<_> = sources.collect();
        let names = |all: &[Source]| all.iter().map(|it| it.context.clone()).collect::<Vec<_>>();
        let had = self.everywhere.take();
        let is_it = |it: &Everywhere| it.kind == kind && names(&it.sources) == names(&sources);
        let mut it = had.filter(is_it).unwrap_or_else(|| Everywhere {
            kind,
            title,
            sources,
            merged: Merged::default(),
            chosen: None,
            sort: None,
            is_wide: false,
            scroll: UniformListScrollHandle::new(),
            _reads: None,
        });
        if it._reads.is_none() {
            let (kind, contexts) = (it.kind.clone(), names(&it.sources));
            it._reads = Some(cx.spawn(async move |this, cx| {
                loop {
                    for (at, name) in contexts.iter().enumerate() {
                        let reads = this.update(cx, |this, cx| {
                            let clusters = this.clusters.read(cx);
                            let context = clusters.contexts.get(name)?;
                            let scope = begins_in(clusters, context);
                            Some(reads(clusters.ways()?, context, &kind, &scope))
                        });
                        let Ok(reads) = reads else { return };
                        let came = match reads {
                            Some(reads) => cx.background_executor().spawn(reads).await,
                            None => Err(Not::Reached("the context is gone".into())),
                        };
                        let is_there = this.update(cx, |this, cx| {
                            if let Some(it) = &mut this.everywhere {
                                it.sources[at].came = Some(came);
                            }
                            this.merge_pinned(cx);
                        });
                        if is_there.is_err() {
                            return;
                        }
                    }
                    cx.background_executor().timer(APART).await;
                }
            }));
        }
        self.everywhere = Some(it);
        cx.notify();
    }

    pub fn rest_all_pinned(&mut self) {
        if let Some(it) = &mut self.everywhere {
            it._reads = None;
        }
    }

    pub fn merge_pinned(&mut self, cx: &mut Cx<Self>) {
        let filter = self.filters.read(cx).text().to_owned();
        let Some(it) = &mut self.everywhere else { return };
        let read = |it: &'_ Source| it.came.as_ref().is_some_and(Result::is_ok);
        let sources = it.sources.iter().map(|it| {
            let first = it.came.as_ref().filter(|_| read(it)).and_then(|it| it.as_ref().ok());
            (&*it.title, first)
        });
        let sources: Vec<_> = sources.collect();
        let shows = Merges { filter: &filter, sort: it.sort, is_wide: it.is_wide };
        it.merged = Merged::of(&sources, shows, wall());
        cx.notify();
    }

    /// The keys that go through it.
    pub fn pinned_key(&mut self, key: &str, cx: &mut Cx<Self>) -> bool {
        if self.shows != Shows::Pinned || self.opened_detail().is_some() {
            return false;
        }
        let Some(it) = &mut self.everywhere else { return false };
        let (at, last) = (it.at(), it.merged.lines.len().checked_sub(1));
        let to = match (key, last) {
            ("escape", _) => {
                self.show_all_pinned(cx);
                return true;
            }
            ("enter", _) => {
                match at {
                    Some(at) => self.open_pinned(at, cx),
                    None => self.say("Nothing is selected.", cx),
                }
                return true;
            }
            ("down" | "j", Some(last)) => at.map_or(0, |at| (at + 1).min(last)),
            ("up", Some(last)) => at.map_or(last, |at| at.saturating_sub(1)),
            ("home", Some(_)) => 0,
            ("end", Some(last)) => last,
            _ => return false,
        };
        it.choose(to);
        cx.notify();
        true
    }

    /// What a sign means here; the page has the rest of them.
    pub fn pinned_press(&mut self, sign: &str, cx: &mut Cx<Self>) -> bool {
        if self.shows != Shows::Pinned || matches!(sign, ":" | "c" | "/" | "?" | "P") {
            return false;
        }
        match (sign, &mut self.everywhere) {
            ("w", Some(it)) => {
                (it.is_wide, it.sort) = (!it.is_wide, None);
                self.merge_pinned(cx);
            }
            _ => self.say(NOTHING_HERE, cx),
        }
        true
    }

    /// Its own context's page, with the row's detail.
    fn open_pinned(&mut self, at: usize, cx: &mut Cx<Self>) {
        let Some(it) = &self.everywhere else { return };
        let Some(line) = it.merged.lines.get(at) else { return };
        let context = it.sources[line.source].context.clone();
        let namespace = line.id.as_ref().namespace.unwrap_or_default().to_owned();
        let to = To::Row(self.kind.clone(), line.id.clone());
        self.go_to(Going { context, namespace, to }, cx);
    }

    pub fn pinned_header(&self, cx: &mut Cx<Self>) -> Option<Div> {
        let (theme, it) = (&self.theme, self.everywhere.as_ref()?);
        let title = div().flex_none().text_size(px(20.0)).font_weight(FontWeight::SEMIBOLD);
        let small = div().min_w_0().truncate().text_size(px(12.0)).text_color(theme.text3);
        let count = it.merged.lines.len();
        let small = small.child(format!("{count} in the pinned contexts · read-only"));
        let left = div().min_w_0().flex().items_center().gap(px(10.0));
        let left = left.child(title.child(it.title.clone())).child(small);
        let back = push("One Context", false, theme)
            .tooltip(tip("The list of the context that shows  P", theme))
            .on_click(cx.listener(|this, _, window, cx| {
                this.show_all_pinned(cx);
                window.focus(&this.focus, cx);
            }));
        let wide = chip("wide", "Wide", theme)
            .when(it.is_wide, |it| it.bg(theme.row_selected).text_color(theme.text))
            .tooltip(tip("Columns of kubectl get -o wide  w", theme))
            .on_click(cx.listener(|this, _, _, cx| {
                this.pinned_press("w", cx);
            }));
        let filter = filter_box(&self.filters, Icon::SEARCH, theme).w(px(240.0));
        let controls =
            [back.into_any_element(), wide.into_any_element(), filter.into_any_element()];
        Some(head(left, controls, self.help_chip(cx)))
    }

    pub fn all_pinned_drawn(&self, cx: &mut Cx<Self>) -> AnyElement {
        let theme = &self.theme;
        let Some(it) = &self.everywhere else { return self.nothing(cx) };
        let sources = it.sources.iter().map(|it| {
            let ink = match &it.came {
                _ if it.is_production => color(status::FAILED),
                Some(Err(_)) => theme.orange_text,
                _ => theme.text3,
            };
            div().max_w(px(420.0)).truncate().text_color(ink).child(it.said())
        });
        let line = div().flex_none().flex().flex_wrap().gap(px(12.0)).px(px(16.0)).pb(px(6.0));
        let all = div().size_full().flex().flex_col();
        let all = all.child(line.text_size(px(11.0)).children(sources));
        if it.merged.lines.is_empty() {
            let is_waiting = it.sources.iter().any(|it| it.came.is_none());
            let words = match is_waiting {
                true => "Reading the pinned contexts…",
                false if self.filters.read(cx).text().is_empty() => "None in the pinned contexts.",
                false => "Nothing matches the filter.",
            };
            return all.child(alone(words, theme)).into_any_element();
        }
        let heads = it.merged.columns.iter().enumerate().map(|(at, name)| {
            let sign = match it.sort {
                Some((by, is_down)) if by == at => {
                    if is_down {
                        " ↓"
                    } else {
                        " ↑"
                    }
                }
                _ => "",
            };
            self.pinned_cell(at)
                .id(("pinned column", at))
                .role(Role::ColumnHeader)
                .child(format!("{name}{sign}"))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(it) = &mut this.everywhere {
                        it.sort = match it.sort {
                            Some((by, false)) if by == at => Some((at, true)),
                            Some((by, true)) if by == at => None,
                            _ => Some((at, false)),
                        };
                    }
                    this.merge_pinned(cx);
                }))
        });
        let heads = div().flex().flex_none().items_center().gap(px(10.0)).children(heads);
        let heads = heads.px(px(16.0)).h(px(28.0)).border_b_1().border_color(theme.border);
        let heads = heads.text_size(px(11.0)).text_color(theme.text2);
        let draw = |this: &mut Self, range: Range<usize>, _: &mut Window, cx: &mut Cx<Self>| {
            range.filter_map(|at| this.pinned_row(at, cx)).collect::<Vec<_>>()
        };
        let rows = uniform_list("pinned rows", it.merged.lines.len(), cx.processor(draw));
        let rows = rows.track_scroll(&it.scroll).flex_1().min_h_0();
        all.child(heads).child(rows).into_any_element()
    }

    /// Of the column at a place: the name has what the others leave.
    fn pinned_cell(&self, at: usize) -> Div {
        let is_namespaced = self.everywhere.as_ref().is_some_and(|it| it.kind.namespaced);
        let name = if is_namespaced { 2 } else { 1 };
        let cell = div().truncate();
        match at {
            0 => cell.flex_none().w(px(WIDE[0])),
            _ if at == name => cell.flex_1().min_w(px(120.0)),
            1 => cell.flex_none().w(px(WIDE[1])),
            _ => cell.flex_none().w(px(WIDE[2])),
        }
    }

    fn pinned_row(&self, at: usize, cx: &mut Cx<Self>) -> Option<Stateful<Div>> {
        let (theme, it) = (&self.theme, self.everywhere.as_ref()?);
        let line = it.merged.lines.get(at)?;
        let is_production = it.sources[line.source].is_production;
        let (is_chosen, hovered) = (it.at() == Some(at), theme.row_hovered);
        let cells = line.cells.iter().enumerate().map(|(column, text)| {
            let ink = match line.tone {
                _ if column == 0 && is_production => color(status::FAILED),
                Some(tone) if it.merged.status == Some(column) => match tone {
                    Tone::Failed => color(status::FAILED),
                    Tone::Waiting => theme.orange_text,
                    Tone::Good => color(status::DONE),
                    Tone::Done => theme.text3,
                },
                _ if text == line.id.as_ref().name => theme.text,
                _ => theme.text2,
            };
            self.pinned_cell(column).text_color(ink).child(text.clone())
        });
        let row = div().flex().items_center().gap(px(10.0)).w_full().h(px(ROW)).px(px(16.0));
        let row = row
            .id(("pinned row", at))
            .role(Role::Row)
            .aria_label(format!("{} {}", line.cells[0], line.id.as_ref()))
            .aria_selected(is_chosen)
            .hover(move |it| it.bg(hovered))
            .when(is_chosen, |it| it.bg(theme.row_selected))
            .children(cells)
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                if let Some(it) = &mut this.everywhere {
                    it.choose(at);
                }
                if event.click_count() > 1 {
                    this.open_pinned(at, cx);
                }
                cx.notify();
            }));
        Some(row)
    }
}
