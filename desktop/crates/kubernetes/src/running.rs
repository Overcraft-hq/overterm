//! What `argocd`, `flux` and `helm` are to do, in a tab of its own: what is asked before, and
//! the tab once a person said yes.
//!
//! What may be, the words of the question and the line itself are [`overterm_kube::tab`]'s.
//! The yes is [`changing`](crate::changing)'s, as it is for every other change.

use gpui::{App, Context as Cx, Window};
use overterm_kube::change::READ_ONLY;
use overterm_kube::tab::{Agreed, OfRelease, Running, Runs, shown};
use overterm_kube_detail::helm::Record;
use overterm_kube_detail::object::Place;
use overterm_kube_gitops::object::Role;
use overterm_kube_rows::discovery::Discovery;
use overterm_window::Confirmation;

use crate::changing::{BUSY, NOT_ASKED, OFF, ONE, WRITTEN, asks_a_person_to_run, in_context};
use crate::clusters::wall;
use crate::detail::events::ago;
use crate::keys::{self, Tabbed};
use crate::page::{Over, Page};
use crate::panel::Does;
use crate::picker::{Of, Picker};

const NOT_RUN: &str = "Nothing was run.";
/// Helm keeps ten by itself: every earlier one.
const REVISIONS: usize = 9;

impl Page {
    /// Why it isn't run for those, as far as it is known without asking.
    pub fn why_not_run(&self, places: &[Place]) -> Option<String> {
        let looks = self.looks.as_ref()?;
        match places {
            [] => Some("Nothing is selected.".into()),
            [_] => (!looks.context.is_writable()).then(|| READ_ONLY.into()),
            _ => Some(ONE.into()),
        }
    }

    /// `s` and what the menus have besides, for an object of Argo CD's or Flux's.
    pub fn runs_of(
        &mut self,
        what: Tabbed,
        mut places: Vec<Place>,
        window: &mut Window,
        cx: &mut Cx<Self>,
    ) {
        if let Some(why) = self.why_not_run(&places) {
            return self.say(why, cx);
        }
        let Some(place) = places.pop() else { return };
        match what {
            Tabbed::Sync => self.wants_to_run(Runs::Sync(place), Vec::new(), window, cx),
            Tabbed::WithSource => {
                self.wants_to_run(Runs::WithSource(place), Vec::new(), window, cx);
            }
            Tabbed::ToEntry => self.picks_entry(place, window, cx),
        }
    }

    /// `s`: it triggers a schedule, syncs an Application, reconciles what Flux applies.
    pub fn press_s(&mut self, window: &mut Window, cx: &mut Cx<Self>) {
        let places = self.target(cx).unwrap_or_default();
        match keys::tabbed("s", places.first().map(|it| &it.kind)) {
            Some(what) => self.runs_of(what, places, window, cx),
            None => self.wants(overterm_kube::change::Wish::Trigger, window, cx),
        }
    }

    /// Reads what an Application was before, for the person to say which.
    fn picks_entry(&mut self, place: Place, window: &mut Window, cx: &mut Cx<Self>) {
        if self.changing.is_some() {
            return self.say(BUSY, cx);
        }
        let ways = self.clusters.read(cx).ways().cloned();
        let (Some(looks), Some(ways)) = (&self.looks, ways) else { return self.say(OFF, cx) };
        let context = looks.context.name.clone();
        let reads = cx.background_executor().spawn(ways.entries(&looks.context, &place));
        self.say("Reading its history…", cx);
        self.changing = Some(cx.spawn_in(window, async move |this, cx| {
            let entries = reads.await;
            let _ = this.update_in(cx, |this, window, cx| {
                (this.changing, this.says) = (None, None);
                let entries = match entries {
                    Ok(entries) => entries,
                    Err(why) => return this.say(why, cx),
                };
                let now = wall();
                let item = |it: &overterm_kube_gitops::detail::Deployed| {
                    let id = it.id?;
                    let revisions = shown(&it.revisions);
                    let when = it.at.map(|at| ago(at, now));
                    let detail = [Some(revisions).filter(|it| !it.is_empty()), when];
                    let detail = detail.into_iter().flatten().collect::<Vec<_>>().join(" · ");
                    Some((Runs::RollBack(place.clone(), id), format!("Entry {id}"), detail))
                };
                let all = entries.iter().filter_map(item).collect();
                this.picks_which("Roll back to which entry?", all, &context, window, cx);
            });
        }));
    }

