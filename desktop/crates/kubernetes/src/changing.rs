//! What a person changes in a cluster from the page: one object, one question, one request.
//! Several rows can be deleted, or restarted, after one question that names each, by a
//! request for each.
//!
//! What may be, what is sent and what an answer means is [`overterm_kube::change`]'s. Here is
//! which object is meant, the question, and the one place where a yes is one.

use futures::StreamExt as _;
use futures::channel::{mpsc, oneshot};
use futures::future::FutureExt as _;
use gpui::{Context as Cx, SharedString, Window};
use overterm_kube::Context;
use overterm_kube::change::{
    Act, Asked, Change, Confirmed, Hold, MOST_REPLICAS, NO_NUMBER, NOT_COUNTED, Outcome, Replicas,
    Several, Wish, named, spoken, summed,
};
use overterm_kube::tab::{Agreed, Running};
use overterm_kube_detail::object::Place;
use overterm_kube_rows::discovery::Served;
use overterm_kube_rows::kind::Kind;
use overterm_kube_rows::row::Id;
use overterm_resource_list::chosen_names;
use overterm_window::{Confirmation, Corner, Workspace};

use crate::keys;
use crate::page::{NO_OBJECT, Over, Page, Prompt, Shows};
use crate::{kubectl, steering};

pub const BUSY: &str = "One change at a time: the one before isn't over.";
pub const ONE: &str = "Several are selected: this is done to one object at a time.";
pub const NOT_ASKED: &str = "Nothing was changed: the page went elsewhere while it was checked.";
pub const OFF: &str = "The clusters are off now: nothing was changed.";
pub const WRITTEN: &str =
    "A kubeconfig is being written just now: nothing was changed. Try it again.";
/// How many reasons are said where there is little room.
const FEW: usize = 3;
const NOT_SAID: &str = "It isn't known whether it was done: look at it again.";
const APP: &str = "whether selfHeal is on is in its Application";

/// The one by its kind and name, or how many there are.
fn spoken_all(places: &[Place]) -> String {
    match places {
        [one] => spoken(one),
        [first, ..] => format!("{} {}", places.len(), first.kind.resource),
        [] => String::new(),
    }
}

/// What is asked before one is held, or goes on, what that does, and the button.
fn held(hold: Hold, on: bool, place: &Place) -> (String, Vec<String>, &'static str) {
    let object = spoken(place);
    let (title, does, button) = match (hold, on) {
        (Hold::Flux, _) => return steering::held(place, on),
        (Hold::Rollout, true) => (
            format!("Pause {object}'s rollout?"),
            "A change to its pod template no longer rolls out until it is resumed (spec.paused); \
             its pods keep running.",
            "Pause",
        ),
        (Hold::Rollout, false) => (
            format!("Resume {object}'s rollout?"),
            "A pod template that was changed while it was paused rolls out now.",
            "Resume",
        ),
        (Hold::Schedule, true) => (
            format!("Suspend {object}?"),
            "No Job is scheduled until it is resumed; Jobs that run now go on.",
            "Suspend",
        ),
        (Hold::Schedule, false) => (
            format!("Resume {object}'s schedule?"),
            "Its next run is scheduled again. A run that it missed meanwhile may start at once, \
             within its startingDeadlineSeconds.",
            "Resume",
        ),
        (Hold::Node, true) => (
            format!("Cordon {object}?"),
            "No new pod is scheduled on it (spec.unschedulable); the pods on it keep running.",
            "Cordon",
        ),
        (Hold::Node, false) => {
            (format!("Uncordon {object}?"), "Pods may be scheduled on it again.", "Uncordon")
        }
    };
    (title, vec![does.into()], button)
}

pub fn namespace(name: &str) -> Place {
    Place::new(Kind::new("", "v1", "namespaces", false), "Namespace", None, name)
}

/// What a question says of where it is about.
pub fn in_context(context: &Context, at: &str) -> Confirmation {
    let is_grave = context.is_as_production();
    let production = if is_grave { "PRODUCTION · " } else { "" };
    let unclear = is_grave && !context.is_production();
    Confirmation {
        scope: Some(format!("{production}{} · {at}", context.title()).into()),
        is_grave,
        note: unclear.then_some(
            "The class that is set for this context isn't one: it is taken for production.".into(),
        ),
        ..Confirmation::default()
    }
}

