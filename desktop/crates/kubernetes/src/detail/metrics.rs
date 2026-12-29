//! The Metrics tab: what an object uses, against what it asked for and may use, with what
//! changed marked on it.
//!
//! - **Read while somebody looks.** Hidden, another tab, or nobody at the computer for a
//!   quarter of an hour: nothing is asked. A group further down is asked for once it is on
//!   the screen.
//! - **Drawn from what is there.** What to draw is made anew when something came, not at
//!   each frame; the drawn charts stay, so a line that was hidden stays hidden.
//! - What its containers should ask for is asked once, on a press: [`sizing`].
//! - What a chart is of, and where from: [`span`].

mod doing;
mod facts;
mod sizing;
pub mod span;
pub mod view;
mod writing;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use futures::FutureExt as _;
use gpui::{Context as Cx, Entity, Pixels, Point, Subscription, Task, prelude::*};
use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use overterm_chart::{Window as Time, Zone};
use overterm_chart_view::{ChartEvent, ChartView, Pointer};
use overterm_field::{Field, FieldEvent};
use overterm_kube::settings::Metrics;
use overterm_kube_charts::marks::{Marks, killed, restarts};
use overterm_kube_charts::page::{self, Group, Later, Page as Sheet, View};
use overterm_kube_charts::{Numbers as Read, Samples};
use overterm_kube_detail::tab::Tab;
use overterm_kube_metrics::asked::{Measured, Shown as Sampled};
use overterm_kube_metrics::objects::{Quota, quota};
use overterm_kube_metrics::restarts::{MOST, PODS, Pods, Restarts};
use overterm_kube_metrics::ring::PodKey;
use overterm_kube_prometheus::profile::Profile;
use overterm_kube_prometheus::reads::{Reading, Shown as Asked};
use overterm_kube_prometheus::span::Range;
use overterm_kube_rows::ask::Ask;
use overterm_kube_rows::status::Status;

use crate::clusters::wall;
use crate::numbers::{Stands, Wanted};
use crate::page::Page;
use facts::{Facts, Known, asked, asked_later, happened, revisions, saved_of, scaler_of};
use span::{Has, Source, Step, Stretch, step};

/// Nobody touched the window for this long: whoever isn't there needs no numbers.
const QUIET: Duration = Duration::from_secs(15 * 60);
/// How long a node's largest pods are sampled for.
const SAMPLING: Duration = Duration::from_secs(15 * 60);
/// Between two looks at how a workload's pods ended.
const PODS_AGAIN: Duration = Duration::from_secs(60);
const JSON: &str = "application/json";

pub const NO_EXPANDING: &str = "A chart by itself, beside the page, isn't in this version yet.";
pub const NO_ASKING: &str = "Asking an agent about a chart isn't in this version yet.";

/// How far ahead of UTC the clock on the wall is.
pub fn zone() -> Zone {
    Zone(|at| {
        let at = Timestamp::from_millisecond(at).unwrap_or_default();
        TimeZone::system().to_offset(at).seconds()
    })
}

/// What is asked for once, as the tab opens.
#[derive(Debug, Default)]
struct Found {
    is_over: bool,
    scaler: Option<PodKey>,
    quota: Option<Quota>,
}

/// Two dates that are being written.
struct Dates {
    from: Entity<Field>,
    to: Entity<Field>,
    why: Option<String>,
    _hears: [Subscription; 2],
}

struct Held {
    view: Entity<ChartView>,
    _hears: Subscription,
}

/// The charts of the object that shows.
pub struct Charts {
    pointer: Entity<Pointer>,
    views: HashMap<String, Held>,
    /// And of which of its versions.
    facts: Option<(u32, Option<Facts>)>,
    found: Option<Found>,
    restarts: Restarts,
    /// Why its pods weren't read.
    unread: Option<String>,
    marks: Marks,
    /// As it was read last, whole: a part of it stands until that part was read.
    whole: Sheet,
    pub sheet: Sheet,
    /// Those further down, once they were read.
    later: Vec<(Later, Option<Group>)>,
    on_screen: Vec<Later>,
    pub stretches: Vec<Stretch>,
    container: Option<String>,
    /// How many pods a workload has now.
    pods: usize,
    /// A node's largest pods are sampled until then.
    samples_until: Option<Duration>,
    dates: Option<Dates>,
    sizing: Option<sizing::Sizing>,
    _finds: Option<Task<()>>,
    _reads: Option<(String, Task<()>)>,
}

