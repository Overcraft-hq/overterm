//! What lies behind a row: one object beside the list, read while it shows.

mod changes;
pub mod events;
pub mod files;
pub mod history;
pub mod logs;
pub mod metrics;
mod overview;
mod reach;
mod runs;
pub mod served;
pub mod text;
pub mod usage;
pub mod versions;
pub mod view;
mod volume;

use std::sync::Arc;

use gpui::{Context as Cx, ScrollHandle, Task, UniformListScrollHandle, Window};
use overterm_kube::{Kept, seed};
use overterm_kube_detail::detail::{Detail, Logs};
use overterm_kube_detail::history::compare::Line;
use overterm_kube_detail::log::Since;
use overterm_kube_detail::object::{Link, Place};
use overterm_kube_detail::tab::Tab;
use overterm_kube_detail::visits::Visits;
use overterm_kube_rows::discovery::{Discovery, Served};
use overterm_kube_rows::follow::Follow;
use overterm_kube_rows::kind::Kind;
use overterm_kube_rows::list::List;
use overterm_kube_rows::row::{Id, RowId};
use overterm_kube_rows::scope::Scope;
use overterm_kube_rows::selectors::Selectors;

pub use logs::{LogLook, WantedLog};
pub use metrics::ChartLook;
pub use metrics::apart::Lent;

use crate::kubectl;
use crate::page::{Followed, Looks, NO_OBJECT, Page};

/// The object that shows.
pub struct Opened {
    pub place: Place,
    pub kept: Kept<Detail>,
    _runs: Task<()>,
    /// The pods it selects, while they are listed or their logs are read.
    pub pods: Option<(Selectors, Followed)>,
    pub yaml: Option<text::Text>,
    /// The same as the server sent it, while somebody has asked to see that.
    pub served: Option<served::Served>,
    pub picked: logs::Picked,
    /// Lines that are held above its log.
    pub pins: Vec<overterm_logs::errors::Pin>,
    /// What Loki was asked of its log.
    pub loki: logs::Loki,
    /// What of a merged log is read, while it is typed.
    pub form: Option<logs::Form>,
    /// The change of its history that is laid open, by its entry, and what is new in it.
    pub change: Option<(String, Vec<Line>)>,
    /// How far back a namespace's changes go.
    pub window: overterm_kube_detail::changes::Window,
    /// The run of a CronJob that the keys are on.
    pub run: Option<String>,
    pub charts: Option<metrics::Charts>,
    /// What is in the volume, of a claim.
    pub volume: volume::Filled,
    /// What runs in the other contexts.
    pub versions: versions::Versions,
    pub files: Option<files::Files>,
    pub scroll: ScrollHandle,
    pub lines: UniformListScrollHandle,
    /// The tree is to be scrolled to, once it is drawn.
    pub reveals_tree: bool,
}

/// How an object came to be opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum From {
    List,
    Link,
}

/// The kind that `link` names, in its version where that is served.
pub fn resolve<'a>(link: &Link, discovery: &'a Discovery) -> Option<&'a Served> {
    let mut found = discovery
        .kinds()
        .iter()
        .filter(|it| it.kind.group == link.group() && it.name == link.kind)
        .peekable();
    let first = *found.peek()?;
    let version = link.version.rsplit('/').next();
    Some(found.find(|it| Some(&*it.kind.version) == version).unwrap_or(first))
}

pub fn place_of(served: &Served, namespace: Option<&str>, name: &str) -> Place {
    let namespace = namespace.filter(|_| served.kind.namespaced);
    Place::new(served.kind.clone(), &served.name, namespace, name)
}

impl Looks {
    pub fn place_of_link(&self, link: &Link) -> Option<Place> {
        let served = resolve(link, self.discovery.as_ref()?)?;
        Some(place_of(served, link.namespace.as_deref(), &link.name))
    }
}

impl Page {
    pub fn opened_detail(&self) -> Option<&Opened> {
        self.looks.as_ref()?.opened.as_ref()
    }

    fn opened_detail_mut(&mut self) -> Option<&mut Opened> {
        self.looks.as_mut()?.opened.as_mut()
    }

    pub fn place_of_row(&self, id: &RowId) -> Option<Place> {
        let id = id.as_ref();
        Some(place_of(&self.offered()?.served, id.namespace, id.name))
    }