/// What a person said yes to.
pub struct Yes {
    pub asked: Vec<Asked>,
    pub confirmed: Vec<Confirmed>,
}

/// Asks over the window whether `asked` is to be done. **The one place where a yes is one**:
/// the answer to the question, by a person. `answered` hears `None` for a no.
pub fn asks_a_person(
    window: &mut Workspace,
    question: Confirmation,
    asked: Vec<Asked>,
    answered: impl FnOnce(Option<Yes>, &mut Window, &mut gpui::App) + 'static,
    own: &mut Window,
    cx: &mut Cx<Workspace>,
) {
    let heard = move |yes: bool, own: &mut Window, cx: &mut gpui::App| {
        let yes = yes.then(|| {
            let confirmed = asked.iter().cloned().map(|it| it.person_said_yes()).collect();
            Yes { asked, confirmed }
        });
        answered(yes, own, cx);
    };
    window.confirm(question, heard, own, cx);
}

/// The same of what another program does in a terminal.
pub fn asks_a_person_to_run(
    window: &mut Workspace,
    question: Confirmation,
    running: Running,
    answered: impl FnOnce(Option<Agreed>, &mut Window, &mut gpui::App) + 'static,
    own: &mut Window,
    cx: &mut Cx<Workspace>,
) {
    let heard = move |yes: bool, own: &mut Window, cx: &mut gpui::App| {
        answered(yes.then(|| running.person_agreed()), own, cx);
    };
    window.confirm(question, heard, own, cx);
}

impl Page {
    pub fn served(&self, place: &Place) -> Option<&Served> {
        let discovery = self.looks.as_ref()?.discovery.as_ref()?;
        discovery.kinds().iter().find(|it| it.kind == place.kind)
    }

