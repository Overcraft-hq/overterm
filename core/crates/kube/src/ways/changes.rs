//! One change after a person's yes: the review before the question, what the question is
//! about, and the one request, each by a proxy of its own but for what is read. A yes to
//! several is as many requests, one after another by one proxy.
//!
//! These ways don't count among the others, which a page that follows its lists has all of:
//! there is one change at a time, and its proxy is there for a moment.

use std::collections::HashMap;
use std::time::Duration;

use futures::channel::oneshot;
use futures::future::{self, Either};
use futures::lock::OwnedMutexGuard;
use overterm_kube_detail::object::Place;
use overterm_kube_detail::yaml::edit as yaml;
use overterm_kube_detail::yaml::file::MOST;
use overterm_kube_gitops::object::{Key, Role};
use overterm_kube_gitops::tracking::Identity;
use overterm_kube_rows::ask::Ask;
use overterm_kube_rows::discovery::Served;
use overterm_kube_rows::kind::Kind;
use overterm_kube_rows::problem::{Answer as Whole, Problem, SignIn};
use overterm_kube_rows::slots::For;
use overterm_kube_rows::status::Status;
use overterm_net::{Error, Limits, Response};
use overterm_platform::process::Cancel;
use serde_json::Value;

use super::{GivesUp, Stand, Way, Ways};
use crate::change::{
    Access, Act, Asked, CHANGED_CONTEXT, Change, Confirmed, Deploys, Edited, GONE_CONTEXT, METADATA,
    Manifest, May, ONLY_METADATA, Object, Outcome, Request, SCALE, Several, Text, Tried, Untried,
    Wish, apply, cant_be_tried, conflicts, job, managers, said, spoken,
};
use crate::{Context, Only, told};

/// How long a change, or its review, may go unanswered.
const UNANSWERED: Duration = Duration::from_secs(30);
/// How long the rest of an answer may take once it began, and a look at what became of the
/// object.
const A_WHILE: Duration = Duration::from_secs(10);
/// The longest refusal, or review, that is read.
const LONGEST: usize = 256 << 10;
/// The longest metadata of one object.
const LONGEST_OBJECT: usize = 8 << 20;
/// How many of several are reviewed, or read, at a time.
pub(super) const TOGETHER: usize = 8;
/// For how long a review holds.
const HOLDS: Duration = Duration::from_secs(60);

/// What the reviews said lately.
#[derive(Debug, Default)]
pub(super) struct Reviews(HashMap<Of, (May, Duration)>);

/// Of a context, what is to be done to which object.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Of(String, Access, Option<String>, String);

impl Of {
    fn new(context: &Context, access: Access, place: &Place) -> Self {
        Self(context.name.clone(), access, place.namespace.clone(), place.name.clone())
    }
}

impl Reviews {
    fn known(&self, of: &Of, now: Duration) -> Option<&May> {
        self.0.get(of).filter(|it| now < it.1 + HOLDS).map(|it| &it.0)
    }

    /// Those that hold no more go with it, so there are never many.
    fn keep(&mut self, of: Of, may: &May, now: Duration) {
        self.0.retain(|_, it| now < it.1 + HOLDS);
        // Another try may be answered.
        if !matches!(may, May::Unsaid(_)) {
            self.0.insert(of, (may.clone(), now));
        }
    }

    pub fn forget(&mut self, contexts: &[String]) {
        self.0.retain(|of, _| !contexts.contains(&of.0));
    }
}

/// What a person said yes to, when its turn has come and its way is open: all but sent.
/// Nothing is sent by one that is dropped.
#[must_use = "nothing is sent before it goes"]
pub struct Changing {
    ways: Ways,
    all: Vec<(Asked, Request)>,
    way: Box<dyn Way>,
    turn: OwnedMutexGuard<()>,
}

fn is_source(kind: &Kind) -> bool {
    Role::of_kind(kind).is_some_and(Role::is_source)
}

/// What a request came to.
pub(super) enum Came {
    /// With the answer's body, where that was wanted.
    Success(Vec<u8>),
    Refused(Status),
    /// It never got to the cluster, and why.
    NotSent(String),
    /// It may have been done, and nobody says so.
    Lost(String),
}

/// Ends what opens when it isn't waited for any more.
pub(super) struct Waits(pub(super) Option<Cancel>);

impl Drop for Waits {
    fn drop(&mut self) {
        if let Some(cancel) = &self.0 {
            cancel.cancel();
        }
    }
}

impl Ways {
    /// Why a review said lately that this person may not.
    pub fn refused(&self, context: &Context, act: Act, place: &Place) -> Option<String> {
        self.refused_access(context, &act.access(place), place)
    }

