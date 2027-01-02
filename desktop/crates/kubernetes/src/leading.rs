//! What leads from an object to another part of the app: a database to its page's form, an
//! Ingress to a browser, a container to this computer's Docker.
//!
//! One GET of the object, never of a Secret or a ConfigMap. No password goes along: the
//! person types it in the form.

use gpui::{App, Context as Cx, Window};
use overterm_database::guess::Guess;
use overterm_database::origin::PodOwner;
use overterm_kube::Context;
use overterm_kube::forward::{Target, To, free_port};
use overterm_kube_detail::database::{self, Read, SPOKEN};
use overterm_kube_detail::object::Place;
use overterm_kube_detail::outside::{Container, addresses, containers};
use overterm_window::Confirmation;

use crate::changing::{BUSY, OFF, ONE};
use crate::forwarding::{Begins, Then};
use crate::forwards::{Goes, Wanted};
use crate::page::{Over, Page};
use crate::panel::Typed;
use crate::picker::Picker;

const NO_POD: &str = "Only a pod, a Deployment or a StatefulSet runs a database.";
const NO_CONTAINER: &str = "Only a pod or what makes pods runs a container.";
const NO_DATABASES: &str = "The Database page is off in Settings ▸ Database.";
const NO_DOCKER: &str = "The Docker page is off in Settings ▸ Docker.";
const NO_ADDRESS: &str = "It names no host, and no controller gave it an address.";
const MOVED: &str = "Nothing was opened: the page went elsewhere while it was read.";

/// What is done with a container's image on this computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Here {
    /// It is run, by a line that the person runs.
    Runs,
    /// Docker's page shows what is known to be wrong with it.
    Scans,
}

impl Here {
    pub const ALL: [Self; 2] = [Self::Runs, Self::Scans];

    pub fn title(self) -> &'static str {
        match self {
            Self::Runs => "Run Locally on Docker…",
            Self::Scans => "Scan Image on Docker",
        }
    }
}

/// Whether an object is, or makes, pods.
pub fn has_containers(place: &Place) -> bool {
    let workloads = ["deployments", "statefulsets", "daemonsets", "replicasets"];
    place.is_pod()
        || workloads.iter().any(|it| place.is("apps", it))
        || place.is("batch", "jobs")
        || place.is("batch", "cronjobs")
}

pub fn is_ingress(place: &Place) -> bool {
    place.is("networking.k8s.io", "ingresses")
}

impl Page {
    pub fn why_no_database(&self, places: &[Place], cx: &App) -> Option<String> {
        if !self.clusters.read(cx).options().has_databases {
            return Some(NO_DATABASES.into());
        }
        match places {
            [one] if Target::of(one).is_none_or(|it| !it.runs_pods()) => Some(NO_POD.into()),
            _ => self.why_not_forward(places, cx),
        }
    }