impl Charts {
    /// Those that are typed in now.
    pub fn fields(&self) -> impl Iterator<Item = &Entity<Field>> {
        self.dates.iter().flat_map(|it| [&it.from, &it.to])
    }
}

impl Charts {
    fn new(cx: &mut Cx<Page>) -> Self {
        Self {
            pointer: cx.new(|_| Pointer::default()),
            views: HashMap::new(),
            facts: None,
            found: None,
            restarts: Restarts::default(),
            unread: None,
            marks: Marks::default(),
            whole: Sheet::default(),
            sheet: Sheet::default(),
            later: Vec::new(),
            on_screen: Vec::new(),
            stretches: Vec::new(),
            container: None,
            pods: 0,
            samples_until: None,
            dates: None,
            sizing: None,
            _finds: None,
            _reads: None,
        }
    }

    fn facts(&self) -> Option<&Facts> {
        self.facts.as_ref()?.1.as_ref()
    }
}

/// Kept from one object to the next.
#[derive(Debug, Default)]
pub struct ChartLook {
    /// Picked by the person.
    pub range: Option<Range>,
    pub view: Option<View>,
    /// Nobody was there for a while.
    pub is_paused: bool,
}

/// What the tab is drawn from now.
#[derive(Clone, Copy, Debug)]
struct Stand {
    has: Has,
    range: Range,
    source: Source,
}

fn has_lines(sheet: &Sheet) -> bool {
    sheet.panels().any(|panel| panel.chart.legend().any(|it| !it.runs.is_empty()))
}

impl Page {
    fn is_charting(&self) -> bool {
        self.is_shown
            && self.tab == Tab::Metrics
            && self.opened_detail().is_some()
            && !self.wants_no_numbers()
    }

    pub(super) fn wants_no_numbers(&self) -> bool {
        let set = self.looks.as_ref().map(|it| it.context.settings.metrics);
        set == Some(Some(Metrics::Nothing))
    }

    fn charts(&self) -> Option<&Charts> {
        self.opened_detail()?.charts.as_ref()
    }

    fn charts_mut(&mut self) -> Option<&mut Charts> {
        self.opened_detail_mut()?.charts.as_mut()
    }

    /// What there is for the charts, and which of it they show.
    fn stand_of_charts(&self, cx: &gpui::App) -> Option<Stand> {
        let looks = self.looks.as_ref()?;
        let numbers = looks.numbers.read(cx);
        let charts = self.charts()?;
        let is_scaler = matches!(charts.facts(), Some(Facts::Scaler { .. }));
        // What an autoscaler says of itself needs no metrics-server.
        let samples = is_scaler || numbers.measured() == Measured::Yes;
        let has = Has { samples, prometheus: numbers.stands() == Stands::There };
        let range = has.range(self.charting.range);
        let source = has.source(range, charts.stretches.last());
        Some(Stand { has, range, source })
    }

    /// Everything of the tab, from what shows now: what is asked for, and what is drawn of
    /// what came.
    pub fn chart_again(&mut self, cx: &mut Cx<Self>) {
        if !self.is_charting() || self.charting.is_paused {
            if let Some(charts) = self.charts_mut() {
                (charts._reads, charts.on_screen) = (None, Vec::new());
                charts.leave_sizing();
            }
            // The cluster as a whole says itself what it wants.
            let samples = self.pod_measured().map(Sampled::Pod).into_iter().collect();
            let reads = self.volume_wanted();
            self.show_numbers(Wanted { samples, reads }, cx);
            return self.draw_volume(cx);
        }
        let Some(looks) = self.looks.as_mut() else { return };
        looks.numbers.update(cx, |it, cx| {
            it.look_for(&looks.context.settings, &looks.client, cx);
        });
        let Some(opened) = &mut looks.opened else { return };
        let charts = opened.charts.get_or_insert_with(|| Charts::new(cx));
        let had = charts.facts.as_ref().map(|it| it.0);
        let (place, is_pod) = (&opened.place, opened.place.is_pod());
        let read = opened.kept.read(|it| {
            let of = it.news.object;
            let object = it.object().filter(|_| had != Some(of))?;
            let pod = is_pod.then(|| Pods::read(&serde_json::to_vec(object.json()).ok()?).ok());
            Some((of, Facts::of(place, object), pod.flatten()))
        });
        if let Some((of, facts, pod)) = read {
            charts.facts = Some((of, facts));
            if let Some(pod) = pod {
                charts.restarts.take(pod, wall());
            }
        }
        self.find_beside(cx);
        self.read_pods(cx);
        self.show_charts(cx);
        self.draw_charts(cx);
    }