    pub(super) fn refused_access(
        &self,
        context: &Context,
        access: &Access,
        place: &Place,
    ) -> Option<String> {
        let (now, all) = (self.now(), self.lock());
        match all.reviews.known(&Of::new(context, access.clone(), place), now)? {
            May::No(why) => Some(access.refused(place, why.as_deref())),
            _ => None,
        }
    }

    /// Whether somebody changes something now: the next one waits until that is over.
    pub fn is_changing(&self) -> bool {
        self.0.turn.try_lock().is_none()
    }

    /// How many replicas an object is to have now.
    pub fn replicas(
        &self,
        context: &Context,
        place: &Place,
    ) -> impl Future<Output = Result<u32, String>> + Send + 'static {
        let (ways, context, place) = (self.clone(), context.clone(), place.clone());
        let since = self.lock().rules.since(&context.name);
        async move {
            ways.still(&context, since)?;
            let name = spoken(&place);
            match ways.counted(&context, &place).await {
                Ok(Some(Object { scale: Some((_, many)), .. })) => Ok(many),
                Ok(_) => Err(format!("{name} isn't there any more: nothing to scale.")),
                Err(why) => Err(format!("Couldn't read {name}: {why}")),
            }
        }
    }

    /// Everything before the question: whether `wish` may be done, by the settings and by the
    /// cluster, and which object `place` is now. Or why nobody is to be asked.
    pub fn asks(
        &self,
        context: &Context,
        wish: Wish,
        served: &Served,
        place: &Place,
    ) -> impl Future<Output = Result<Asked, String>> + Send + 'static {
        self.asks_among(context, wish, served, place, &[])
    }

    /// The same, where what the cluster serves besides is known: what one of Flux's objects
    /// would go on with is in another one.
    pub fn asks_among(
        &self,
        context: &Context,
        wish: Wish,
        served: &Served,
        place: &Place,
        all: &[Served],
    ) -> impl Future<Output = Result<Asked, String>> + Send + 'static {
        let sources = all.iter().map(|it| &it.kind).filter(|it| is_source(it));
        let sources: Vec<Kind> = sources.cloned().collect();
        let (ways, context, place) = (self.clone(), context.clone(), place.clone());
        let act = wish.act();
        let refused = act.refused(served, &context);
        let since = self.lock().rules.since(&context.name);
        async move {
            if let Some(why) = refused {
                return Err(why);
            }
            ways.still(&context, since)?;
            let access = act.access(&place);
            let may = ways.reviews(&context, &access, std::slice::from_ref(&place)).await.pop();
            let note = match may {
                Some(May::No(why)) => return Err(access.refused(&place, why.as_deref())),
                may => may.and_then(|it| it.note(&access)),
            };
            let looked = match act {
                Act::Pause | Act::Cordon | Act::Steer(_) => ways.held(&context, &place).await,
                _ => ways.look(&context, &place).await,
            };
            // Who may make one needn't be able to look for it.
            let mut note = note;
            let looked = match looked {
                Ok(Some(_)) if act == Act::Create => {
                    let object = spoken(&place);
                    return Err(format!("{object} is there already: nothing to create."));
                }
                Ok(None) if act == Act::Create => Ok(Some(Object::default())),
                Err(why) if act == Act::Create => {
                    note.get_or_insert(format!(
                        "Whether it is there already couldn't be read: {why}"
                    ));
                    Ok(Some(Object::default()))
                }
                looked => looked,
            };
            let object = match looked {
                Ok(Some(object)) if act == Act::Scale => {
                    match ways.counted(&context, &place).await {
                        // Its marks aren't in what says how many there are.
                        Ok(Some(counted)) if counted.uid == object.uid => {
                            Object { scale: counted.scale, ..object }
                        }
                        Ok(_) => {
                            return Err(format!(
                                "{} changes just now: look again.",
                                spoken(&place)
                            ));
                        }
                        Err(why) => return Err(format!("Couldn't read {}: {why}", spoken(&place))),
                    }
                }
                Ok(Some(object)) => object,
                Ok(None) => {
                    let object = spoken(&place);
                    return Err(format!(
                        "{object} isn't there any more: nothing to {}.",
                        act.word()
                    ));
                }
                Err(why) => return Err(format!("Couldn't read {}: {why}", spoken(&place))),
            };
            let change = wish.of(&place, &object)?;
            let (manifest, makes) = match change {
                Change::Trigger => {
                    let (name, manifest) = ways.copied(&context, &place, &object).await?;
                    (manifest, Some(name))
                }
                _ => (Manifest::default(), None),
            };
            let (tells, resized, text) = (Vec::new(), Vec::new(), Text::default());
            let mut asked = Asked {
                context,
                since,
                place,
                change,
                object,
                note,
                manifest,
                makes,
                tells,
                text,
                resized,
                sources: Vec::new(),
            };
            if asked.resumes()
                && let Some(deploys) = &mut asked.object.deploys
            {
                deploys.next = Some(ways.next(&asked.context, deploys.source(), &sources).await);
                asked.tells.extend(deploys.resumes());
                asked.sources = sources;
            }
            Ok(asked)
        }
    }

    /// What Flux would apply next: the revision that `source` has now, or why nobody knows.
    async fn next(
        &self,
        context: &Context,
        source: Option<Key>,
        served: &[Kind],
    ) -> Result<String, String> {
        let source = source.ok_or("it names no source that can be read")?;
        let kind = served.iter().find(|it| Role::of_kind(it) == Some(source.role));
        let what = source.role.kind();
        let kind = kind.ok_or_else(|| format!("{} serves no {what}", context.name))?;
        let place = Place::new(kind.clone(), what, source.namespace.as_deref(), &source.name);
        let ask = Ask { path: place.path(), accept: "application/json" };
        let answer = self.get_at_most(LONGEST_OBJECT, context, For::Asked, ask).await;
        let answer = answer.map_err(|why| why.said(&context.name))?;
        match answer.code {
            200..300 => Deploys::found(&answer.body),
            404 => Err("it isn't there".into()),
            code => {
                let retry = answer.retry_after.as_deref();
                Err(said(&Status::of_answer(code, retry, &answer.body)))
            }
        }
    }

    /// The same for several of one kind that `wish` is for after one yes. Those that are gone
    /// by now are left out; one that it may not be done to ends it for all.
    pub fn asks_of_several(
        &self,
        context: &Context,
        wish: Wish,
        served: &Served,
        places: Vec<Place>,
    ) -> impl Future<Output = Result<Several, String>> + Send + 'static {
        let (ways, context) = (self.clone(), context.clone());
        let is_one_kind = places.iter().all(|it| it.kind == served.kind);
        let act = wish.act();
        let refused = act.refused(served, &context);
        let refused = refused.or_else(|| act.refused_of(places.len()));
        let since = self.lock().rules.since(&context.name);
        async move {
            if let Some(why) = refused {
                return Err(why);
            }
            let Some(first) = places.first().filter(|_| is_one_kind) else {
                return Err("Nothing of one kind is selected.".into());
            };
            ways.still(&context, since)?;
            let access = act.access(first);
            let reviews = ways.reviews(&context, &access, &places).await;
            for (place, may) in places.iter().zip(&reviews) {
                if let May::No(why) = may {
                    let why = access.refused(place, why.as_deref());
                    let (object, why) = (spoken(place), why.trim_end_matches('.'));
                    return Err(format!("{why} — of {object}. Nothing was changed."));
                }
            }
            let (mut asked, mut gone) = (Vec::new(), Vec::new());
            for some in places.iter().zip(&reviews).collect::<Vec<_>>().chunks(TOGETHER) {
                let looks = some.iter().map(|(place, _)| ways.look(&context, place));
                for ((place, may), object) in some.iter().zip(future::join_all(looks).await) {
                    match object {
                        Ok(Some(object)) => asked.push(Asked {
                            context: context.clone(),
                            since,
                            place: (*place).clone(),
                            change: wish.of(place, &object)?,
                            object,
                            note: may.note(&access),
                            manifest: Manifest::default(),
                            makes: None,
                            tells: Vec::new(),
                            text: Text::default(),
                            resized: Vec::new(),
                            sources: Vec::new(),
                        }),
                        Ok(None) => gone.push((*place).clone()),
                        Err(why) => return Err(format!("Couldn't read {}: {why}", spoken(place))),
                    }
                }
            }
            match asked.is_empty() {
                true => {
                    let word = act.word();
                    Err(format!("None of them is there any more: nothing to {word}."))
                }
                false => Ok(Several { asked, gone }),
            }
        }
    }

    /// Everything before the question whether a text is applied: whether it may be, whether the
    /// object is still what the text was taken from, and what the server says would become of
    /// it. Nothing is changed by that.
    pub fn tries(
        &self,
        context: &Context,
        served: &Served,
        place: &Place,
        edited: Edited,
    ) -> impl Future<Output = Result<Tried, Untried>> + Send + 'static {
        let (ways, context, place) = (self.clone(), context.clone(), place.clone());
        let refused = Act::Apply.refused(served, &context);
        let refused = refused.or_else(|| {
            (served.kind != place.kind).then(|| "It isn't served any more.".to_owned())
        });
        let since = self.lock().rules.since(&context.name);
        async move {
            if let Some(why) = refused {
                return Err(why.into());
            }
            ways.still(&context, since)?;
            let access = Act::Apply.access(&place);
            let may = ways.reviews(&context, &access, std::slice::from_ref(&place)).await.pop();
            let note = match may {
                Some(May::No(why)) => return Err(access.refused(&place, why.as_deref()).into()),
                may => may.and_then(|it| it.note(&access)),
            };
            let (live, object) = ways.whole(&context, &place).await?;
            if object.uid != edited.uid || yaml::text(&live)? != edited.base {
                return Err(Untried::Moved);
            }
            let typed = yaml::manifest(&edited.typed, &live)?;
            let mut asked = Asked {
                context,
                since,
                place,
                change: Change::Apply { forced: false },
                object,
                note,
                manifest: Manifest(typed.to_string().into_bytes()),
                makes: None,
                tells: Vec::new(),
                text: Text::Edited,
                resized: Vec::new(),
                sources: Vec::new(),
            };
            let first = apply(asked.place.path(), &asked.manifest, false, true);
            let way = ways.alone(&asked.context, Only::of(&first, &[])).await;
            let way = way.map_err(|problem| problem.said(&asked.context.name))?;
            ways.still(&asked.context, asked.since)?;
            let dry = ways.dry(way.as_ref(), &mut asked).await;
            way.close();
            let (then, taken) = dry?;
            // Somebody took its name between the two.
            if then["metadata"]["uid"].as_str() != Some(&*asked.object.uid) {
                return Err(asked.replaced().into());
            }
            let place = &asked.place;
            let on = Identity {
                group: &place.kind.group,
                kind: &place.title,
                namespace: place.namespace.as_deref(),
                name: &place.name,
            };
            let mut tells = managers(&live, &on);
            tells.extend(asked.takes(&taken));
            let stays = yaml::stays(&live, &typed, &then);
            if !stays.is_empty() {
                tells.push(format!(
                    "Taken out of the text, and there all the same, for another manager has it \
                     too: {}.",
                    stays.join(", ")
                ));
            }
            asked.tells = tells;
            Ok(Tried { lines: yaml::difference(&live, &then), asked })
        }
    }

    /// What the server makes of it without doing it, by a `way` for that alone, and whose
    /// fields it would take over: only then is the change a forced one.
    pub(super) async fn dry(
        &self,
        way: &dyn Way,
        asked: &mut Asked,
    ) -> Result<(Value, Vec<String>), Untried> {
        let context = asked.context.clone();
        let path = asked.place.path();
        let request = |asked: &Asked, forced| apply(path.clone(), &asked.manifest, forced, true);
        let mut came = self.sends(way, &context, request(asked, false), LONGEST_OBJECT).await;
        let mut taken = Vec::new();
        if let Came::Refused(status) = &came
            && status.code == 409
        {
            taken = conflicts(status);
            if !taken.is_empty() {
                if context.is_as_production() {
                    return Err(asked.conflicted(&taken).into());
                }
                asked.change = Change::Apply { forced: true };
                self.still(&context, asked.since)?;
                let forced = request(asked, true);
                came = self.sends(way, &context, forced, LONGEST_OBJECT).await;
            }
        }
        let object = spoken(&asked.place);
        let not = |why: String| Untried::Why(format!("Nothing was changed. {why}"));
        match came {
            Came::Success(body) => match serde_json::from_slice(&body) {
                Ok(then) => Ok((then, taken)),
                Err(_) => Err(not(format!("What would become of {object} can't be read."))),
            },
            Came::Refused(status) if cant_be_tried(&status) => Err(not(format!(
                "Something that checks {object} can't be asked without doing it, so what the \
                 edits would do can't be shown: {}.",
                said(&status)
            ))),
            Came::Refused(status) if status.code == 409 && conflicts(&status).is_empty() => {
                match status.message.contains("uid mismatch") {
                    true => Err(asked.replaced().into()),
                    false => Err(Untried::Moved),
                }
            }
            Came::Refused(status) if status.code == 404 && asked.is_new() => {
                Err(Untried::NoPlace(asked.refused(&status)))
            }
            Came::Refused(status) => Err(Untried::Why(asked.refused(&status))),
            Came::NotSent(why) | Came::Lost(why) => {
                Err(not(format!("The trial of the edits to {object} wasn't answered: {why}.")))
            }
        }
    }

    /// The object as it is, whole. Never one whose object is its values: whoever asks has
    /// looked at that.
    async fn whole(&self, context: &Context, place: &Place) -> Result<(Value, Object), String> {
        let gone = || format!("{} isn't there any more: nothing to apply.", spoken(place));
        self.whole_if_there(context, place).await?.ok_or_else(gone)
    }

    pub(super) async fn whole_if_there(
        &self,
        context: &Context,
        place: &Place,
    ) -> Result<Option<(Value, Object)>, String> {
        let name = spoken(place);
        let ask = Ask { path: place.path(), accept: "application/json" };
        let answer = self.get_at_most(LONGEST_OBJECT, context, For::Asked, ask).await;
        let answer =
            answer.map_err(|why| format!("Couldn't read {name}: {}", why.said(&context.name)))?;
        match answer.code {
            200..300 => {}
            404 => return Ok(None),
            code => {
                let retry = answer.retry_after.as_deref();
                let status = Status::of_answer(code, retry, &answer.body);
                return Err(format!("Couldn't read {name}: {}.", said(&status)));
            }
        }
        let object = Object::read(&answer.body, place).map(|it| Object { scale: None, ..it });
        let live = serde_json::from_slice::<Value>(&answer.body).ok();
        let whole = live.zip(object);
        whole.map(Some).ok_or_else(|| format!("The answer doesn't say which object {name} is."))
    }

    /// Waits for its turn and opens the way for what a person said yes to, one object or
    /// several. Or why nothing is changed.
    pub fn change(
        &self,
        confirmed: Vec<Confirmed>,
    ) -> impl Future<Output = Result<Changing, String>> + Send + 'static {
        let ways = self.clone();
        async move {
            let asked: Vec<_> = confirmed.into_iter().map(|it| it.0).collect();
            let turn = ways.0.turn.clone().lock_owned().await;
            let Some(first) = asked.first() else { return Err("Nothing was changed.".into()) };
            let (context, since, act) = (first.context.clone(), first.since, first.change.act());
            // One question is of one context, and of one thing that is done to all.
            let of = |it: &Asked| (it.context.name.clone(), it.since, it.change.act());
            if asked.iter().any(|it| of(it) != of(first)) {
                return Err(CHANGED_CONTEXT.into());
            }
            // One yes is one request to an object, however often it is among them.
            let mut places: Vec<_> = asked.iter().map(|it| it.place.path()).collect();
            places.sort_unstable();
            if places.windows(2).any(|it| it[0] == it[1]) {
                return Err("The same object is among them twice: nothing was changed.".into());
            }
            // A file's objects were tried together, and each of them is in the question.
            let is_a_file = asked.iter().all(Asked::is_of_a_file) && asked.len() <= MOST;
            if let Some(why) = act.refused_of(asked.len()).filter(|_| !is_a_file) {
                return Err(why);
            }
            ways.still(&context, since)?;
            let now = ways.0.clock.now().clock;
            let requests: Vec<_> = asked.iter().map(|it| it.request(now)).collect();
            let only = Only::of(&requests[0], &requests[1..]);
            let way = ways.alone(&context, only).await.map_err(|problem| {
                format!("Nothing was changed. {}", problem.said(&context.name))
            })?;
            let mut all: Vec<_> = asked.into_iter().zip(requests).collect();
            for (asked, request) in all.iter_mut().filter(|it| it.0.counts() || it.0.resizes()) {
                // As late as can be: its version is another with every pod that comes, and a
                // pod's with every word that the kubelet says of it.
                let read = match asked.counts() {
                    true => ways.counted(&context, &asked.place).await,
                    false => ways.held(&context, &asked.place).await,
                };
                match read {
                    Ok(Some(now)) => asked.still(now)?,
                    Ok(None) => return Err(asked.replaced()),
                    Err(why) => {
                        return Err(format!("Nothing was changed. It couldn't be read: {why}"));
                    }
                }
                *request = asked.request(now);
            }
            for (asked, request) in all.iter_mut().filter(|it| it.0.steers()) {
                let read = ways.held(&context, &asked.place).await;
                let read =
                    read.map_err(|why| format!("Nothing was changed. It couldn't be read: {why}"))?;
                let Some(mut read) = read else {
                    return Err(format!(
                        "{} isn't there any more: nothing was done.",
                        spoken(&asked.place)
                    ));
                };
                if let Some(deploys) = read.deploys.as_mut().filter(|_| asked.resumes()) {
                    let source = deploys.source();
                    deploys.next = Some(ways.next(&context, source, &asked.sources).await);
                }
                asked.still_steers(read)?;
                *request = asked.request(now);
            }
            for (asked, _) in all.iter().filter(|it| it.0.is_a_copy()) {
                let now = ways.look(&context, &asked.place).await;
                let now =
                    now.map_err(|why| format!("Nothing was changed. It couldn't be read: {why}"))?;
                asked.is_as_copied(now.as_ref())?;
            }
            for (asked, _) in all.iter().filter(|it| it.0.is_new()) {
                // Nothing of an object that isn't there says which one is meant.
                let object = spoken(&asked.place);
                match ways.look(&context, &asked.place).await {
                    Ok(None) => {}
                    Ok(Some(_)) => {
                        return Err(format!(
                            "{object} was made meanwhile by somebody else, and nothing was \
                             applied: compare it again."
                        ));
                    }
                    Err(why) => {
                        return Err(format!(
                            "Nothing was changed. {object} couldn't be read: {why}"
                        ));
                    }
                }
            }
            Ok(Changing { ways, all, way, turn })
        }
    }

    /// The Job that a CronJob would make now, by its name: of the same one as `object`.
    async fn copied(
        &self,
        context: &Context,
        place: &Place,
        object: &Object,
    ) -> Result<(String, Manifest), String> {
        let name = spoken(place);
        let ask = Ask { path: place.path(), accept: "application/json" };
        let answer = self.get_at_most(LONGEST_OBJECT, context, For::Asked, ask).await;
        let answer =
            answer.map_err(|why| format!("Couldn't read {name}: {}", why.said(&context.name)))?;
        let is_it = (200..300).contains(&answer.code)
            && Object::read(&answer.body, place)
                .is_some_and(|it| (&it.uid, it.generation) == (&object.uid, object.generation));
        if !is_it {
            return Err(format!("{name} changes just now: look again."));
        }
        let made = job(&answer.body, place, self.0.clock.now().clock);
        made.ok_or_else(|| format!("{name} doesn't say what its Jobs are."))
    }

    /// Whether `context` is what it was when it was asked about, and was so all the time
    /// `since`, and there is a way to it.
    pub(super) fn still(&self, context: &Context, since: Option<u64>) -> Result<(), String> {
        let name = &context.name;
        {
            let all = self.lock();
            let contexts = all.rules.contexts();
            if contexts.as_asked(context).is_none() {
                let is_there = contexts.get(name).is_some();
                return Err(if is_there { CHANGED_CONTEXT } else { GONE_CONTEXT }.into());
            }
            if all.rules.since(name) != since {
                return Err(CHANGED_CONTEXT.into());
            }
        }
        match self.stand(name) {
            Stand::Open => Ok(()),
            _ => Err(format!("{name} isn't connected now: nothing was changed.")),
        }
    }

    /// Whether this person may do that to each of `places`, by one way that lets nothing but
    /// reviews through.
    pub(super) async fn reviews(
        &self,
        context: &Context,
        access: &Access,
        places: &[Place],
    ) -> Vec<May> {
        let pairs: Vec<_> = places.iter().map(|it| (access.clone(), it.clone())).collect();
        self.reviews_of(context, &pairs).await
    }

    /// The same where each may be of something else.
    pub(super) async fn reviews_of(
        &self,
        context: &Context,
        places: &[(Access, Place)],
    ) -> Vec<May> {
        let of = |(access, place): &(Access, Place)| Of::new(context, access.clone(), place);
        let review = |(access, place): &(Access, Place)| access.review(place);
        let mut all: Vec<Option<May>> = {
            let (now, known) = (self.now(), self.lock());
            places.iter().map(|it| known.reviews.known(&of(it), now).cloned()).collect()
        };
        let unknown: Vec<_> = (0..places.len()).filter(|at| all[*at].is_none()).collect();
        let Some(first) = unknown.first() else { return all.into_iter().flatten().collect() };
        let mut unsaid = None;
        let only = Only::of(&review(&places[*first]), &[]);
        let way = self.alone(context, only).await;
        let way = way.map_err(|problem| unsaid = Some(May::Unsaid(problem.said(&context.name))));
        for some in unknown.chunks(TOGETHER) {
            // Who doesn't answer isn't asked fifty times.
            let (Ok(way), None) = (&way, &unsaid) else { break };
            let asks = some.iter().map(async |at| {
                match self.sends(way.as_ref(), context, review(&places[*at]), LONGEST).await {
                    Came::Success(body) => May::read(&body),
                    Came::Refused(status) => May::Unsaid(said(&status)),
                    Came::NotSent(why) | Came::Lost(why) => May::Unsaid(why),
                }
            });
            for (at, may) in some.iter().zip(future::join_all(asks).await) {
                if matches!(may, May::Unsaid(_)) {
                    unsaid = Some(may.clone());
                }
                all[*at] = Some(may);
            }
        }
        drop(way);
        self.with(|kept, now| {
            // It was of another cluster, if that has changed meanwhile.
            let contexts = kept.rules.contexts();
            if contexts.get(&context.name).is_some_and(|it| it.is_same_way(context)) {
                for at in unknown {
                    if let Some(may) = &all[at] {
                        kept.reviews.keep(of(&places[at]), may, now);
                    }
                }
            }
        });
        let unsaid = unsaid.unwrap_or(May::Unsaid("nobody was asked".into()));
        all.into_iter().map(|it| it.unwrap_or_else(|| unsaid.clone())).collect()
    }

    /// Which object is there now, if there is one.
    pub(super) async fn look(
        &self,
        context: &Context,
        place: &Place,
    ) -> Result<Option<Object>, String> {
        let holds_values = place.is_secret() || place.is("", "configmaps");
        let accept = if holds_values { ONLY_METADATA } else { METADATA };
        let object = self.reads(context, place, Ask { path: place.path(), accept }).await?;
        Ok(object.map(|it| Object { scale: None, ..it }))
    }

    /// The same, with whether it is held, which its metadata doesn't say.
    async fn held(&self, context: &Context, place: &Place) -> Result<Option<Object>, String> {
        let ask = Ask { path: place.path(), accept: "application/json" };
        let object = self.reads(context, place, ask).await?;
        Ok(object.map(|it| Object { scale: None, ..it }))
    }

    /// The same, with how many replicas it is to have.
    async fn counted(&self, context: &Context, place: &Place) -> Result<Option<Object>, String> {
        let ask = Ask { path: place.path() + SCALE, accept: "application/json" };
        match self.reads(context, place, ask).await? {
            Some(Object { scale: None, .. }) => Err("the answer has no replicas.".into()),
            object => Ok(object),
        }
    }

    async fn reads(
        &self,
        context: &Context,
        place: &Place,
        ask: Ask,
    ) -> Result<Option<Object>, String> {
        let answer = self.get_at_most(LONGEST_OBJECT, context, For::Asked, ask).await;
        let answer = answer.map_err(|why| why.said(&context.name))?;
        match answer.code {
            200..300 => match Object::read(&answer.body, place) {
                Some(object) => Ok(Some(object)),
                None => Err("the answer doesn't say which object it is.".into()),
            },
            404 => Ok(None),
            code => {
                let retry = answer.retry_after.as_deref();
                Err(said(&Status::of_answer(code, retry, &answer.body)) + ".")
            }
        }
    }

    /// A way for that and nothing else, opened on a thread of its own.
    pub(super) async fn alone(
        &self,
        context: &Context,
        only: Only,
    ) -> Result<Box<dyn Way>, Problem> {
        let (says, said) = oneshot::channel();
        let cancel = Cancel::new();
        let mut waits = Waits(Some(cancel.clone()));
        let (opens, context) = (self.0.opens.clone(), context.clone());
        // One that comes when nobody waits for it is closed by being dropped.
        let opens = move || drop(says.send(opens.open_only(&context, &only, &cancel)));
        let thread = std::thread::Builder::new().name("overterm-kube".into()).spawn(opens);
        if thread.is_err() {
            return Err(Problem::NotStarted(None));
        }
        let opened = said.await.unwrap_or(Err(Problem::NotStarted(None)));
        waits.0 = None;
        opened
    }

    /// Sends it, once. Of a success the body is read only where somebody wants it, and at most
    /// so much of it: it may be a Secret.
    pub(super) async fn sends(
        &self,
        way: &dyn Way,
        context: &Context,
        request: Request,
        most: usize,
    ) -> Came {
        let reads = most > 0;
        let given_up = GivesUp(overterm_net::Cancel::new());
        let limits = Limits { body: LONGEST.max(most), timeout: UNANSWERED };
        let transport = self.0.net.transport(way.address(), told::HOST).limits(limits);
        let path = match request.query {
            "" => request.path,
            query => format!("{}?{query}", request.path),
        };
        way.asks(&path);
        let sent = overterm_net::Request::new(request.method, path)
            .header("Accept", if reads { "application/json" } else { METADATA })
            .header("Content-Type", request.content_type)
            .body(request.body);
        let mut stream = match transport.stream(sent, &given_up.0).await {
            Ok(stream) => stream,
            Err(error) => return Came::of_error(&error),
        };
        let status = stream.status;
        let is_success = (200..300).contains(&status);
        let mut body = Vec::new();
        if reads || !is_success {
            let longest = if is_success { most } else { LONGEST };
            let until = self.now() + A_WHILE;
            let rest = async {
                while body.len() < longest
                    && let Some(Ok(bytes)) = stream.next().await
                {
                    body.extend_from_slice(&bytes);
                }
            };
            let sleeps = self.0.clock.sleep_until(until);
            future::select(std::pin::pin!(rest), sleeps).await;
        }
        if is_success {
            return Came::Success(body);
        }
        let headers = std::mem::take(&mut stream.headers);
        Came::of_refusal(&Response { status, headers, body }, context, way)
    }
}