    /// Opens one that something names which isn't the list: beside that.
    pub fn open_kind(&mut self, kind: &Kind, id: &RowId, tab: Option<Tab>, cx: &mut Cx<Self>) {
        let discovery = self.looks.as_ref().and_then(|it| it.discovery.as_ref());
        let served = discovery.and_then(|it| it.kinds().iter().find(|it| it.kind == *kind));
        let Some(served) = served else { return };
        let id = id.as_ref();
        let place = place_of(served, id.namespace, id.name);
        self.tab = tab.unwrap_or(self.tab);
        self.open_place(place, From::Link, cx);
    }

    pub fn open_node_charts(&mut self, name: &str, cx: &mut Cx<Self>) {
        let node = Id { namespace: None, name }.to_owned();
        self.open_kind(&Kind::new("", "v1", "nodes", false), &node, Some(Tab::Metrics), cx);
    }

    pub fn visits(&self) -> Option<&Visits<Place>> {
        Some(&self.looks.as_ref()?.visits)
    }

    /// Opens one, and remembers where from.
    pub fn open_place(&mut self, place: Place, from: From, cx: &mut Cx<Self>) {
        let again = place.clone();
        if self.holds(Some(&place), move |it, cx| it.open_place(again, from, cx), cx) {
            return;
        }
        let Some(looks) = &mut self.looks else { return };
        match from {
            // One list's rows, one after the other, are one visit.
            From::List => looks.visits.walk(place.clone(), |a, b| a.kind == b.kind),
            From::Link => looks.visits.follow(place.clone()),
        }
        self.show_place(place, cx);
    }

    fn show_place(&mut self, place: Place, cx: &mut Cx<Self>) {
        self.says = None;
        if self.opened_detail().is_some_and(|it| it.place == place) {
            return self.look_again(cx);
        }
        let tell = self.tell();
        let streams = self.clusters.read(cx).options().streams;
        if !Tab::of(&place).any(|it| it == self.tab) {
            self.tab = Tab::Overview;
        }
        let Some(looks) = &mut self.looks else { return };
        let discovery = looks.discovery.clone().map(Arc::new);
        let (kept, runs) =
            looks.client.detail(Detail::new(place.clone(), discovery, streams), tell);
        looks.opened = Some(Opened {
            place,
            kept,
            _runs: cx.background_executor().spawn(runs),
            pods: None,
            yaml: None,
            served: None,
            picked: logs::Picked::default(),
            pins: Vec::new(),
            loki: logs::Loki::default(),
            form: None,
            change: None,
            window: Default::default(),
            run: None,
            charts: None,
            volume: volume::Filled::default(),
            versions: versions::Versions::default(),
            files: None,
            scroll: ScrollHandle::new(),
            lines: UniformListScrollHandle::new(),
            reveals_tree: false,
        });
        self.look_again(cx);
    }

    /// Reads what shows now, and nothing else.
    pub fn look_again(&mut self, cx: &mut Cx<Self>) {
        let (tab, is_shown, since) = (self.tab, self.is_shown, self.log.since);
        // With the page away nobody sees the tab that it was on.
        let tab = if !is_shown && self.is_text_apart() { Tab::Yaml } else { tab };
        let is_lending = self.is_lending() || self.is_text_apart();
        if let Some(opened) = self.opened_detail() {
            opened.kept.with(|detail, _| {
                match detail.logs() {
                    Logs::None => {}
                    Logs::One(log) => log.since(since),
                    Logs::Many(merged) => merged.since(since),
                }
                detail.look(tab, is_shown || is_lending);
            });
        }
        if let Some(opened) = self.opened_detail_mut().filter(|_| !is_shown || tab != Tab::Yaml) {
            opened.served = None;
        }
        self.follow_pods(cx);
        self.chart_again(cx);
        self.look_at_files(cx);
        self.look_at_versions(cx);
        cx.notify();
    }