    /// What stands beside the object: who scales a workload, what a namespace may use.
    fn find_beside(&mut self, cx: &mut Cx<Self>) {
        let Some(looks) = &mut self.looks else { return };
        let Some(discovery) = &looks.discovery else { return };
        let Some(opened) = &mut looks.opened else { return };
        let Some(charts) = &mut opened.charts else { return };
        if charts.found.is_some() || charts._finds.is_some() {
            return;
        }
        let Some(facts) = charts.facts() else { return };
        let list = |name: &str, namespace: &str| {
            let kind = discovery.find(name)?.kind.path(Some(namespace));
            Some(Ask { path: format!("{kind}?limit={PODS}"), accept: JSON })
        };
        let ask = match facts {
            Facts::Workload { key, .. } => list("horizontalpodautoscalers", &key.namespace),
            Facts::Namespace(name) => list("resourcequotas", name),
            _ => None,
        };
        let Some(ask) = ask else {
            charts.found = Some(Found { is_over: true, ..Found::default() });
            return;
        };
        let (facts, place) = (facts.clone(), opened.place.clone());
        let asked = looks.client.get_at_most(MOST, ask);
        let read = cx.background_executor().spawn(async move {
            let mut found = Found { is_over: true, ..Found::default() };
            // One that may not be read isn't there, as far as the charts go.
            let Ok(answer) = asked.await else { return found };
            if answer.code == 200 {
                match &facts {
                    Facts::Workload { key, .. } => found.scaler = scaler_of(&answer.body, key),
                    _ => found.quota = quota(&answer.body).ok(),
                }
            }
            found
        });
        charts._finds = Some(cx.spawn(async move |this, cx| {
            let found = read.await;
            let _ = this.update(cx, |this, cx| {
                let Some(opened) = this.opened_detail_mut().filter(|it| it.place == place) else {
                    return;
                };
                if let Some(charts) = &mut opened.charts {
                    charts.found = Some(found);
                    this.chart_again(cx);
                }
            });
        }));
    }

    /// How the containers of a workload's pods ended is in the pods alone: they are read
    /// each minute, for as long as the charts show.
    fn read_pods(&mut self, cx: &mut Cx<Self>) {
        let Some(looks) = &mut self.looks else { return };
        let (client, context) = (&looks.client, looks.context.name.clone());
        let Some(opened) = &mut looks.opened else { return };
        let Some(charts) = &mut opened.charts else { return };
        let Some(path) = charts.facts().and_then(Facts::pods) else { return };
        let is_read = charts._reads.as_ref().is_some_and(|(of, _)| *of == path);
        if is_read || charts.unread.is_some() {
            return;
        }
        let ask = Ask { path: path.clone(), accept: JSON };
        let first = client.get_at_most(MOST, ask.clone());
        let place = opened.place.clone();
        let task = cx.spawn(async move |this, cx| {
            let mut next = Some(first.boxed());
            while let Some(asked) = next.take() {
                let context = context.clone();
                let read = cx.background_executor().spawn(async move {
                    let answer = asked.await.map_err(|it| it.said(&context))?;
                    if answer.code != 200 {
                        let retry = answer.retry_after.as_deref();
                        return Err(Status::of_answer(answer.code, retry, &answer.body).message);
                    }
                    Pods::read(&answer.body).map_err(|_| "the answer is no list of pods".into())
                });
                let read = read.await;
                let is_over = this.update(cx, |this, cx| {
                    let opened = this.opened_detail_mut().filter(|it| it.place == place);
                    let Some(charts) = opened.and_then(|it| it.charts.as_mut()) else {
                        return true;
                    };
                    let is_over = read.is_err();
                    match read {
                        Ok(pods) => charts.restarts.take(pods, wall()),
                        // It isn't asked again and again for what it won't give.
                        Err(why) => charts.unread = Some(why),
                    }
                    this.draw_charts(cx);
                    is_over
                });
                if !matches!(is_over, Ok(false)) {
                    return;
                }
                cx.background_executor().timer(PODS_AGAIN).await;
                let ask = ask.clone();
                next = this
                    .update(cx, |this, _| {
                        let looks = this.looks.as_ref()?;
                        Some(looks.client.get_at_most(MOST, ask).boxed())
                    })
                    .ok()
                    .flatten();
            }
        });
        charts._reads = Some((path, task));
    }