    /// What a key is meant for: the open object, else what is selected.
    pub fn target(&self, cx: &gpui::App) -> Result<Vec<Place>, &'static str> {
        if let Some(opened) = self.opened_detail() {
            return Ok(vec![opened.place.clone()]);
        }
        if self.shows == Shows::GitOps {
            return self.target_deploys(cx);
        }
        if self.shows != Shows::List {
            return Err("Open the object first.");
        }
        let names = chosen_names(self);
        if names.is_empty() {
            return Err("Nothing is selected.");
        }
        let places: Option<_> = names.iter().map(|it| self.place_of_row(it)).collect();
        places.ok_or("It isn't served any more.")
    }

    /// The object that the chosen row of the GitOps section is. What only marks tell of is
    /// none: it is in another cluster.
    fn target_deploys(&self, cx: &gpui::App) -> Result<Vec<Place>, &'static str> {
        let chosen = self.gitops().and_then(|it| it.read(cx).chosen());
        let chosen = chosen.ok_or("Choose one of them first.")?;
        let place = chosen.object().ok_or(NO_OBJECT).map(|_| self.place_of_gitops(&chosen))?;
        place.map(|it| vec![it]).ok_or("It isn't served any more.")
    }

    /// `r`: it restarts a workload, and has Flux or Argo CD look at what they deploy by.
    pub fn press_r(&mut self, window: &mut Window, cx: &mut Cx<Self>) {
        let kind = self.target(cx).ok().and_then(|it| Some(it.first()?.kind.clone()));
        let wish = match keys::act("r", kind.as_ref()) {
            Some(Act::Steer(steer)) => Wish::Steer(steer),
            _ => Wish::Restart,
        };
        self.wants(wish, window, cx);
    }

    /// Why `act` isn't done to those objects of one kind, as far as it is known without asking.
    pub fn why_not(&self, act: Act, places: &[Place], cx: &gpui::App) -> Option<String> {
        let looks = self.looks.as_ref()?;
        if act == Act::Delete && self.shows == Shows::GitOps && self.opened_detail().is_none() {
            return Some(NOT_COUNTED.into());
        }
        let Some(served) = places.first().and_then(|it| self.served(it)) else {
            return Some("The cluster doesn't serve this kind any more.".into());
        };
        let known = || {
            let (clusters, context) = (self.clusters.read(cx), &looks.context);
            let ways = clusters.ways()?;
            places.iter().find_map(|it| ways.refused(context, act, it))
        };
        // One without a name is the text of an object that isn't there yet.
        let is_new = act == Act::Apply && places.iter().all(|it| it.name.is_empty());
        let refused = match is_new {
            true => Act::refused_new(served, &looks.context),
            false => act.refused(served, &looks.context),
        };
        refused.or_else(|| act.refused_of(places.len())).or_else(known)
    }

    /// Whether `act` may be done to them, as far as it is known; it is said why not.
    pub fn may(&mut self, act: Act, places: &[Place], cx: &mut Cx<Self>) -> bool {
        let why = match self.changing {
            Some(_) => Some(BUSY.to_owned()),
            None => self.why_not(act, places, cx),
        };
        let may = why.is_none();
        if let Some(why) = why {
            self.say(why, cx);
        }
        may
    }

    /// The same as [`Self::target`]; it is said why there is none.
    pub fn meant(&mut self, act: Act, cx: &mut Cx<Self>) -> Option<Vec<Place>> {
        let is_a_row = self.shows == Shows::GitOps && self.opened_detail().is_none();
        let why = match self.target(cx) {
            // What goes with any of them isn't counted there.
            _ if act == Act::Delete && is_a_row => NOT_COUNTED,
            Ok(places) => return Some(places),
            Err(why) => why,
        };
        self.say(why, cx);
        None
    }

    /// `N`: what a new namespace is to be called.
    pub fn open_new(&mut self, window: &mut Window, cx: &mut Cx<Self>) {
        if self.may(Act::Create, &[namespace("")], cx) {
            let (field, _hears) = self.asks("Name", window, cx);
            self.over = Some(Over::Asks { asks: Prompt::Namespace, field, why: None, _hears });
            cx.notify();
        }
    }

    /// `=`: how many it is to have, with how many it has to begin with.
    pub fn open_scale(&mut self, window: &mut Window, cx: &mut Cx<Self>) {
        if let Some(places) = self.meant(Act::Scale, cx) {
            self.open_scale_of(places, window, cx);
        }
    }

    pub fn open_scale_of(
        &mut self,
        mut places: Vec<Place>,
        window: &mut Window,
        cx: &mut Cx<Self>,
    ) {
        if !self.may(Act::Scale, &places, cx) {
            return;
        }
        let Some(place) = places.pop() else { return };
        let ways = self.clusters.read(cx).ways().cloned();
        let (Some(looks), Some(ways)) = (&self.looks, ways) else { return };
        let context = looks.context.name.clone();
        let reads = cx.background_executor().spawn(ways.replicas(&looks.context, &place));
        self.say(format!("Reading {}…", spoken(&place)), cx);
        self.changing = Some(cx.spawn_in(window, async move |this, cx| {
            let has = reads.await;
            let _ = this.update_in(cx, |this, window, cx| {
                (this.changing, this.says) = (None, None);
                let has = match has {
                    Ok(has) => has,
                    Err(why) => return this.say(why, cx),
                };
                let is_there = this.is_shown
                    && this.over.is_none()
                    && this.looks.as_ref().is_some_and(|it| it.context.name == context);
                if !is_there {
                    return this.say(NOT_ASKED, cx);
                }
                let (field, _hears) = this.asks("Replicas", window, cx);
                field.update(cx, |it, cx| {
                    it.set_text(&has.to_string(), cx);
                    // What is typed takes its place: a 5 behind the 3 would be 35.
                    it.select_all(cx);
                });
                this.over = Some(Over::Scale { place, has, field, why: None, _hears });
                cx.notify();
            });
        }));
    }

    pub fn scale_typed(&mut self, window: &mut Window, cx: &mut Cx<Self>) {
        let Some(Over::Scale { place, field, why, .. }) = &mut self.over else { return };
        let typed = field.read(cx).text().trim();
        let is_number = !typed.is_empty() && typed.bytes().all(|it| it.is_ascii_digit());
        let many = typed.parse().ok().filter(|many| is_number && *many <= MOST_REPLICAS);
        let Some(many) = many else {
            *why = Some(NO_NUMBER.into());
            return cx.notify();
        };
        let place = place.clone();
        self.close_over(window, cx);
        self.wants_of(Wish::Scale(Replicas::To(many)), vec![place], window, cx);
    }

    /// A key, or a press, that would do `wish`. Nothing is changed by it: when it is known
    /// that it may be done and to what, the person is asked.
    pub fn wants(&mut self, wish: Wish, window: &mut Window, cx: &mut Cx<Self>) {
        if let Some(places) = self.meant(wish.act(), cx) {
            self.wants_of(wish, places, window, cx);
        }
    }

    /// The same of `places`, which are of one kind.
    pub fn wants_of(
        &mut self,
        wish: Wish,
        places: Vec<Place>,
        window: &mut Window,
        cx: &mut Cx<Self>,
    ) {
        if !self.may(wish.act(), &places, cx) {
            return;
        }
        let ways = self.clusters.read(cx).ways().cloned();
        let (Some(looks), Some(first), Some(ways)) = (&self.looks, places.first(), ways) else {
            return;
        };
        let Some(served) = self.served(first) else { return };
        let checks = format!("Checking… {}", spoken_all(&places));
        let asks = if places.len() == 1 {
            let all = looks.discovery.as_ref().map_or(&[][..], |it| it.kinds());
            let asks = ways.asks_among(&looks.context, wish, served, first, all);
            asks.map(|it| it.map(|it| Several { asked: vec![it], gone: Vec::new() })).boxed()
        } else {
            ways.asks_of_several(&looks.context, wish, served, places).boxed()
        };
        self.asks_after(checks, asks, window, cx);
    }

    /// Asks the person once it is known what about, or says why nobody is asked.
    pub fn asks_after(
        &mut self,
        checks: String,
        asks: impl Future<Output = Result<Several, String>> + Send + 'static,
        window: &mut Window,
        cx: &mut Cx<Self>,
    ) {
        let asks = cx.background_executor().spawn(asks);
        self.say(checks, cx);
        self.changing = Some(cx.spawn_in(window, async move |this, cx| {
            let asked = asks.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.changing = None;
                match asked {
                    Ok(asked) => this.asks_about(asked, window, cx),
                    Err(why) => this.say(why, cx),
                }
            });
        }));
    }

    pub fn asks_about(&mut self, several: Several, window: &mut Window, cx: &mut Cx<Self>) {
        let Some(first) = several.asked.first() else { return };
        let is_texts = matches!(first.change(), Change::Apply { .. }) && self.is_text_apart();
        let is_there = (self.is_shown || is_texts)
            && self.looks.as_ref().is_some_and(|it| it.context.name == first.context().name);
        let stands = self.window.read_with(cx, |it, cx| it.confirmation(cx).is_some());
        if !is_there || stands.unwrap_or(true) {
            return self.say(NOT_ASKED, cx);
        }
        self.says = None;
        cx.notify();
        let mut asks = match &several.asked[..] {
            [one] => self.question(one),
            _ => self.question_of_several(&several),
        };
        if !several.gone.is_empty() {
            let names: Vec<_> = several.gone.iter().map(named).collect();
            let gone = format!("Not there any more, and left out: {}.", names.join(", "));
            asks.lines.insert(asks.lines.len().saturating_sub(1), gone.into());
        }
        let page = cx.weak_entity();
        let answered = move |yes: Option<Yes>, window: &mut Window, cx: &mut gpui::App| {
            let _ = page.update(cx, |it, cx| match yes {
                Some(yes) => it.does(yes, window, cx),
                None => it.say("Nothing was changed.", cx),
            });
        };
        let _ = self.window.update(cx, |it, cx| {
            asks_a_person(it, asks, several.asked, answered, window, cx);
        });
    }

    fn question(&self, asked: &Asked) -> Confirmation {
        let (context, place) = (asked.context(), asked.place());
        let object = spoken(place);
        let (title, mut lines, button) = match asked.change() {
            Change::Restart => (
                format!("Restart {object}'s rollout?"),
                vec![
                    "Its pods are replaced as a rollout replaces them (the template's \
                     kubectl.kubernetes.io/restartedAt annotation, as kubectl rollout restart \
                     sets it)."
                        .to_owned(),
                ],
                "Restart",
            ),
            Change::Hold { hold, on } => held(hold, on, place),
            Change::Steer { steer, on } => steering::question(asked, steer, on),
            Change::Trigger => (
                format!("Trigger {object} now?"),
                vec![format!(
                    "Job {} is made of its jobTemplate, owned by the CronJob and marked as made \
                     by hand, as kubectl create job --from makes it. Its schedule is unchanged.",
                    asked.makes().unwrap_or_default()
                )],
                "Trigger",
            ),
            Change::Create => (
                format!("Create {object}?"),
                vec!["An empty namespace, nothing but its name.".into()],
                "Create",
            ),
            Change::Delete => {
                let goes = "It is deleted in the background: what it owns goes after it.";
                let pod =
                    if place.is_pod() { " The pod stops after its grace period." } else { "" };
                (format!("Delete {object}?"), vec![format!("{goes}{pod}")], "Delete")
            }
            Change::Apply { .. } if asked.is_new() => (
                format!("Make {object}?"),
                vec![
                    "None of its name is there. The server tried the text just now; if one has \
                     come since, nothing is done."
                        .into(),
                ],
                "Make",
            ),
            Change::Apply { forced } => {
                let shown = self.edit.as_ref().and_then(|it| it.tried.as_ref());
                let summed = shown.map(|it| it.summed()).unwrap_or_default();
                (
                    format!("Apply the edits to {object}?"),
                    vec![format!(
                        "Its lines change by {summed}, as its YAML tab shows. The server tried it \
                         just now; if the object has changed since, nothing is done."
                    )],
                    if forced { "Take Over and Apply" } else { "Apply" },
                )
            }
            Change::Resize => (
                format!("Resize {object} in place?"),
                vec![
                    "Its containers' CPU and memory change without the pod being made again:"
                        .into(),
                ],
                "Resize",
            ),
            Change::Scale { from, to } => {
                let goes = match to {
                    0 => "Every one of its pods stops.",
                    _ => "Its controller adds or removes pods to match.",
                };
                (
                    format!("Scale {object} from {from} to {to} replicas?"),
                    vec![goes.into()],
                    "Scale",
                )
            }
        };
        lines.extend(asked.tells().iter().cloned());
        // A Job that is made is nothing that Argo CD has an opinion of, and the others say
        // more of it themselves.
        let is_said = |it| {
            use Change::{Apply, Resize, Steer, Trigger};
            matches!(it, Apply { .. } | Resize | Trigger | Steer { .. })
        };
        let is_undone = !is_said(asked.change());
        if asked.marked().is_argos() && is_undone {
            lines.push(format!("Argo CD deploys it and may undo this: {APP}."));
        }
        lines.extend(asked.note().map(ToOwned::to_owned));
        lines.extend(self.equals(asked).map(|line| format!("Equals: {line}")));
        let at = match &place.namespace {
            Some(namespace) => format!("namespace {namespace}"),
            None => "cluster-wide".into(),
        };
        Confirmation {
            title: title.into(),
            lines: lines.into_iter().map(SharedString::from).collect(),
            typed: asked.wants_the_name().then(|| place.name.clone().into()),
            button: button.into(),
            is_destructive: asked.change().is_grave()
                || asked.change() == (Change::Apply { forced: true }),
            ..in_context(context, &at)
        }
    }

    /// The one question for all that it is to be done to: each is named in it. On production
    /// their number is typed, for no name is that of all of them.
    fn question_of_several(&self, several: &Several) -> Confirmation {
        let all = &several.asked[..];
        let (first, many) = (&all[0], all.len());
        let what = &first.place().kind.resource;
        let mut namespaces: Vec<_> = all.iter().map(|it| it.place().namespace.as_deref()).collect();
        namespaces.sort_unstable();
        namespaces.dedup();
        let at = match namespaces[..] {
            [None] => "cluster-wide".to_owned(),
            [Some(one)] => format!("namespace {one}"),
            _ => format!("{} namespaces", namespaces.len()),
        };
        let is_restart = first.change() == Change::Restart;
        let (title, goes, button) = match is_restart {
            true => (
                format!("Restart the rollouts of {many} {what}?"),
                "Each one's pods are replaced as a rollout replaces them (the template's \
                 kubectl.kubernetes.io/restartedAt annotation), all of them at the same time: \
                 none waits until the one before it is ready.",
                "Restart",
            ),
            false => (
                format!("Delete {many} {what}?"),
                "Each is deleted in the background: what it owns goes after it.",
                "Delete",
            ),
        };
        let is_pods = first.place().is_pod() && !is_restart;
        let pods = if is_pods { " A pod stops after its grace period." } else { "" };
        let mut lines = vec![format!("{goes}{pods}")];
        lines.extend(all.iter().map(|it| format!("  {}", named(it.place()))));
        let argos = all.iter().filter(|it| it.marked().is_argos()).count();
        if argos > 0 {
            lines.push(format!("Argo CD deploys {argos} of them and may undo this: {APP}."));
        }
        let mut notes: Vec<_> = all.iter().filter_map(Asked::note).collect();
        notes.dedup();
        lines.extend(notes.into_iter().map(ToOwned::to_owned));
        lines.extend(self.equals_all(all, &namespaces));
        Confirmation {
            title: title.into(),
            lines: lines.into_iter().map(SharedString::from).collect(),
            typed: several.wants_the_number().then(|| many.to_string().into()),
            button: format!("{button} {many}").into(),
            is_destructive: first.change().is_grave(),
            ..in_context(first.context(), &at)
        }
    }

    /// `kubectl` does it in one namespace at a time.
    fn equals_all(&self, all: &[Asked], namespaces: &[Option<&str>]) -> Option<String> {
        let (first, namespace) = (&all[0], *namespaces.first()?);
        let discovery = self.looks.as_ref()?.discovery.as_ref()?;
        let of = all.iter().map(Asked::place).filter(|it| it.namespace.as_deref() == namespace);
        let names: Vec<_> = of.map(|it| &*it.name).collect();
        let (context, served) = (&first.context().name, self.served(first.place())?);
        let line = match first.change() {
            Change::Restart => kubectl::restart(context, served, discovery, namespace, &names),
            _ => kubectl::delete(context, served, discovery, namespace, &names),
        };
        Some(match namespaces.len() {
            1 => format!("Equals: {line}"),
            _ => format!("Equals one kubectl for each namespace: {line} …"),
        })
    }

    /// The `kubectl` that would do the same.
    fn equals(&self, asked: &Asked) -> Option<String> {
        let (place, context) = (asked.place(), &asked.context().name);
        let discovery = self.looks.as_ref()?.discovery.as_ref()?;
        let id = Id { namespace: place.namespace.as_deref(), name: &place.name };
        let (served, change) = (self.served(place)?, asked.change());
        if let Some(steered) = steering::equals(asked) {
            return steered;
        }
        let patch = (change == Change::Resize).then(|| asked.as_patch());
        let with = patch.as_deref().or(asked.makes());
        Some(kubectl::change(context, served, discovery, id, change, with))
    }

    /// A person has said yes to it.
    fn does(&mut self, yes: Yes, window: &mut Window, cx: &mut Cx<Self>) {
        if self.changing.is_some() {
            return self.say(BUSY, cx);
        }
        let Yes { asked, confirmed } = yes;
        let Some(context) = asked.first().map(|it| it.context().name.clone()) else { return };
        let places: Vec<_> = asked.iter().map(|it| it.place().clone()).collect();
        let many = places.len();
        let act = asked.first().map_or(Act::Delete, |it| it.change().act());
        let rolls = |it: &&Asked| {
            let resumes = Change::Hold { hold: Hold::Rollout, on: false };
            matches!(it.change(), Change::Restart | Change::Scale { .. }) || it.change() == resumes
        };
        let rolls = asked.first().filter(rolls).map(|it| it.place().clone());
        let applied = asked.first().filter(|it| it.change().act() == Act::Apply);
        let applied = applied.map(|it| it.place().clone());
        self.say(format!("On its way: {}…", spoken_all(&places)), cx);
        // Somebody may have written another context meanwhile.
        let read = self.clusters.update(cx, |it, cx| it.read_now(cx));
        self.changing = Some(cx.spawn_in(window, async move |this, cx| {
            let is_read = read.await;
            let turn = this.update(cx, |this, cx| {
                if !is_read {
                    return Err(WRITTEN.to_owned());
                }
                let ways = this.clusters.read(cx).ways().cloned().ok_or(OFF)?;
                if ways.is_changing() {
                    this.say("It waits until another change is over…", cx);
                }
                Ok(cx.background_executor().spawn(ways.change(confirmed)))
            });
            let ready = match turn {
                Ok(Ok(turn)) => turn.await,
                Ok(Err(why)) => Err(why),
                Err(_) => return,
            };
            // A page that is closed by now sends nothing. What is sent goes on without it, and
            // what comes after that isn't sent.
            let (begins, mut begun) = mpsc::unbounded();
            let sent = this.update(cx, |this, cx| {
                let (tells, told) = oneshot::channel();
                let changing = ready?;
                this.say("Sent: waiting for the cluster's answer…", cx);
                let begins = move |at: usize| begins.unbounded_send(at).is_ok();
                let goes = async move { drop(tells.send(changing.goes(begins).await)) };
                cx.background_executor().spawn(goes).detach();
                Ok::<_, String>(told)
            });
            let (line, others) = match sent {
                Ok(Ok(told)) => {
                    while let Some(at) = begun.next().await {
                        if many == 1 {
                            continue;
                        }
                        let doing = if act == Act::Restart { "Restarting" } else { "Deleting" };
                        let says = format!("{doing} {} of {many}…", at + 1);
                        if this.update_in(cx, |this, _, cx| this.say(says, cx)).is_err() {
                            return;
                        }
                    }
                    match told.await {
                        Ok(became) => {
                            let is_done = matches!(&became[..], [(_, Outcome::Done(_))]);
                            if let Some(place) = applied.filter(|_| is_done) {
                                let _ = this.update(cx, |it, cx| it.was_applied(&place, cx));
                            }
                            let (mut line, others) = summed(act, &became, &context);
                            if let Some(place) = rolls.filter(|_| is_done) {
                                let more = this
                                    .update(cx, |it, cx| it.follows_after(&context, &place, cx));
                                line += &more.unwrap_or_default();
                            }
                            (line, others)
                        }
                        Err(_) => (NOT_SAID.into(), Vec::new()),
                    }
                }
                Ok(Err(why)) => (why, Vec::new()),
                Err(_) => return,
            };
            let _ = this.update_in(cx, |this, window, cx| {
                this.changing = None;
                this.became(line, others, window, cx);
            });
        }));
    }

    /// Said on the page, and over the window where the page isn't on screen or has stopped.
    /// Of several, each of the `others` that weren't done is said with why.
    fn became(
        &mut self,
        line: String,
        others: Vec<String>,
        window: &mut Window,
        cx: &mut Cx<Self>,
    ) {
        let all = |some: &[String]| [std::slice::from_ref(&line), some].concat().join("\n");
        let brief = match others.len() {
            0..=FEW => all(&others),
            many => all(&others[..FEW]) + &format!("\n…and {} more.", many - FEW),
        };
        if !self.is_shown || self.looks.is_none() {
            let words = brief.clone().into();
            let corner = Corner { title: "Kubernetes".into(), words, open: None };
            let _ = self.window.update(cx, |it, cx| {
                it.show_corner(corner, |_, _, _| (), window, cx);
            });
        }
        let is_free = self.over.is_none() && self.looks.is_some();
        let words = if others.len() > FEW && !is_free { all(&others) } else { brief };
        if others.len() > FEW && is_free {
            self.over = Some(Over::Left { title: line, lines: others });
        }
        self.say(words, cx);
        // An open object is followed; one whose follow failed is read again.
        self.read_again(cx);
    }
}
