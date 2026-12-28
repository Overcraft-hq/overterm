//! What a person changes in a cluster from the page: one object, one question, one request.
//!
//! What may be, what is sent and what an answer means is [`overterm_kube::change`]'s. Here is
//! which object is meant, the question, and the one place where a yes is one.

use futures::channel::oneshot;
use gpui::{Context as Cx, SharedString, Window};
use overterm_kube::change::{
    Act, Asked, Change, MOST_REPLICAS, NO_NUMBER, NOT_COUNTED, Outcome, Replicas, Wish, spoken,
};
use overterm_kube_detail::object::Place;
use overterm_kube_rows::discovery::Served;
use overterm_kube_rows::row::Id;
use overterm_resource_list::chosen_names;
use overterm_window::{Confirmation, Corner};

use crate::kubectl;
use crate::page::{Over, Page, Shows};

const BUSY: &str = "One change at a time: the one before isn't over.";
pub const ONE: &str = "Several are selected: this is done to one object at a time.";
const NOT_ASKED: &str = "Nothing was changed: the page went elsewhere while it was checked.";
const OFF: &str = "The clusters are off now: nothing was changed.";
const WRITTEN: &str = "A kubeconfig is being written just now: nothing was changed. Try it again.";
const NOT_SAID: &str = "It isn't known whether it was done: look at it again.";

impl Page {
    fn served(&self, place: &Place) -> Option<&Served> {
        let discovery = self.looks.as_ref()?.discovery.as_ref()?;
        discovery.kinds().iter().find(|it| it.kind == place.kind)
    }