impl Came {
    fn of_error(error: &Error) -> Self {
        match error {
            Error::Unreachable(_) => Self::NotSent("kubectl proxy wasn't reached.".into()),
            Error::TimedOut => Self::Lost(format!("no answer in {} s", UNANSWERED.as_secs())),
            _ => Self::Lost("the connection broke".into()),
        }
    }

    fn of_refusal(answer: &Response, context: &Context, way: &dyn Way) -> Self {
        let sign_in = context.auth.as_ref().map_or(SignIn::Itself, |it| it.sign_in());
        let whole = Whole {
            code: answer.status,
            content_type: answer.header("Content-Type"),
            body: &answer.body,
            printed: &way.printed_since(0),
        };
        if let Some(problem) = Problem::of_answer(whole, &sign_in) {
            let words = problem.said(&context.name);
            let text = String::from_utf8_lossy(&answer.body).to_lowercase();
            // There was no credential, or no connection yet, to send it with.
            let never_went =
                problem.stops() || ["dial tcp", "no such host"].iter().any(|it| text.contains(it));
            return if never_went { Self::NotSent(words) } else { Self::Lost(words) };
        }
        let status = Status::of_answer(answer.status, answer.header("Retry-After"), &answer.body);
        match status.code {
            // Who fails, or gives up waiting for another, may have done it all the same.
            408 | 500..600 => Self::Lost(format!("HTTP {}: {}", status.code, said(&status))),
            _ => Self::Refused(status),
        }
    }
}

