//! The Overview: the cluster, or the namespaces that were picked, at a glance.
//!
//! - **It follows its lists only while it shows**, as any other list of the page does, and
//!   they share the watches that one list may have ([`most`]).
//! - **It says what it couldn't read.** A person who may not list nodes sees the rest, and
//!   why the nodes aren't there.
//! - Its charts are read by the same hand as an object's ([`Numbers`]), and it is somebody
//!   of its own there: an object's charts beside it want something else.

mod checks;
mod pinned;
mod view;

pub use self::pinned::Cards;
pub use self::view::strip_said;

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui::{Context as Cx, Entity, ScrollHandle, Subscription, Task, WeakEntity, prelude::*};
use overterm_chart_view::{ChartView, Pointer};
use overterm_kube::settings::{ContextSettings, Metrics};
use overterm_kube::{Client, Kept, seed};
use overterm_kube_charts::Panel;
use overterm_kube_charts::overview::{self as charts, Nodes};
use overterm_kube_metrics::asked::{Measured, Shown as Sampled};
use overterm_kube_metrics::polls::Sample;
use overterm_kube_prometheus::reads::{Reading, Shown as Asked, What, When};
use overterm_kube_prometheus::span::Range;
use overterm_kube_rows::discovery::Discovery;
use overterm_kube_rows::follow::{Follow, News};
use overterm_kube_rows::kind::Kind;
use overterm_kube_rows::list::List;
use overterm_kube_rows::overview::{Overview, Part, most, parts};
use overterm_kube_rows::rows::{Limits, Rows};
use overterm_kube_rows::scope::Scope;
use overterm_kube_rows::wire::Occasion;
use overterm_window::ChromeTheme;

use crate::clusters::wall;
use crate::detail::metrics::span::{Has, Source};
use crate::detail::metrics::zone;
use crate::numbers::{Numbers, Stands, Wanted};
use crate::page::Page;

/// It is made of thousands of rows at most this often.
const APART: Duration = Duration::from_millis(250);
/// What is an hour old goes, though nothing new came.
const AGES: i64 = 30_000;

/// A list that it is made from.
struct Followed {
    part: Part,
    kind: Kind,
    follow: Kept<Follow>,
    _runs: Task<()>,
}

/// What the charts are drawn from now.
#[derive(Clone, Copy, Debug)]
struct Stand {
    has: Has,
    range: Range,
    source: Source,
}

/// What the cluster uses.
#[derive(Default)]
struct Usage {
    /// CPU and memory as metrics-server has them, or nothing yet.
    now: Option<[Panel; 2]>,
    /// Why there is nothing, or nothing newer.
    note: Option<String>,
    panels: Vec<Panel>,
    nodes: Nodes,
    /// Whether the panels are Prometheus'.
    is_read: bool,
    trouble: Option<String>,
}

pub struct Glance {
    page: WeakEntity<Page>,
    theme: ChromeTheme,
    client: Rc<Client>,
    settings: ContextSettings,
    numbers: Entity<Numbers>,
    pub scope: Scope,
    discovery: Option<Discovery>,
    lists: Vec<Followed>,
    pub overview: Overview,
    /// What wasn't read, and why.
    pub unread: Vec<(String, String)>,
    /// Whether each list was read, or won't be.
    pub is_whole: bool,
    made: i64,
    range: Option<Range>,
    usage: Usage,
    checks: checks::Checks,
    /// How the other contexts do that are pinned.
    pub pinned: Cards,
    pointer: Entity<Pointer>,
    drawn: HashMap<String, Entity<ChartView>>,
    /// How far down it was scrolled.
    pub scroll: ScrollHandle,
    is_shown: bool,
    tells: mpsc::UnboundedSender<()>,
    _told: Task<()>,
    _hears: Subscription,
}