    /// The object that a key is meant for: the open one, else the one that is selected.
    fn target(&self) -> Result<Place, &'static str> {
        if let Some(opened) = self.opened_detail() {
            return Ok(opened.place.clone());
        }
        if self.shows != Shows::List {
            return Err("Open the object first.");
        }
        match &chosen_names(self)[..] {
            [] => Err("Nothing is selected."),
            [one] => self.place_of_row(one).ok_or("It isn't served any more."),
            _ => Err(ONE),
        }
    }

    /// Why `act` isn't done to that object, as far as it is known without asking.
    pub fn why_not(&self, act: Act, place: &Place, cx: &gpui::App) -> Option<String> {
        let looks = self.looks.as_ref()?;
        let Some(served) = self.served(place) else {
            return Some("The cluster doesn't serve this kind any more.".into());
        };
        let known = || self.clusters.read(cx).ways()?.refused(&looks.context, act, place);
        act.refused(served, &looks.context).or_else(known)
    }

    /// The object that `act` may be done to, as far as it is known; it is said why not.
    fn may(&mut self, act: Act, cx: &mut Cx<Self>) -> Option<Place> {
        let place = match self.changing {
            Some(_) => Err(BUSY.to_owned()),
            None => self.target().map_err(|why| match act {
                // Nothing else is listed there.
                Act::Delete if self.shows == Shows::GitOps => NOT_COUNTED.to_owned(),
                _ => why.to_owned(),
            }),
        };
        let place = place.and_then(|place| match self.why_not(act, &place, cx) {
            Some(why) => Err(why),
            None => Ok(place),
        });
        place.map_err(|why| self.say(why, cx)).ok()
    }

    /// `=`: how many it is to have, with how many it has to begin with.
    pub fn open_scale(&mut self, window: &mut Window, cx: &mut Cx<Self>) {
        let Some(place) = self.may(Act::Scale, cx) else { return };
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
                field.update(cx, |it, cx| it.set_text(&has.to_string(), cx));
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
        self.wants_of(Wish::Scale(Replicas::To(many)), place, window, cx);
    }

    /// A key, or a press, that would do `wish`. Nothing is changed by it: when it is known
    /// that it may be done and to what, the person is asked.
    pub fn wants(&mut self, wish: Wish, window: &mut Window, cx: &mut Cx<Self>) {
        if let Some(place) = self.may(wish.act(), cx) {
            self.wants_of(wish, place, window, cx);
        }
    }

    fn wants_of(&mut self, wish: Wish, place: Place, window: &mut Window, cx: &mut Cx<Self>) {
        if self.changing.is_some() {
            return self.say(BUSY, cx);
        }
        let ways = self.clusters.read(cx).ways().cloned();
        let (Some(looks), Some(served), Some(ways)) = (&self.looks, self.served(&place), ways)
        else {
            return;
        };
        let asks = cx.background_executor().spawn(ways.asks(&looks.context, wish, served, &place));
        self.say(format!("Checking… {}", spoken(&place)), cx);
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

    fn asks_about(&mut self, asked: Asked, window: &mut Window, cx: &mut Cx<Self>) {
        let is_there = self.is_shown
            && self.looks.as_ref().is_some_and(|it| it.context.name == asked.context().name);
        let stands = self.window.read_with(cx, |it, cx| it.confirmation(cx).is_some());
        if !is_there || stands.unwrap_or(true) {
            return self.say(NOT_ASKED, cx);
        }
        self.says = None;
        cx.notify();
        let asks = self.question(&asked);
        let page = cx.weak_entity();
        let answered = move |yes: bool, window: &mut Window, cx: &mut gpui::App| {
            let _ = page.update(cx, |it, cx| match yes {
                true => it.does(asked, window, cx),
                false => it.say("Nothing was changed.", cx),
            });
        };
        let _ = self.window.update(cx, |it, cx| it.confirm(asks, answered, window, cx));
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
            Change::Delete => {
                let goes = "It is deleted in the background: what it owns goes after it.";
                let pod =
                    if place.is_pod() { " The pod stops after its grace period." } else { "" };
                (format!("Delete {object}?"), vec![format!("{goes}{pod}")], "Delete")
            }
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
        if asked.marked().is_argos() {
            let app = "whether selfHeal is on is in its Application";
            lines.push(format!("Argo CD deploys it and may undo this: {app}."));
        }
        lines.extend(asked.note().map(ToOwned::to_owned));
        lines.extend(self.equals(asked).map(|line| format!("Equals: {line}")));
        let is_grave = context.is_as_production();
        let production = if is_grave { "PRODUCTION · " } else { "" };
        let at = match &place.namespace {
            Some(namespace) => format!("namespace {namespace}"),
            None => "cluster-wide".into(),
        };
        let unclear = is_grave && !context.is_production();
        Confirmation {
            title: title.into(),
            scope: Some(format!("{production}{} · {at}", context.title()).into()),
            is_grave,
            note: unclear.then_some(
                "The class that is set for this context isn't one: it is taken for production."
                    .into(),
            ),
            lines: lines.into_iter().map(SharedString::from).collect(),
            typed: asked.wants_the_name().then(|| place.name.clone().into()),
            button: button.into(),
            is_destructive: asked.change().is_grave(),
            ..Confirmation::default()
        }
    }

    /// The `kubectl` that would do the same.
    fn equals(&self, asked: &Asked) -> Option<String> {
        let (place, context) = (asked.place(), &asked.context().name);
        let discovery = self.looks.as_ref()?.discovery.as_ref()?;
        let id = Id { namespace: place.namespace.as_deref(), name: &place.name };
        Some(kubectl::change(context, self.served(place)?, discovery, id, asked.change()))
    }

    /// **The one place where a yes is one**: the answer to the question, by a person.
    fn does(&mut self, asked: Asked, window: &mut Window, cx: &mut Cx<Self>) {
        if self.changing.is_some() {
            return self.say(BUSY, cx);
        }
        self.say(format!("On its way: {}…", spoken(asked.place())), cx);
        let confirmed = asked.person_said_yes();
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
            // A page that is closed by now sends nothing. What is sent goes on without it.
            let sent = this.update(cx, |this, cx| {
                let (tells, told) = oneshot::channel();
                let changing = ready?;
                this.say("Sent: waiting for the cluster's answer…", cx);
                let goes = async move { drop(tells.send(changing.goes().await)) };
                cx.background_executor().spawn(goes).detach();
                Ok::<_, String>(told)
            });
            let outcome = match sent {
                Ok(Ok(told)) => told.await.unwrap_or_else(|_| Outcome::Unknown(NOT_SAID.into())),
                Ok(Err(why)) => Outcome::Not(why),
                Err(_) => return,
            };
            let _ = this.update_in(cx, |this, window, cx| {
                this.changing = None;
                this.became(outcome, window, cx);
            });
        }));
    }

    /// Said on the page, and over the window where the page isn't on screen or has stopped.
    fn became(&mut self, outcome: Outcome, window: &mut Window, cx: &mut Cx<Self>) {
        let (Outcome::Done(words) | Outcome::Not(words) | Outcome::Unknown(words)) = outcome;
        if !self.is_shown || self.looks.is_none() {
            let words = words.clone().into();
            let corner = Corner { title: "Kubernetes".into(), words, open: None };
            let _ = self.window.update(cx, |it, cx| {
                it.show_corner(corner, |_, _, _| (), window, cx);
            });
        }
        self.say(words, cx);
        // An open object is followed; one whose follow failed is read again.
        self.read_again(cx);
    }
}