    /// The pods an object selects are a list of their own, followed while they are seen or
    /// their logs are.
    pub fn follow_pods(&mut self, cx: &mut Cx<Self>) {
        let (tell, tab, is_shown) = (self.tell(), self.tab, self.is_shown);
        let Some(looks) = &mut self.looks else { return };
        let Some(opened) = &mut looks.opened else { return };
        let is_wanted = is_shown && matches!(tab, Tab::Overview | Tab::Logs);
        let selectors = opened.kept.read(|it| it.pods()).filter(|_| is_wanted);
        let had = opened.pods.as_ref().map(|it| &it.0);
        if had == selectors.as_ref() {
            return;
        }
        opened.pods = None;
        let (Some(selectors), Some(namespace)) = (selectors, opened.place.namespace.clone()) else {
            return;
        };
        let known = looks.discovery.as_ref().and_then(|it| it.find("pods"));
        let kind = known.map_or_else(Kind::pods, |it| it.kind.clone());
        let list = List::new(kind.clone(), Scope::of([namespace]));
        let follow = Follow::new(list, seed()).of(&selectors);
        let followed = looks.follow(kind, follow, tell, cx);
        if let Some(opened) = &mut looks.opened {
            opened.pods = Some((selectors, followed));
        }
    }

    /// Something came: whose logs there are to read is told to those who read them.
    pub fn heard_detail(&mut self, cx: &mut Cx<Self>) {
        if self.opened_detail().is_none() {
            return;
        }
        self.follow_pods(cx);
        let Some(opened) = self.opened_detail() else { return };
        if self.tab == Tab::Logs
            && let Some((_, pods)) = &opened.pods
        {
            let names = pods.follow.read(|follow| {
                let rows = follow.list().rows()?;
                Some(rows.iter().map(|row| row.id().name.to_owned()).collect::<Vec<_>>())
            });
            if let Some(names) = names {
                let is_new = opened.kept.read(|it| match it.logs() {
                    Logs::Many(merged) => !merged.is_of(&names),
                    _ => false,
                });
                if is_new {
                    opened.kept.with(|it, _| {
                        if let Logs::Many(merged) = it.logs() {
                            merged.pods(names);
                        }
                    });
                }
            }
        }
        self.follow_edit(cx);
        self.pick_log(cx);
        if self.tab == Tab::Metrics {
            self.chart_again(cx);
        }
        self.tell_agent(cx);
        cx.notify();
    }

    /// Another tab of what shows.
    pub fn show_tab(&mut self, tab: Tab, cx: &mut Cx<Self>) {
        self.tab = tab;
        self.look_again(cx);
    }

    /// `l`, `i`, `v`, `h`, `m`: that tab of the row that is chosen, else of what shows.
    pub fn open_tab(&mut self, tab: Tab, cx: &mut Cx<Self>) {
        let chosen = overterm_resource_list::chosen_names(self);
        let chosen = match self.gitops().map(|it| it.read(cx).chosen()) {
            Some(Some(of)) => {
                let Some(place) = self.place_of_gitops(&of) else {
                    return self.say(NO_OBJECT, cx);
                };
                Some(place)
            }
            Some(None) => None,
            None => chosen.first().and_then(|it| self.place_of_row(it)),
        };
        let shown = self.opened_detail().map(|it| it.place.clone());
        let Some(place) = chosen.or(shown) else {
            return self.say("Nothing is selected.", cx);
        };
        if !Tab::of(&place).any(|it| it == tab) {
            let said = format!("{} has no {} here.", an(&place.title), tab.title());
            return self.say(said, cx);
        }
        self.tab = tab;
        self.open_place(place, From::List, cx);
    }

    /// `}` and `{`, round the end.
    pub fn step_tab(&mut self, by: isize, cx: &mut Cx<Self>) {
        let Some(opened) = self.opened_detail() else { return };
        let tabs: Vec<_> = Tab::of(&opened.place).collect();
        let at = tabs.iter().position(|it| *it == self.tab).unwrap_or(0);
        let next = (at as isize + by).rem_euclid(tabs.len() as isize) as usize;
        self.show_tab(tabs[next], cx);
    }

    /// `x`: the overview, at its tree.
    pub fn show_tree(&mut self, cx: &mut Cx<Self>) {
        self.open_tab(Tab::Overview, cx);
        let Some(opened) = self.opened_detail_mut() else { return };
        if opened.kept.read(|it| it.has_tree()) {
            opened.reveals_tree = true;
        } else {
            let said = format!("{} has no dependency tree here.", an(&opened.place.title));
            self.say(said, cx);
        }
    }

    pub fn follow_link(&mut self, link: &Link, cx: &mut Cx<Self>) {
        let Some(looks) = &self.looks else { return };
        match looks.place_of_link(link) {
            Some(place) => self.open_place(place, From::Link, cx),
            None => {
                let context = &looks.context.name;
                self.say(format!("{context} serves no {} ({}).", link.kind, link.version), cx);
            }
        }
    }