    /// Says what is on the screen to those who read it.
    fn show_charts(&mut self, cx: &mut Cx<Self>) {
        let Some(stand) = self.stand_of_charts(cx) else { return };
        let Some(looks) = &mut self.looks else { return };
        let Some(charts) = looks.opened.as_mut().and_then(|it| it.charts.as_mut()) else { return };
        let Some((_, Some(facts))) = &charts.facts else { return };
        let mut wanted = Wanted::default();
        let scaler = charts.found.as_ref().and_then(|it| it.scaler.clone());
        if stand.source.back().is_some() {
            wanted.samples.push(facts.sampled());
        } else if let Facts::Scaler { key, .. } = facts {
            wanted.samples.push(Sampled::Scaler(key.clone()));
        }
        wanted.samples.extend(scaler.clone().map(Sampled::Scaler));
        let numbers = looks.numbers.read(cx);
        let now = numbers.polls().now().since;
        charts.samples_until = charts.samples_until.filter(|until| *until > now);
        let is_sampling = charts.samples_until.is_some();
        if let (true, Facts::Node { name, .. }) = (is_sampling, facts) {
            wanted.samples.push(Sampled::Largest(name.as_str().into()));
        }
        let subject = facts.subject(scaler.as_ref());
        let saved: Vec<_> =
            looks.context.settings.charts.iter().map(|it| it.query.clone()).collect();
        // Who scales it is in the question.
        let is_found = charts.found.as_ref().is_some_and(|it| it.is_over);
        let when = stand.source.when().filter(|_| is_found);
        let profile = numbers.reads().and_then(|it| it.read(|it| it.profile().cloned()));
        let mut later = when
            .map(|_| page::later(&subject, &profile.unwrap_or_default(), saved.len()))
            .unwrap_or_default();
        if is_sampling && !later.contains(&Later::LargestPods) {
            later.insert(0, Later::LargestPods);
        }
        if let Some(when) = when {
            wanted.reads = asked(&subject, stand.source, when);
            let on_screen = later.iter().filter(|it| charts.on_screen.contains(it));
            // Those that are sampled aren't asked for besides.
            let on_screen = on_screen.filter(|it| !(is_sampling && **it == Later::LargestPods));
            wanted.reads.extend(on_screen.map(|it| asked_later(&subject, *it, when, &saved)));
        }
        wanted.reads.extend(charts.sizing.as_ref().and_then(sizing::Sizing::wanted));
        let mut had = std::mem::take(&mut charts.later);
        charts.later = later
            .into_iter()
            .map(|it| {
                let kept = had.iter_mut().find(|(of, _)| *of == it).and_then(|it| it.1.take());
                (it, kept)
            })
            .collect();
        self.show_numbers(wanted, cx);
    }