    fn picks_which(
        &mut self,
        asks: &'static str,
        all: Vec<(Runs, String, String)>,
        context: &str,
        window: &mut Window,
        cx: &mut Cx<Self>,
    ) {
        let is_there = self.is_shown
            && self.over.is_none()
            && self.looks.as_ref().is_some_and(|it| it.context.name == context);
        if !is_there {
            return self.say(NOT_ASKED, cx);
        }
        let picker = Picker::revisions(all);
        debug_assert_eq!(picker.of, Of::Revisions);
        let (field, _hears) = self.asks(asks, window, cx);
        self.over = Some(Over::Picker { picker, field, _hears });
        cx.notify();
    }

    /// The opened release goes back to a revision that the person picks.
    pub fn roll_back_release(&mut self, window: &mut Window, cx: &mut Cx<Self>) {
        let Some(looks) = self.looks.as_ref() else { return };
        let (Some(it), context) = (looks.helm.opened(), looks.context.name.clone()) else { return };
        let now = wall();
        let item = |record: &Record| {
            let to = OfRelease::RollBack(record.revision);
            let when = record.updated.map(|at| format!(" · {}", ago(at, now))).unwrap_or_default();
            let title = format!("Revision {}", record.revision);
            (Runs::Release(record.clone(), to), title, format!("{}{when}", record.status))
        };
        let all: Vec<_> = it.history.iter().skip(1).take(REVISIONS).map(item).collect();
        if all.is_empty() {
            let last = it.latest();
            return self.say(
                format!(
                    "Helm release {}/{} has no earlier revision kept to roll back to.",
                    last.namespace, last.release
                ),
                cx,
            );
        }
        self.picks_which("Roll back to which revision?", all, &context, window, cx);
    }

    /// What is to become of the release that is open: to that revision, or nothing of it.
    pub fn does_to_release(&mut self, what: OfRelease, window: &mut Window, cx: &mut Cx<Self>) {
        let opened = self.looks.as_ref().and_then(|it| it.helm.opened());
        if let Some(record) = opened.map(|it| it.latest().clone()) {
            self.wants_to_run(Runs::Release(record, what), self.kinds_of_release(), window, cx);
        }
    }

    /// Of the objects of the release that is open, by a manifest that a person had read. It
    /// isn't read for this: a record is a Secret.
    pub fn kinds_of_release(&self) -> Vec<Place> {
        let Some(looks) = &self.looks else { return Vec::new() };
        let Some((release, discovery)) = looks.helm.opened().zip(looks.discovery.as_ref()) else {
            return Vec::new();
        };
        places_of(looks.helm.kinds(), discovery, &release.latest().namespace)
    }

