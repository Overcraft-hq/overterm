//! A file's objects as one change: each is tried by a dry run, shown, and applied after one
//! yes for all of them, by the same requests as an [edited text](crate::change::Edited).
//!
//! What would need another's values to be read, or takes others with it, is left out and
//! said, as it is where one object is edited. All that is read first are the lists of what
//! each named version serves, and the objects themselves.

use std::collections::HashMap;
use std::collections::hash_map::Entry;

use futures::future;
use overterm_kube_detail::docs::Named;
use overterm_kube_detail::object::Place;
use overterm_kube_detail::yaml::file::{Written, made, objects};
use overterm_kube_gitops::tracking::Identity;
use overterm_kube_rows::ask::Ask;
use overterm_kube_rows::discovery::{Served, in_version};
use overterm_kube_rows::kind::escaped;
use overterm_kube_rows::slots::For;
use overterm_kube_rows::status::Status;
use serde_json::Value;

use super::Ways;
use super::changes::TOGETHER;
use crate::change::{
    Access, Act, Asked, Change, Manifest, May, Object, READ_ONLY, Text, Tried, Untried, apply,
    managers, said, spoken,
};
use crate::{Context, Only};

/// The longest list of what one version serves.
const LONGEST: usize = 8 << 20;

/// What became of one object of a file when it was tried.
#[derive(Clone, Debug)]
pub struct Trial {
    /// `deployment shop/cart`.
    pub object: String,
    pub fate: Fate,
}

#[derive(Clone, Debug)]
pub enum Fate {
    Tried(Box<Tried>),
    /// It isn't applied from here, and the others may be: why.
    Left(String),
    /// What it needs is made by another object of the file, and isn't there yet.
    Waits(String),
    /// Nothing of the file is applied before this is put right.
    Failed(String),
}

impl Trial {
    /// Whether the server would change something for it.
    pub fn changes(&self) -> bool {
        use overterm_kube_detail::history::compare::Change as Of;
        let Fate::Tried(it) = &self.fate else { return false };
        it.lines.iter().any(|it| matches!(it.change, Of::Added | Of::Removed))
    }
}

/// One of them on its way to that.
struct One {
    written: Written,
    object: String,
    place: Option<Place>,
    live: Option<(Value, Object)>,
    came: Option<Fate>,
}

impl One {
    fn is_open(&self) -> bool {
        self.came.is_none()
    }

    fn fails(&mut self, why: String) {
        self.came = Some(Fate::Failed(why));
    }
}

/// What a version of a group serves, or why that isn't known; `Ok(None)`: there is none.
type Version = Result<Option<Vec<Served>>, String>;