impl Changing {
    /// Sends each, one after another, and says what came of it. To be run to its end: whoever
    /// lets go of it now never hears whether it was done.
    ///
    /// `begins` hears which one is next, and says whether it is to be sent at all. Once one
    /// wasn't answered, or never got to the cluster, no other is sent.
    pub async fn goes(self, mut begins: impl FnMut(usize) -> bool) -> Vec<(Place, Outcome)> {
        let Self { ways, all, way, turn } = self;
        let count = all.len();
        // Closed as soon as nothing more is sent, and others have their turn.
        let mut open = Some((way, turn));
        let (mut became, mut ends) = (Vec::with_capacity(count), String::new());
        for (at, (asked, request)) in all.into_iter().enumerate() {
            if open.is_some() {
                // Nothing is waited for between this and the sending.
                let may = match begins(at) {
                    true => ways.still(&asked.context, asked.since),
                    false => Err("The page was closed before it was sent.".into()),
                };
                if let Err(why) = may {
                    (open, ends) = (None, why);
                }
            }
            let Some((way, _)) = &open else {
                became.push((asked.place, Outcome::Left(ends.clone())));
                continue;
            };
            let came = ways.sends(way.as_ref(), &asked.context, request, 0).await;
            let ended = match &came {
                Came::Success(_) => None,
                Came::Refused(status) if status.code == 429 => Some("The cluster is busy."),
                // What comes after it in a file may need it.
                Came::Refused(_) if asked.is_of_a_file() => Some("The one before it was refused."),
                Came::Refused(_) => None,
                Came::NotSent(_) => Some("The one before it didn't get to the cluster."),
                Came::Lost(_) => Some("The one before it wasn't answered."),
            };
            if ended.is_some() || at + 1 == count {
                way.close();
                (open, ends) = (None, ended.unwrap_or_default().into());
            }
            let outcome = ways.became(&asked, came).await;
            became.push((asked.place, outcome));
        }
        became
    }
}

impl Ways {
    async fn became(&self, asked: &Asked, came: Came) -> Outcome {
        let why = match came {
            Came::Success(_) => return Outcome::Done(asked.done()),
            Came::Refused(status) => return Outcome::Not(asked.refused(&status)),
            Came::NotSent(why) => {
                let (word, object) = (asked.change.word(), spoken(&asked.place));
                return Outcome::Not(format!("Couldn't {word} {object}: {why}"));
            }
            Came::Lost(why) => why,
        };
        let looks = std::pin::pin!(async {
            match () {
                () if asked.counts() => self.counted(&asked.context, &asked.place).await,
                () if asked.holds() || asked.resizes() => {
                    self.held(&asked.context, &asked.place).await
                }
                () => self.look(&asked.context, &asked.looked_at()).await,
            }
        });
        let sleeps = self.0.clock.sleep_until(self.now() + A_WHILE);
        let now = match future::select(looks, sleeps).await {
            Either::Left((now, _)) => now,
            Either::Right(_) => Err("the cluster doesn't answer.".into()),
        };
        Outcome::Unknown(asked.unknown(&why, now.as_ref().map(Option::as_ref).map_err(|it| &**it)))
    }
}

#[cfg(test)]
pub(crate) mod tests;