    /// What is wrong with an object is said where all else about it is.
    pub fn open_finding(&mut self, link: &Link, cx: &mut Cx<Self>) {
        self.tab = Tab::Overview;
        self.follow_link(link, cx);
    }

    pub fn go_back(&mut self, cx: &mut Cx<Self>) {
        if self.is_over_its_app(cx) {
            self.leave_detail(cx);
            return;
        }
        if self.holds(None, Self::go_back, cx) {
            return;
        }
        let Some(looks) = &mut self.looks else { return };
        if let Some(place) = looks.visits.go_back().cloned() {
            self.show_place(place, cx);
        }
    }

    /// Whether it was opened from the page of an app, which is still under it.
    pub fn is_over_its_app(&self, cx: &Cx<Self>) -> bool {
        let (Some(looks), Some(gitops)) = (&self.looks, self.gitops()) else { return false };
        let from = gitops.read(cx).has_gone_to().and_then(|it| looks.place_of_link(it));
        from.is_some() && from.as_ref() == looks.opened.as_ref().map(|it| &it.place)
    }

    pub fn go_forward(&mut self, cx: &mut Cx<Self>) {
        if self.holds(None, Self::go_forward, cx) {
            return;
        }
        let Some(looks) = &mut self.looks else { return };
        if let Some(place) = looks.visits.go_forward().cloned() {
            self.show_place(place, cx);
        }
    }

    /// Whether there was one.
    pub fn close_detail(&mut self, window: &mut Window, cx: &mut Cx<Self>) -> bool {
        if self.new_here().is_some() {
            self.stop_editing(cx);
            return true;
        }
        let was_open = self.leave_detail(cx);
        if was_open {
            window.focus(&self.focus, cx);
        }
        was_open
    }

    /// The same without a word to the keyboard.
    pub fn leave_detail(&mut self, cx: &mut Cx<Self>) -> bool {
        if self.opened_detail().is_some()
            && self.holds(
                None,
                |it, cx| {
                    it.leave_detail(cx);
                },
                cx,
            )
        {
            return true;
        }
        let Some(looks) = self.looks.as_mut().filter(|it| it.opened.is_some()) else {
            return false;
        };
        looks.opened = None;
        looks.visits.leave();
        self.chart_again(cx);
        cx.notify();
        true
    }

    /// What the tab that shows is, as `kubectl` says it.
    pub fn detail_as_kubectl(&self) -> Option<String> {
        let (looks, opened) = (self.looks.as_ref()?, self.opened_detail()?);
        let (context, place) = (&looks.context.name, &opened.place);
        let discovery = looks.discovery.as_ref()?;
        let served = discovery.kinds().iter().find(|it| it.kind == place.kind)?;
        let id = Id { namespace: place.namespace.as_deref(), name: &place.name };
        let from = opened.kept.read(|it| match it.logs() {
            Logs::One(log) => log.from.clone(),
            _ => None,
        });
        let since = match from {
            Some(from) => Some(kubectl::Since::Time(from)),
            None => self.log.since.seconds().map(kubectl::Since::Seconds),
        };
        let stamps = self.log.has_times;
        let logs = opened.kept.read(|it| match it.logs() {
            _ if self.tab != Tab::Logs => None,
            Logs::None => None,
            Logs::One(log) => Some(kubectl::Logs::Pod {
                container: log.container.clone(),
                is_previous: log.is_previous,
            }),
            Logs::Many(merged) => {
                let label = opened.pods.as_ref()?.0.label.clone()?;
                Some(kubectl::Logs::Of { label, most: merged.most() })
            }
        });
        Some(match (logs, self.tab) {
            (Some(logs), _) => kubectl::logs(context, id, &logs, since, stamps),
            (None, Tab::Events) => kubectl::events(context, served, discovery, id),
            _ => kubectl::object(context, served, discovery, id),
        })
    }

    pub fn set_since(&mut self, since: Since, cx: &mut Cx<Self>) {
        self.log.since = since;
        self.look_again(cx);
    }
}

/// `a Pod`, `an Ingress`, in front of a sentence.
fn an(title: &str) -> String {
    let is_vowel = title.starts_with(|it: char| "AEIOUaeiou".contains(it));
    format!("{} {title}", if is_vowel { "An" } else { "A" })
}