impl Ways {
    /// Has the server say what would become of each object that `text` has, where one without
    /// a namespace goes to `namespace`. Nothing is changed by that. In the file's order.
    pub fn tries_all(
        &self,
        context: &Context,
        namespace: &str,
        text: String,
    ) -> impl Future<Output = Result<Vec<Trial>, String>> + Send + 'static {
        let (ways, context, namespace) = (self.clone(), context.clone(), namespace.to_owned());
        async move { ways.tries_each(&context, &namespace, &text, false).await }
    }

    /// The same; with `is_new` none of them may be there, and one that is isn't read.
    async fn tries_each(
        &self,
        context: &Context,
        namespace: &str,
        text: &str,
        is_new: bool,
    ) -> Result<Vec<Trial>, String> {
        if !context.is_writable() {
            return Err(READ_ONLY.into());
        }
        let one = |written: Written| {
            let object = format!("{} {}", written.kind.kind, written.name);
            One { written, object, place: None, live: None, came: None }
        };
        let mut all: Vec<_> = objects(text)?.into_iter().map(one).collect();
        self.places(context, namespace, is_new, &mut all).await?;
        // It is connected by now, and a question is of this time of it.
        let since = self.lock().rules.since(&context.name);
        self.still(context, since)?;
        match is_new {
            true => self.absent(context, &mut all).await,
            false => self.lives(context, &mut all).await,
        }
        let notes = self.may_apply(context, &mut all).await;
        self.dries(context, since, notes, &mut all).await?;
        let trial = |it: One| {
            let nothing = || Fate::Failed("Nobody knows what would become of it.".into());
            Trial { object: it.object, fate: it.came.unwrap_or_else(nothing) }
        };
        Ok(all.into_iter().map(trial).collect())
    }

    /// The same of a text that makes one object of the kind that is `served`, where there is
    /// none of its name: one that is there is left as it is, and said.
    pub fn tries_new(
        &self,
        context: &Context,
        served: &Served,
        namespace: &str,
        text: String,
    ) -> impl Future<Output = Result<Tried, Untried>> + Send + 'static {
        let (ways, context, namespace) = (self.clone(), context.clone(), namespace.to_owned());
        let refused = Act::refused_new(served, &context);
        let (kind, title) = (served.kind.clone(), served.name.clone());
        async move {
            if let Some(why) = refused {
                return Err(why.into());
            }
            let all = objects(&text)?;
            let is_one = |it: &Written| it.kind.group == kind.group && it.kind.kind == title;
            let [one] = &all[..] else {
                return Err(format!("The text has to be one {title}, and no more than one.").into());
            };
            if !is_one(one) {
                let is = &one.kind.kind;
                return Err(format!("The text is a {is}: only a {title} is made here.").into());
            }
            let trial = ways.tries_each(&context, &namespace, &text, true).await?.pop();
            match trial.map(|it| it.fate) {
                Some(Fate::Tried(it)) => Ok(*it),
                Some(Fate::Failed(why) | Fate::Left(why) | Fate::Waits(why)) => Err(why.into()),
                None => Err("Nobody knows what would become of it.".to_owned().into()),
            }
        }
    }

    /// Which kind each is there, and where it goes.
    async fn places(
        &self,
        context: &Context,
        namespace: &str,
        is_new: bool,
        all: &mut [One],
    ) -> Result<(), String> {
        let mut versions = HashMap::<(String, String), Version>::new();
        for it in all.iter() {
            let kind = &it.written.kind;
            let of = (kind.group.clone(), kind.version.clone());
            if let Entry::Vacant(place) = versions.entry(of) {
                place.insert(self.version(context, kind).await);
            }
        }
        let defined: Vec<(String, String)> = all
            .iter()
            .filter_map(|it| it.written.defines())
            .map(|it| (it.0.to_owned(), it.1.to_owned()))
            .collect();
        for it in all {
            let kind = it.written.kind.clone();
            let version = &versions[&(kind.group.clone(), kind.version.clone())];
            let is_it = |of: &&Served| of.name == kind.kind;
            let served = match version {
                // The cluster isn't reached: that is so for all of them.
                Err(why) => return Err(why.clone()),
                Ok(served) => served.iter().flatten().find(is_it),
            };
            let Some(served) = served else {
                let of = (kind.group.clone(), kind.kind.clone());
                it.came = Some(match defined.contains(&of) {
                    true => Fate::Waits(format!(
                        "{} is defined in this file, and isn't served yet: apply the rest, then \
                         this once more.",
                        kind.kind
                    )),
                    false => Fate::Failed(format!(
                        "{} serves no {} at {}.",
                        context.title(),
                        kind.kind,
                        kind.api_version()
                    )),
                });
                continue;
            };
            let namespace = it.written.namespace.as_deref().unwrap_or(namespace);
            let place =
                Place::new(served.kind.clone(), &served.name, Some(namespace), &it.written.name);
            it.object = spoken(&place);
            let refused = match is_new {
                true => Act::refused_new(served, context),
                false => Act::Apply.refused(served, context),
            };
            it.came = refused.map(Fate::Left);
            it.place = Some(place);
        }
        Ok(())
    }

    async fn version(&self, context: &Context, kind: &Named) -> Version {
        let version = escaped(&kind.version);
        let path = match &*kind.group {
            "" => format!("/api/{version}"),
            group => format!("/apis/{}/{version}", escaped(group)),
        };
        let what = format!("What {} serves", kind.api_version());
        let ask = Ask { path, accept: "application/json" };
        let answer = self.get_at_most(LONGEST, context, For::Asked, ask).await;
        let answer = answer.map_err(|why| why.said(&context.name))?;
        match answer.code {
            200 => match in_version(&answer.body) {
                Ok(served) => Ok(Some(served)),
                Err(_) => Err(format!("{what} can't be read.")),
            },
            404 => Ok(None),
            code => {
                let retry = answer.retry_after.as_deref();
                let status = Status::of_answer(code, retry, &answer.body);
                Err(format!("{what} couldn't be read: {}.", said(&status)))
            }
        }
    }

    /// Whether each is free to be made. One that is there is left as it is, and nothing of
    /// it is asked for but its metadata: a ConfigMap is its values.
    async fn absent(&self, context: &Context, all: &mut [One]) {
        for it in all.iter_mut().filter(|it| it.is_open()) {
            let Some(place) = &it.place else { continue };
            let why = match self.look(context, place).await {
                Ok(None) => continue,
                Ok(Some(_)) => {
                    "is there already, and isn't touched: give this one another name.".to_owned()
                }
                Err(why) => {
                    format!("isn't made, as it couldn't be read whether it is there: {why}")
                }
            };
            it.fails(format!("{} {why}", spoken(place)));
        }
    }

    /// Each as it is there now.
    async fn lives(&self, context: &Context, all: &mut [One]) {
        for some in all.chunks_mut(TOGETHER) {
            let looks = some.iter().map(async |it| match (&it.place, it.is_open()) {
                (Some(place), true) => self.whole_if_there(context, place).await,
                _ => Ok(None),
            });
            let looked = future::join_all(looks).await;
            for (it, looked) in some.iter_mut().zip(looked) {
                match looked {
                    Ok(live) => it.live = live,
                    Err(why) => it.fails(why),
                }
            }
        }
    }

    /// Whether this person may, and what they are told where nobody knows. Who applies one
    /// that isn't there makes it.
    async fn may_apply(&self, context: &Context, all: &mut [One]) -> Vec<Option<String>> {
        let mut asks = Vec::<(usize, Access, Place)>::new();
        for (at, it) in all.iter().enumerate().filter(|it| it.1.is_open()) {
            let Some(place) = &it.place else { continue };
            asks.push((at, Act::Apply.access(place), place.clone()));
            if it.live.is_none() {
                asks.push((at, Act::Create.access(place), place.clone()));
            }
        }
        let pairs: Vec<_> = asks.iter().map(|it| (it.1.clone(), it.2.clone())).collect();
        let mut notes = vec![None; all.len()];
        for ((at, access, place), may) in asks.iter().zip(self.reviews_of(context, &pairs).await) {
            match may {
                May::No(why) => all[*at].fails(access.refused(place, why.as_deref())),
                may => notes[*at] = notes[*at].take().or(may.note(access)),
            }
        }
        notes
    }

    /// The trials, one after another by one way for all of them.
    async fn dries(
        &self,
        context: &Context,
        since: Option<u64>,
        notes: Vec<Option<String>>,
        all: &mut [One],
    ) -> Result<(), String> {
        let mut asked = Vec::<(usize, Asked, Option<Value>)>::new();
        for (at, (it, note)) in all.iter_mut().zip(notes).enumerate() {
            let Some(place) = it.place.clone().filter(|_| it.is_open()) else { continue };
            let (live, object) = it.live.take().unzip();
            let manifest = match it.written.manifest(place.namespace.as_deref(), live.as_ref()) {
                Ok(manifest) => manifest,
                Err(why) => {
                    it.fails(why);
                    continue;
                }
            };
            let text = if live.is_some() { Text::File } else { Text::New };
            let one = Asked {
                context: context.clone(),
                since,
                place,
                change: Change::Apply { forced: false },
                object: object.unwrap_or_default(),
                note,
                manifest: Manifest(manifest.to_string().into_bytes()),
                makes: None,
                tells: Vec::new(),
                text,
                resized: Vec::new(),
                sources: Vec::new(),
            };
            asked.push((at, one, live));
        }
        let new: Vec<_> = asked.iter().filter(|it| it.1.is_new()).map(|it| it.1.place()).collect();
        let is_namespace = |it: &&&Place| it.is("", "namespaces");
        let namespaces: Vec<_> =
            new.iter().filter(is_namespace).map(|it| it.name.clone()).collect();
        let dry = |it: &Asked| apply(it.place.path(), &it.manifest, false, true);
        let mut requests = asked.iter().map(|it| dry(&it.1));
        let Some(first) = requests.next() else { return Ok(()) };
        let others: Vec<_> = requests.collect();
        let way = self.alone(context, Only::of(&first, &others)).await;
        let way = way.map_err(|problem| problem.said(&context.name))?;
        for (at, mut asked, live) in asked {
            self.still(context, since)?;
            let waits = asked.place.namespace.as_ref().filter(|it| namespaces.contains(it));
            let waits = waits.filter(|_| asked.is_new()).cloned();
            all[at].came = Some(match self.dry(way.as_ref(), &mut asked).await {
                Ok((then, taken)) => tried(asked, live.as_ref(), &then, &taken),
                Err(Untried::Moved) => Fate::Failed(format!(
                    "{} changes just now: try it again.",
                    spoken(&asked.place)
                )),
                Err(Untried::NoPlace(_)) if waits.is_some() => Fate::Waits(format!(
                    "Its namespace {} is made by this file, and isn't there yet: apply the rest, \
                     then this once more.",
                    waits.unwrap_or_default()
                )),
                Err(Untried::Why(why) | Untried::NoPlace(why)) => Fate::Failed(why),
            });
        }
        way.close();
        Ok(())
    }
}

fn tried(mut asked: Asked, live: Option<&Value>, then: &Value, taken: &[String]) -> Fate {
    let Some(live) = live else {
        return Fate::Tried(Box::new(Tried { lines: made(then), asked }));
    };
    if then["metadata"]["uid"].as_str() != Some(&*asked.object.uid) {
        return Fate::Failed(asked.replaced());
    }
    let place = &asked.place;
    let on = Identity {
        group: &place.kind.group,
        kind: &place.title,
        namespace: place.namespace.as_deref(),
        name: &place.name,
    };
    let mut tells = managers(live, &on);
    tells.extend(asked.takes(taken));
    asked.tells = tells;
    let lines = overterm_kube_detail::yaml::edit::difference(live, then);
    Fate::Tried(Box::new(Tried { lines, asked }))
}

#[cfg(test)]
mod tests;