    /// Nothing is run by it: when it is known that it may be and of what, the person is asked.
    pub fn wants_to_run(
        &mut self,
        runs: Runs,
        besides: Vec<Place>,
        window: &mut Window,
        cx: &mut Cx<Self>,
    ) {
        if self.changing.is_some() {
            return self.say(BUSY, cx);
        }
        let ways = self.clusters.read(cx).ways().cloned();
        let (Some(looks), Some(ways)) = (&self.looks, ways) else { return self.say(OFF, cx) };
        let checks = format!("Checking… {}", runs.spoken());
        let served = looks.discovery.as_ref().map_or(&[][..], Discovery::kinds);
        let asks = ways.asks_to_run(&looks.context, runs, served, besides);
        let asks = cx.background_executor().spawn(asks);
        self.say(checks, cx);
        self.changing = Some(cx.spawn_in(window, async move |this, cx| {
            let running = asks.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.changing = None;
                match running {
                    Ok(running) => this.puts(running, window, cx),
                    Err(why) => this.say(why, cx),
                }
            });
        }));
    }

    /// The question, once there is one.
    fn puts(&mut self, running: Running, window: &mut Window, cx: &mut Cx<Self>) {
        // What an upgrade would change stays to be seen under its question.
        let is_free = match &self.over {
            None => true,
            Some(Over::Compared(it)) => it.chart.is_some(),
            Some(_) => false,
        };
        let is_there = self.is_shown
            && is_free
            && self.looks.as_ref().is_some_and(|it| it.context.name == running.context().name);
        let stands = self.window.read_with(cx, |it, cx| it.confirmation(cx).is_some());
        if !is_there || stands.unwrap_or(true) {
            return self.say(NOT_ASKED, cx);
        }
        self.says = None;
        cx.notify();
        let question = running.question();
        let asks = Confirmation {
            title: question.title.into(),
            lines: question.lines.into_iter().map(Into::into).collect(),
            typed: running.wants_the_name().map(|it| it.to_owned().into()),
            button: question.button.into(),
            is_destructive: running.is_grave(),
            ..in_context(running.context(), &format!("namespace {}", running.namespace()))
        };
        let page = cx.weak_entity();
        let of = running.clone();
        let answered = move |yes: Option<Agreed>, window: &mut Window, cx: &mut App| {
            let _ = page.update(cx, |it, cx| match yes {
                Some(agreed) => it.runs_it(&of, agreed, window, cx),
                None => it.say(NOT_RUN, cx),
            });
        };
        let _ = self.window.update(cx, |it, cx| {
            asks_a_person_to_run(it, asks, running, answered, window, cx);
        });
    }

    /// A person has said yes to it. It is looked at once more, then typed into a tab, once.
    fn runs_it(
        &mut self,
        running: &Running,
        agreed: Agreed,
        window: &mut Window,
        cx: &mut Cx<Self>,
    ) {
        if self.changing.is_some() {
            return self.say(BUSY, cx);
        }
        // What is said of it is said under that.
        self.over.take_if(|it| matches!(it, Over::Compared(_)));
        let (context, pin) = (running.context().clone(), running.pinned_to().to_owned());
        let object = running.spoken();
        self.say(format!("Looking once more… {object}"), cx);
        // Somebody may have written another context meanwhile.
        let read = self.clusters.update(cx, |it, cx| it.read_now(cx));
        self.changing = Some(cx.spawn_in(window, async move |this, cx| {
            let is_read = read.await;
            let runs = this.update(cx, |this, cx| {
                if !is_read {
                    return Err(WRITTEN.to_owned());
                }
                let ways = this.clusters.read(cx).ways().cloned().ok_or(OFF)?;
                Ok(cx.background_executor().spawn(ways.runs(agreed)))
            });
            let command = match runs {
                Ok(Ok(runs)) => runs.await,
                Ok(Err(why)) => Err(why),
                Err(_) => return,
            };
            let _ = this.update_in(cx, |this, window, cx| {
                this.changing = None;
                match command {
                    Ok(command) => {
                        this.say(format!("{object}: in a new tab, in {}.", context.title()), cx);
                        let goes = Some((None, Does::Program(Box::new(command))));
                        this.open_terminal(context, Some(pin), goes, window, cx);
                    }
                    Err(why) => this.say(why, cx),
                }
            });
        }));
    }
}

/// Of those kinds, each by its group and name, the ones that are served, where they are.
pub fn places_of(kinds: &[(String, String)], discovery: &Discovery, namespace: &str) -> Vec<Place> {
    let of = |(group, title): &(String, String)| {
        let all = discovery.kinds().iter();
        let served = all.into_iter().find(|it| *it.kind.group == **group && *it.name == **title)?;
        let namespace = served.kind.namespaced.then_some(namespace);
        Some(Place::new(served.kind.clone(), title, namespace, ""))
    };
    kinds.iter().filter_map(of).collect()
}

/// Whether one of a kind is reconciled by `flux` with its source.
pub fn has_source(role: Option<Role>) -> bool {
    matches!(role, Some(Role::Kustomization | Role::HelmRelease))
}