    /// Makes the charts of what was read so far.
    fn draw_charts(&mut self, cx: &mut Cx<Self>) {
        let Some(stand) = self.stand_of_charts(cx) else { return };
        let (view, zone) = (self.charting.view, zone());
        let Some(looks) = &mut self.looks else { return };
        let numbers = looks.numbers.read(cx);
        let Some(opened) = looks.opened.as_mut() else { return };
        let Some(charts) = opened.charts.as_mut() else { return };
        let Some((_, Some(facts))) = &charts.facts else { return };
        let (queries, texts) = {
            let set = &looks.context.settings;
            let texts: Vec<_> = set.charts.iter().map(|it| it.query.clone()).collect();
            (saved_of(set), texts)
        };
        let scaler = charts.found.as_ref().and_then(|it| it.scaler.clone());
        let subject = facts.subject(scaler.as_ref());
        let (mut marks, revisions) = opened.kept.read(|it| {
            let named = it.history().map(|it| revisions(&opened.place.name, &it.revisions));
            (happened(it, zone), named.unwrap_or_default())
        });
        let is_pod = matches!(facts, Facts::Pod { .. });
        marks.containers = restarts(&charts.restarts, !is_pod, zone);
        let known = Known { facts, found: charts.found.as_ref(), revisions, view };
        let now = numbers.polls().now();
        let is_sampling = charts.samples_until.is_some();
        let (mut sheet, groups, pods) = numbers.polls().read(|polls| {
            let samples = stand.source.back().map(|back| Samples {
                ring: polls.ring(),
                history: polls.history(),
                back,
                now,
            });
            let mut make = |reads: Option<&overterm_kube_prometheus::reads::Reads>| {
                let when = stand.source.when();
                let profile: Option<&Profile> = reads.and_then(|it| it.profile());
                let reading = |shown: &Asked| -> Option<&Reading> { reads?.reading(shown) };
                let first = when
                    .and_then(|when| asked(&subject, stand.source, when).first().and_then(reading));
                let of = Read { samples, reading: first, profile, zone };
                if let Some(first) = first {
                    let pod = match facts {
                        Facts::Pod { key, .. } => Some(&*key.name),
                        _ => None,
                    };
                    let more = killed(first, &marks.containers, pod, zone);
                    marks.containers.extend(more);
                }
                let sheet = known.sheet(polls, &of);
                let groups: Vec<_> = charts
                    .later
                    .iter()
                    .map(|(later, _)| {
                        let is_sampled = is_sampling && *later == Later::LargestPods;
                        let reading = when
                            .filter(|_| !is_sampled)
                            .and_then(|when| reading(&asked_later(&subject, *later, when, &texts)))
                            .filter(|it| it.span.is_some());
                        if !is_sampled && reading.is_none() {
                            return None;
                        }
                        let samples = samples.filter(|_| is_sampled);
                        let of = Read { samples, reading, profile, zone };
                        known.later(*later, polls, &of, &queries)
                    })
                    .collect();
                (sheet, groups)
            };
            let (sheet, groups) = match numbers.reads() {
                Some(reads) => reads.read(|it| make(Some(it))),
                None => make(None),
            };
            let pods = match facts {
                Facts::Workload { key, .. } => known.pods(key, polls).len(),
                _ => 0,
            };
            (sheet, groups, pods)
        });
        charts.pods = pods;
        if let Some(states) = charts.restarts.pods().filter(|it| it.is_cut && !is_pod)
            && let Some(first) = sheet.groups.first_mut()
        {
            debug_assert!(!states.containers.is_empty());
            first.notes.push(format!(
                "More than {PODS} pods: restarts and OOMKills are marked for the first {PODS} \
                 read."
            ));
        }
        if let Some(first) = sheet.groups.first_mut() {
            let unread = charts.unread.as_ref();
            let unread = unread.map(|why| format!("Its pods' restarts couldn't be read: {why}"));
            first.notes.extend(unread);
        }
        sheet.mark(&marks, now.clock);
        charts.marks = marks;
        for ((_, kept), group) in charts.later.iter_mut().zip(groups) {
            // What was drawn stands until it is another: scrolled away it isn't read.
            if group.is_some() {
                *kept = group;
            }
        }
        let is_there = has_lines(&sheet);
        if is_there {
            charts.whole = sheet.clone();
        }
        charts.sheet = match charts.stretches.last() {
            // The part of what is there, until the part itself was read.
            Some(stretch) if !is_there => charts.whole.clone().within(stretch.window),
            Some(stretch) if stand.source.back().is_some() => sheet.within(stretch.window),
            _ => sheet,
        };
        self.hang_charts(cx);
        cx.notify();
    }

    /// A drawn chart for each that is there.
    fn hang_charts(&mut self, cx: &mut Cx<Self>) {
        let theme = self.theme;
        let Some(charts) = self.charts_mut() else { return };
        let later = charts.later.iter().filter_map(|it| it.1.as_ref());
        let panels = charts.sheet.groups.iter().chain(later).flat_map(|it| &it.panels);
        let panels: Vec<_> = panels.map(|it| (it.id.clone(), Arc::new(it.chart.clone()))).collect();
        charts.views.retain(|id, _| panels.iter().any(|it| it.0 == *id));
        for (id, chart) in panels {
            if let Some(held) = charts.views.get(&id) {
                held.view.update(cx, |view, cx| view.set_chart(chart, cx));
                continue;
            }
            let pointer = charts.pointer.clone();
            let view = cx.new(|cx| ChartView::new(chart, pointer, zone(), &theme, cx).zooms());
            let _hears = cx.subscribe(&view, |this, _, event, cx| this.chart_said(event, cx));
            charts.views.insert(id, Held { view, _hears });
        }
    }