impl Glance {
    pub fn new(
        page: WeakEntity<Page>,
        client: Rc<Client>,
        settings: ContextSettings,
        numbers: Entity<Numbers>,
        scope: Scope,
        theme: ChromeTheme,
        cx: &mut Cx<Self>,
    ) -> Self {
        let (tells, mut told) = mpsc::unbounded::<()>();
        let _told = cx.spawn(async move |this, cx| {
            while told.next().await.is_some() {
                while told.try_recv().is_ok() {}
                if this.update(cx, |this, cx| this.heard(cx)).is_err() {
                    return;
                }
                cx.background_executor().timer(APART).await;
            }
        });
        let own = cx.entity_id();
        cx.on_release(move |this, cx| {
            this.numbers.update(cx, |it, _| it.show(own, Wanted::default()));
        })
        .detach();
        let _hears = cx.observe(&numbers, |this, _, cx| this.numbers_heard(cx));
        Self {
            page,
            theme,
            client,
            settings,
            numbers,
            scope,
            discovery: None,
            lists: Vec::new(),
            overview: Overview::default(),
            unread: Vec::new(),
            is_whole: false,
            made: 0,
            range: None,
            usage: Usage::default(),
            checks: checks::Checks::default(),
            pinned: Cards::default(),
            pointer: cx.new(|_| Pointer::default()),
            drawn: HashMap::new(),
            scroll: ScrollHandle::new(),
            is_shown: false,
            tells,
            _told,
            _hears,
        }
    }

    /// What the cluster serves, as it is known now.
    pub fn discovered(&mut self, discovery: Option<&Discovery>, cx: &mut Cx<Self>) {
        if self.discovery.as_ref() == discovery && !self.lists.is_empty() {
            return;
        }
        self.discovery = discovery.cloned();
        // What it serves is asked before anything of it is followed.
        let wanted = discovery.map(|it| parts(Some(it))).unwrap_or_default();
        let most = most(&wanted);
        let mut had = std::mem::take(&mut self.lists);
        for (part, kind) in wanted {
            let same = had.iter().position(|it| (it.part, &it.kind) == (part, &kind));
            let list = match same {
                Some(at) => had.swap_remove(at),
                None => self.follow(part, kind, most, cx),
            };
            self.lists.push(list);
        }
        self.check(checks::When::Anew, cx);
        self.make(cx);
    }

    fn follow(&self, part: Part, kind: Kind, most: usize, cx: &mut Cx<Self>) -> Followed {
        let list = List::by(kind.clone(), self.scope.clone(), Limits::default(), most);
        let follow = Follow::new(list, seed()).of(&part.selectors()).with(part.carried());
        let tells = self.tells.clone();
        let (follow, runs) = self.client.follow(follow, move || drop(tells.unbounded_send(())));
        let is_shown = self.is_shown;
        follow.with(|it, now| it.look(is_shown, now));
        Followed { part, kind, follow, _runs: cx.background_executor().spawn(runs) }
    }

    pub fn look(&mut self, is_shown: bool, cx: &mut Cx<Self>) {
        if self.is_shown == is_shown {
            return;
        }
        self.is_shown = is_shown;
        for list in &self.lists {
            list.follow.with(|it, now| it.look(is_shown, now));
        }
        self.show_numbers(cx);
        self.check(checks::When::Missing, cx);
        self.look_at_pinned(is_shown, cx);
        if is_shown {
            self.make(cx);
            self.draw(cx);
        }
    }

    pub fn apply(&mut self, theme: &ChromeTheme, cx: &mut Cx<Self>) {
        self.theme = *theme;
        for view in self.drawn.values() {
            view.update(cx, |view, cx| view.apply(theme, cx));
        }
        cx.notify();
    }

    pub fn try_again(&mut self, cx: &mut Cx<Self>) {
        for list in &self.lists {
            list.follow.with(|it, _| it.retry(Occasion::Press));
        }
        self.check(checks::When::Anew, cx);
        self.numbers.update(cx, |it, cx| it.retry(cx));
        self.look_at_pinned(self.is_shown, cx);
    }

    /// Each second.
    pub fn ages(&mut self, cx: &mut Cx<Self>) {
        if self.is_shown && wall() - self.made >= AGES {
            self.make(cx);
        }
    }

    fn heard(&mut self, cx: &mut Cx<Self>) {
        let mut is_new = self.checks.heard();
        for list in &self.lists {
            is_new |= list.follow.read(Follow::news) != News::Nothing;
        }
        if is_new && self.is_shown {
            self.make(cx);
        }
    }