    pub fn why_not_here(&self, places: &[Place], cx: &App) -> Option<&'static str> {
        match places {
            [one] if !has_containers(one) => Some(NO_CONTAINER),
            [_] if !self.clusters.read(cx).options().has_docker => Some(NO_DOCKER),
            [_] => None,
            _ => Some(ONE),
        }
    }

    /// The chosen object, read once; then `does` with it, where the page is still there.
    pub fn with_object(
        &mut self,
        place: Place,
        window: &mut Window,
        cx: &mut Cx<Self>,
        does: impl FnOnce(&mut Self, Context, serde_json::Value, &mut Window, &mut Cx<Self>) + 'static,
    ) {
        if self.changing.is_some() {
            return self.say(BUSY, cx);
        }
        let ways = self.clusters.read(cx).ways().cloned();
        let (Some(looks), Some(ways)) = (&self.looks, ways) else { return self.say(OFF, cx) };
        let context = looks.context.clone();
        let reads = cx.background_executor().spawn(ways.leads_from(&context, &place));
        self.say(format!("Reading {}…", place.name), cx);
        self.changing = Some(cx.spawn_in(window, async move |this, cx| {
            let read = reads.await;
            let _ = this.update_in(cx, |this, window, cx| {
                (this.changing, this.says) = (None, None);
                cx.notify();
                match read {
                    Ok(_) if !this.is_still(&context) => this.say(MOVED, cx),
                    Ok(object) => does(this, context, object, window, cx),
                    Err(why) => this.say(why, cx),
                }
            });
        }));
    }

    /// `d`: a forward to the database that a pod runs, and the form of a connection by it.
    pub fn connects(&mut self, places: Vec<Place>, window: &mut Window, cx: &mut Cx<Self>) {
        if let Some(why) = self.why_no_database(&places, cx) {
            return self.say(why, cx);
        }
        let Some(place) = places.into_iter().next() else { return };
        let Some(target) = Target::of(&place) else { return };
        self.with_object(place, window, cx, move |this, context, object, window, cx| {
            let Some(found) = database::detect(database::pod_like(&object)) else {
                let why = format!("{target} runs no database the Database page knows: {SPOKEN}.");
                return this.say(why, cx);
            };
            let of = match (target.to, database::controller(&object)) {
                (To::Pod, Some((PodOwner::Deployment, name))) => name,
                (To::Pod, Some((PodOwner::Statefulset, set))) => {
                    return this.connects_to(
                        found,
                        target,
                        (PodOwner::Statefulset, set),
                        context,
                        window,
                        cx,
                    );
                }
                (to, _) => {
                    let owner = match to {
                        To::Deployment => PodOwner::Deployment,
                        To::StatefulSet => PodOwner::Statefulset,
                        To::Service => PodOwner::Service,
                        To::Pod => PodOwner::Pod,
                    };
                    let name = target.name.clone();
                    return this.connects_to(found, target, (owner, name), context, window, cx);
                }
            };
            // Its pods come and go by other names. Something else than a Deployment may have
            // made the ReplicaSet, and then the pod is all there is.
            let Some(ways) = this.clusters.read(cx).ways().cloned() else {
                return this.say(OFF, cx);
            };
            let deployment = Target { to: To::Deployment, name: of, ..target.clone() };
            let reads = ways.leads_from(&context, &deployment.place());
            let reads = cx.background_executor().spawn(reads);
            this.changing = Some(cx.spawn_in(window, async move |this, cx| {
                let is_there = reads.await.is_ok();
                let _ = this.update_in(cx, |this, window, cx| {
                    this.changing = None;
                    if !this.is_still(&context) {
                        return this.say(MOVED, cx);
                    }
                    let (owner, target) = match is_there {
                        true => (PodOwner::Deployment, deployment),
                        false => (PodOwner::Pod, target),
                    };
                    let name = target.name.clone();
                    this.connects_to(found, target, (owner, name), context, window, cx);
                });
            }));
        });
    }

    /// `owner`: what a saved connection remembers of it.
    fn connects_to(
        &mut self,
        found: database::Target,
        target: Target,
        (owner, of): (PodOwner, String),
        context: Context,
        window: &mut Window,
        cx: &mut Cx<Self>,
    ) {
        let Ok(remote) = u16::try_from(found.port) else { return self.say(NO_POD, cx) };
        let guess = move |local: u16| {
            let (name, namespace) = (&target.name, &target.namespace);
            let pod = (target.to == To::Pod).then_some(name.as_str());
            let origin = database::origin(&context.name, namespace, (owner, &of), pod, found.port);
            let (read, near) = (Read::default(), local.into());
            let mut it = database::connection(&found, name, &context.name, namespace, near, &read);
            it.note = Some(note(&found, local));
            it.connection.origin = Some(origin);
            (it, context, target)
        };
        self.connects_by(remote, guess, window, cx);
    }

    fn connects_by(
        &mut self,
        remote: u16,
        guess: impl FnOnce(u16) -> (Guess, Context, Target) + 'static,
        window: &mut Window,
        cx: &mut Cx<Self>,
    ) {
        let taken = self.clusters.read(cx).taken_ports();
        let wanted = Some(remote).filter(|it| *it >= 1024);
        let finds = cx.background_executor().spawn(async move { free_port(wanted, &taken) });
        self.changing = Some(cx.spawn_in(window, async move |this, cx| {
            let found = finds.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.changing = None;
                let Some(local) = found else { return this.say(crate::forwarding::NO_FREE, cx) };
                let (guess, context, target) = guess(local);
                // One that leads there already does.
                let goes = this.clusters.read(cx).goes_to(&context.name, &target, remote);
                if let Some(local) = goes {
                    let mut guess = guess;
                    let was = guess.connection.port.replace(local.into());
                    let was = was.map(|it| format!(":{it}")).unwrap_or_default();
                    guess.note = guess.note.map(|it| it.replacen(&was, &format!(":{local}"), 1));
                    return this.opens(Typed::Database(Box::new(guess)), cx);
                }
                let goes = Goes { target, remote, local, is_https: false };
                let begins = Begins::New(Then::Connects(Box::new(guess)));
                this.forwards_to(Wanted { context, goes }, begins, None, window, cx);
            });
        }));
    }

    /// `o` on an Ingress: its own front door, by no forward.
    pub fn open_ingress(&mut self, place: Place, window: &mut Window, cx: &mut Cx<Self>) {
        self.with_object(place, window, cx, |this, _, object, _, cx| {
            let all = addresses(&object);
            let Some(first) = all.first() else { return this.say(NO_ADDRESS, cx) };
            this.say(
                match all.len() {
                    1 => first.clone(),
                    many => format!("{first}, the first of {many}: its page has them all"),
                },
                cx,
            );
            this.opens(Typed::Address(first.clone()), cx);
        });
    }

    /// A container of it on this computer's Docker: of several the person says which.
    pub fn here(&mut self, what: Here, places: &[Place], window: &mut Window, cx: &mut Cx<Self>) {
        if let Some(why) = self.why_not_here(places, cx) {
            return self.say(why, cx);
        }
        let Some(place) = places.first().cloned() else { return };
        let name = place.name.clone();
        self.with_object(place, window, cx, move |this, _, object, window, cx| {
            let mut all = containers(&object);
            if all.len() < 2 {
                let why = || format!("{name} has no container with an image.");
                return match all.pop() {
                    Some(it) => this.container_here(what, it, window, cx),
                    None => this.say(why(), cx),
                };
            }
            let (field, _hears) = this.asks("Which container?", window, cx);
            this.over = Some(Over::Picker { picker: Picker::images(what, all), field, _hears });
            cx.notify();
        });
    }

    pub fn container_here(
        &mut self,
        what: Here,
        it: Container,
        window: &mut Window,
        cx: &mut Cx<Self>,
    ) {
        if what == Here::Scans {
            return self.opens(Typed::Image { name: it.image, digest: it.digest }, cx);
        }
        let mut lines = vec![
            format!("{} is pulled, if it isn't here, and runs until you stop it.", it.image).into(),
            "Its ports are open to this computer alone.".into(),
        ];
        lines.extend(it.notes.into_iter().map(Into::into));
        let asks = Confirmation {
            title: format!("Run {} on this computer's Docker?", it.name).into(),
            lines,
            button: "Type It in a Tab".into(),
            ..Confirmation::default()
        };
        let page = cx.weak_entity();
        let answered = move |yes: bool, _: &mut Window, cx: &mut App| {
            if yes {
                let typed = Typed::Program { program: "docker", words: it.runs };
                let _ = page.update(cx, |page, cx| page.opens(typed, cx));
            }
        };
        let _ = self.window.update(cx, |it, cx| it.confirm(asks, answered, window, cx));
    }

    /// Somewhere else in the window, once that is done with what it is at.
    pub fn opens(&self, typed: Typed, cx: &mut Cx<Self>) {
        let (own, workspace, types) = (self.own, self.window.clone(), self.types.clone());
        cx.defer(move |cx| {
            let _ = own.update(cx, |_, window, cx| {
                let _ = workspace.update(cx, |it, cx| types(it, typed, window, cx));
            });
        });
    }
}

/// What the form says over itself.
fn note(found: &database::Target, local: u16) -> String {
    let by = format!(
        "It goes by the port forward on :{local}, which is started again as you connect once \
         this is saved."
    );
    let wants = found.wants();
    let held: Vec<_> = wants.iter().map(|it| format!("Secret {}", it.said())).collect();
    match (held.is_empty(), found.password.is_empty() && found.root_password.is_empty()) {
        (false, _) => format!("{by} Not read, type what it needs: {}.", held.join(", ")),
        (true, false) => format!("{by} The pod's own settings have its password: type it here."),
        (true, true) => by,
    }
}