    /// Something came of the cluster's numbers.
    pub fn numbers_heard(&mut self, cx: &mut Cx<Self>) {
        let Some(looks) = &self.looks else { return };
        looks.numbers.update(cx, |it, cx| it.found(&looks.client, cx));
        self.use_numbers(cx);
        self.refresh(cx);
        if self.is_charting() && !self.charting.is_paused {
            self.sizing_heard(cx);
            self.show_charts(cx);
            self.draw_charts(cx);
        } else if self.pod_measured().is_some() {
            cx.notify();
        } else {
            self.draw_volume(cx);
        }
    }

    // What is copied.

    /// What Prometheus is asked for a chart, a query a line.
    fn promql_of(&self, panel: &str, cx: &gpui::App) -> Option<String> {
        if let Some(text) = self.volume_promql(panel, cx) {
            return Some(text);
        }
        let stand = self.stand_of_charts(cx)?;
        let ids = span::queries_of(panel);
        let looks = self.looks.as_ref()?;
        let texts = looks.numbers.read(cx).reads()?.read(|reads| {
            let mut texts = Vec::new();
            for shown in self.asked_now(stand)? {
                let Some(reading) = reads.reading(&shown) else { continue };
                let its =
                    reading.plan.queries.iter().filter(|it| ids.iter().any(|id| *id == it.id));
                texts.extend(its.map(|it| it.text.clone()));
            }
            Some(texts)
        })?;
        (!texts.is_empty()).then(|| texts.join("\n"))
    }

    fn asked_now(&self, stand: Stand) -> Option<Vec<Asked>> {
        let looks = self.looks.as_ref()?;
        let charts = self.charts()?;
        let scaler = charts.found.as_ref().and_then(|it| it.scaler.as_ref());
        let subject = charts.facts()?.subject(scaler);
        let when = stand.source.when()?;
        let saved: Vec<_> =
            looks.context.settings.charts.iter().map(|it| it.query.clone()).collect();
        let mut all = asked(&subject, stand.source, when);
        let later = charts.later.iter().map(|it| asked_later(&subject, it.0, when, &saved));
        all.extend(later);
        Some(all)
    }

    /// Whether the charts that always show were asked for, and nothing was said yet.
    fn awaits_first(&self, cx: &gpui::App) -> bool {
        let stand = self.stand_of_charts(cx);
        let first = stand.and_then(|it| self.asked_now(it)).and_then(|it| it.into_iter().next());
        let reads = self.looks.as_ref().and_then(|it| it.numbers.read(cx).reads());
        let (Some(first), Some(reads)) = (first, reads) else { return false };
        reads.read(|it| {
            let is_silent =
                it.reading(&first).is_none_or(|it| it.at.is_none() && it.problem.is_none());
            is_silent && it.why_not().is_none()
        })
    }

    /// The queries that weren't answered, and what is to be said of how it stands.
    fn chart_troubles(&self, cx: &gpui::App) -> Troubles {
        let mut troubles = Troubles::default();
        let Some(stand) = self.stand_of_charts(cx) else { return troubles };
        let Some(looks) = &self.looks else { return troubles };
        let numbers = looks.numbers.read(cx);
        if stand.source.back().is_some()
            && let Some(facts) = self.charts().and_then(Charts::facts)
        {
            troubles.samples = numbers.polls().read(|polls| {
                let stopped = polls.stopped().map(ToOwned::to_owned);
                let of = |it: &overterm_kube_metrics::polls::Reading| {
                    let problem = it.problem.as_ref();
                    let problem = problem.map(|it| format!("Usage couldn't be read: {it}"));
                    it.refusal.clone().or(problem)
                };
                stopped.or_else(|| polls.readings(&facts.sampled()).into_iter().find_map(of))
            });
        }
        let Some(reads) = numbers.reads().filter(|_| stand.source.when().is_some()) else {
            return troubles;
        };
        reads.read(|reads| {
            let why = reads.why_not().map(ToOwned::to_owned);
            for shown in self.asked_now(stand).unwrap_or_default() {
                let Some(reading) = reads.reading(&shown) else { continue };
                troubles.refused.extend(reading.refused.iter().cloned());
                troubles.notes.extend(reading.notes.iter().chain(&reading.plan.notes).cloned());
                let problem = reading.problem.as_ref();
                troubles.prometheus = troubles
                    .prometheus
                    .take()
                    .or(problem.map(|it| format!("Prometheus couldn't be read: {it}")));
            }
            troubles.prometheus = why.or(troubles.prometheus.take());
        });
        troubles.notes.sort_unstable();
        troubles.notes.dedup();
        troubles
    }