    /// Makes it anew of the rows that are there.
    fn make(&mut self, cx: &mut Cx<Self>) {
        self.made = wall();
        self.overview = with_rows(&self.lists, Vec::new(), &|read| Overview::of(read, wall()));
        let (mut unread, mut is_whole) = (Vec::new(), !self.lists.is_empty());
        for list in &self.lists {
            list.follow.read(|follow| {
                let of = follow.list();
                let title = list.part.title();
                let mut is_said = false;
                for (namespace, why) in of.refused() {
                    let place = namespace.map(|it| format!(" in {it}")).unwrap_or_default();
                    unread.push((format!("{title}{place}"), why.message.clone()));
                    is_said = true;
                }
                if let Some(why) = follow.stopped().filter(|_| !is_said) {
                    unread.push((title, why.message.clone()));
                    is_said = true;
                }
                is_whole &= of.rows().is_some() || is_said;
            });
        }
        unread.sort_unstable();
        (self.unread, self.is_whole) = (unread, is_whole);
        cx.notify();
    }

    // What it uses.

    fn stand(&self, cx: &gpui::App) -> Stand {
        let numbers = self.numbers.read(cx);
        let samples = numbers.measured() == Measured::Yes;
        let has = Has { samples, prometheus: numbers.stands() == Stands::There };
        let range = has.range(self.range);
        Stand { has, range, source: has.source(range, None) }
    }

    fn asked(&self, when: When) -> [Asked; 3] {
        let named = self.scope.names().map(ToOwned::to_owned).collect();
        [What::Cluster, What::Namespaces(named), What::Nodes].map(|what| Asked { what, when })
    }

    fn show_numbers(&mut self, cx: &mut Cx<Self>) {
        let own = cx.entity_id();
        let is_off = self.settings.metrics == Some(Metrics::Nothing);
        if !self.is_shown || is_off {
            self.numbers.update(cx, |it, _| it.show(own, Wanted::default()));
            return;
        }
        let (settings, client) = (&self.settings, &self.client);
        self.numbers.update(cx, |it, cx| it.look_for(settings, client, cx));
        let stand = self.stand(cx);
        let samples = if stand.has.samples { vec![Sampled::Nodes] } else { Vec::new() };
        let reads = stand.source.when().map(|when| self.asked(when).into()).unwrap_or_default();
        self.numbers.update(cx, |it, _| it.show(own, Wanted { samples, reads }));
    }

    fn numbers_heard(&mut self, cx: &mut Cx<Self>) {
        if !self.is_shown {
            return;
        }
        let client = &self.client;
        self.numbers.update(cx, |it, cx| it.found(client, cx));
        self.show_numbers(cx);
        self.draw(cx);
    }

    pub fn pick_range(&mut self, range: Range, cx: &mut Cx<Self>) {
        self.range = Some(range);
        self.show_numbers(cx);
        self.draw(cx);
    }

    /// Makes the charts of what was read so far.
    fn draw(&mut self, cx: &mut Cx<Self>) {
        let stand = self.stand(cx);
        let numbers = self.numbers.read(cx);
        let mut usage = Usage::default();
        let mut rooms = HashMap::new();
        if self.settings.metrics == Some(Metrics::Nothing) {
            let off = "Metrics are off for this context (its metrics setting is none).";
            usage.note = Some(off.into());
        } else if stand.has.samples {
            let polls = numbers.polls();
            let now = polls.now();
            polls.read(|polls| {
                let mut is_sampled = false;
                for reading in polls.readings(&Sampled::Nodes) {
                    match &reading.sample {
                        Some(Sample::Rooms(all)) => rooms.clone_from(all),
                        Some(_) => is_sampled = true,
                        None => {}
                    }
                    let problem = reading.problem.as_ref();
                    let problem = problem.map(|it| format!("Usage couldn't be read: {it}"));
                    let why = reading.refusal.clone().or(problem);
                    usage.note = usage.note.take().or(why);
                }
                let stopped = polls.stopped().map(ToOwned::to_owned);
                usage.note = stopped.or(usage.note.take());
                if is_sampled {
                    let panels = charts::cluster_sampled(polls.ring(), &rooms, now);
                    usage.panels = panels.to_vec();
                    usage.now = Some(panels);
                    usage.nodes = charts::nodes_sampled(polls.ring(), &rooms);
                }
            });
        } else {
            usage.note = numbers.measured().why().map(ToOwned::to_owned);
        }
        if let Some((when, reads)) = stand.source.when().zip(numbers.reads()) {
            let asked = self.asked(when);
            reads.read(|reads| {
                let from = reads.profile().and_then(|it| it.kept_from);
                let [cluster, namespaces, nodes] = asked.each_ref().map(|it| reads.reading(it));
                let is_read = |it: &&Reading| it.span.is_some();
                if let Some(cluster) = cluster.filter(is_read) {
                    usage.is_read = true;
                    usage.panels = charts::cluster(cluster, from, zone()).to_vec();
                }
                let by_name = namespaces.filter(is_read);
                usage.panels.extend(by_name.and_then(|it| charts::namespaces(it, from, zone())));
                if let Some(nodes) = nodes.filter(is_read) {
                    usage.nodes = charts::nodes(nodes, &rooms);
                }
                let problem = |it: &Reading| it.problem.clone();
                let problem = [cluster, namespaces, nodes].into_iter().flatten().find_map(problem);
                let problem = problem.map(|it| format!("Prometheus couldn't be read: {it}"));
                usage.trouble = reads.why_not().map(ToOwned::to_owned).or(problem);
            });
        } else if let Stands::Not(why) = numbers.stands() {
            usage.trouble = Some(why);
        }
        self.usage = usage;
        self.hang(cx);
        cx.notify();
    }

    fn hang(&mut self, cx: &mut Cx<Self>) {
        let panels = &self.usage.panels;
        self.drawn.retain(|id, _| panels.iter().any(|it| it.id == *id));
        for panel in panels {
            let chart = Arc::new(panel.chart.clone());
            if let Some(view) = self.drawn.get(&panel.id) {
                view.update(cx, |view, cx| view.set_chart(chart, cx));
                continue;
            }
            let (pointer, theme) = (self.pointer.clone(), self.theme);
            let view = cx.new(|cx| ChartView::new(chart, pointer, zone(), &theme, cx));
            self.drawn.insert(panel.id.clone(), view);
        }
    }

    /// What Prometheus is asked for a chart, a query a line.
    pub(crate) fn panel_shown(&self, id: &str) -> Option<&Panel> {
        self.usage.panels.iter().find(|it| it.id == id)
    }

    fn promql_of(&self, panel: &str, cx: &gpui::App) -> Option<String> {
        let when = self.stand(cx).source.when().filter(|_| self.usage.is_read)?;
        let [cluster, namespaces, _] = self.asked(when);
        let (asked, query) = match panel {
            "cluster/cpu" => (cluster, "cpu"),
            "cluster/memory" => (cluster, "memory"),
            _ => (namespaces, "cpu"),
        };
        self.numbers.read(cx).reads()?.read(|reads| {
            let queries = &reads.reading(&asked)?.plan.queries;
            Some(queries.iter().find(|it| it.id == query)?.text.clone())
        })
    }

    #[cfg(test)]
    pub fn panels(&self) -> Vec<String> {
        self.usage.panels.iter().map(|it| it.id.clone()).collect()
    }

    #[cfg(test)]
    pub fn checked(&self) -> Option<&overterm_kube_detail::health::report::Report> {
        self.checks.report.as_ref()
    }

    #[cfg(test)]
    pub fn hot(&self) -> Vec<String> {
        self.usage.nodes.nodes.iter().map(|it| it.name.clone()).collect()
    }

    #[cfg(test)]
    pub fn note(&self) -> Option<&str> {
        self.usage.note.as_deref()
    }
}

type ReadPart<'a> = (Part, &'a Rows);

/// All rows that were read, held together for as long as `make` looks at them.
fn with_rows<R>(lists: &[Followed], read: Vec<ReadPart>, make: &dyn Fn(Vec<ReadPart>) -> R) -> R {
    let Some((first, rest)) = lists.split_first() else { return make(read) };
    first.follow.read(|follow| {
        let mut read = read.clone();
        read.extend(follow.list().rows().map(|rows| (first.part, rows)));
        with_rows(rest, read, make)
    })
}