    /// Why there is no chart, for one that looks at a tab without any.
    fn no_charts(&self, troubles: &Troubles, cx: &gpui::App) -> String {
        if self.wants_no_numbers() {
            return "Metrics are off for this context (its metrics setting is none).".into();
        }
        let (Some(looks), Some(stand)) = (&self.looks, self.stand_of_charts(cx)) else {
            return "Waiting for the first sample…".into();
        };
        if self.charts().is_some_and(|it| matches!(it.facts, Some((_, None)))) {
            return "It selects no pods, so there is nothing to measure.".into();
        }
        let numbers = looks.numbers.read(cx);
        let said = troubles.prometheus.clone().or(troubles.samples.clone());
        match (stand.source, said) {
            (_, Some(said)) => said,
            (Source::Nothing, None) => match (numbers.measured().why(), numbers.stands()) {
                (_, Stands::Looking) => "Looking for this cluster's Prometheus…".into(),
                (Some(why), Stands::Not(not)) => format!("{why} {not}"),
                (None, Stands::Not(not)) => not,
                (Some(why), _) => why.into(),
                (None, _) => "Waiting for what this cluster serves…".into(),
            },
            (Source::Prometheus(_), None) => "Asking Prometheus…".into(),
            _ if self.opened_detail().is_some_and(|it| it.place.is_pod()) => {
                "Waiting for metrics-server's first sample of this pod…".into()
            }
            _ => "Waiting for the first sample…".into(),
        }
    }
}

#[derive(Debug, Default)]
struct Troubles {
    samples: Option<String>,
    prometheus: Option<String>,
    /// As they were sent.
    refused: Vec<String>,
    notes: Vec<String>,
}

#[cfg(test)]
impl super::Opened {
    /// Those with a line in them.
    pub fn drawn_panels(&self) -> Vec<String> {
        let panels = self.charts.iter().flat_map(|it| it.sheet.panels());
        let has =
            |it: &&overterm_kube_charts::Panel| it.chart.legend().any(|it| !it.runs.is_empty());
        panels.filter(has).map(|it| it.id.clone()).collect()
    }

    pub fn chart_notes(&self) -> Vec<String> {
        let groups = self.charts.iter().flat_map(|it| &it.sheet.groups);
        groups.flat_map(|it| it.notes.clone()).collect()
    }

    pub fn mark_of_container(&self, name: &str) -> Option<String> {
        let is_its = |it: &&overterm_kube_charts::marks::Mark| matches!(&it.opens, overterm_kube_charts::marks::Opens::LogBefore { container, .. } if container == name);
        let marks = &self.charts.as_ref()?.marks;
        marks.containers.iter().find(is_its).map(|it| it.marker.id.clone())
    }
}

#[cfg(test)]
impl Page {
    pub fn why_no_charts(&self, cx: &gpui::App) -> String {
        self.no_charts(&self.chart_troubles(cx), cx)
    }

    pub fn zoomed(&mut self, window: Time, cx: &mut Cx<Self>) {
        self.chart_said(&ChartEvent::Zoom(window), cx);
    }

    pub fn source_of_charts(&self, cx: &gpui::App) -> Source {
        self.stand_of_charts(cx).unwrap().source
    }

    pub fn queries_of(&self, panel: &str, cx: &gpui::App) -> Option<String> {
        self.promql_of(panel, cx)
    }

    pub fn open_marked(&mut self, id: &str, cx: &mut Cx<Self>) {
        let marks = &self.charts().unwrap().marks;
        let mark = marks.containers.iter().find(|it| it.marker.id == id).unwrap().clone();
        self.open_of_mark(&mark, cx);
    }
}
