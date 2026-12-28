//! One change after a person's yes: the review before the question, what the question is
//! about, and the one request, each by a proxy of its own but for what is read.
//!
//! These ways don't count among the others, which a page that follows its lists has all of:
//! there is one change at a time, and its proxy is there for a moment.

use std::collections::HashMap;
use std::time::Duration;

use futures::channel::oneshot;
use futures::future::{self, Either};
use futures::lock::OwnedMutexGuard;
use overterm_kube_detail::object::Place;
use overterm_kube_rows::ask::Ask;
use overterm_kube_rows::discovery::Served;
use overterm_kube_rows::problem::{Answer as Whole, Problem, SignIn};
use overterm_kube_rows::slots::For;
use overterm_kube_rows::status::Status;
use overterm_net::{Error, Limits, Response};
use overterm_platform::process::Cancel;

use super::{GivesUp, Stand, Way, Ways};
use crate::change::{
    Access, Act, Asked, CHANGED_CONTEXT, Confirmed, GONE_CONTEXT, METADATA, May, ONLY_METADATA,
    Object, Outcome, Request, SCALE, Wish, said, spoken,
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

/// A change whose turn it is, with its way open: all but sent. Nothing is sent by one that is
/// dropped.
#[must_use = "nothing is sent before it goes"]
pub struct Changing {
    ways: Ways,
    asked: Asked,
    request: Request,
    way: Box<dyn Way>,
    turn: OwnedMutexGuard<()>,
}

/// What a request came to.
enum Came {
    /// With the answer's body, where that was wanted.
    Success(Vec<u8>),
    Refused(Status),
    /// It never got to the cluster, and why.
    NotSent(String),
    /// It may have been done, and nobody says so.
    Lost(String),
}

/// Ends what opens when it isn't waited for any more.
struct Waits(Option<Cancel>);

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
        let (now, access) = (self.now(), act.access(place));
        let all = self.lock();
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
            let note = match ways.review(&context, &access, &place).await {
                May::Yes => None,
                May::No(why) => return Err(access.refused(&place, why.as_deref())),
                May::Unsaid(why) => {
                    let why = why.trim_end_matches('.');
                    Some(format!(
                        "Whether you may {access} couldn't be reviewed: {why}. The cluster decides."
                    ))
                }
            };
            let object = match ways.look(&context, &place).await {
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
            Ok(Asked { context, since, place, change, object, note })
        }
    }

    /// Waits for its turn and opens the way for what a person said yes to. Or why nothing is
    /// changed.
    pub fn change(
        &self,
        confirmed: Confirmed,
    ) -> impl Future<Output = Result<Changing, String>> + Send + 'static {
        let ways = self.clone();
        async move {
            let Confirmed(mut asked) = confirmed;
            let turn = ways.0.turn.clone().lock_owned().await;
            ways.still(&asked.context, asked.since)?;
            let now = ways.0.clock.now().clock;
            let request = asked.request(now);
            let way = ways.alone(&asked.context, &request).await.map_err(|problem| {
                format!("Nothing was changed. {}", problem.said(&asked.context.name))
            })?;
            if !asked.counts() {
                return Ok(Changing { ways, asked, request, way, turn });
            }
            // As late as can be: its version is another with every pod that comes.
            match ways.counted(&asked.context, &asked.place).await {
                Ok(Some(now)) => asked.still(now)?,
                Ok(None) => return Err(asked.replaced()),
                Err(why) => return Err(format!("Nothing was changed. It couldn't be read: {why}")),
            }
            let request = asked.request(now);
            Ok(Changing { ways, asked, request, way, turn })
        }
    }

    /// Whether `context` is what it was when it was asked about, and was so all the time
    /// `since`, and there is a way to it.
    fn still(&self, context: &Context, since: Option<u64>) -> Result<(), String> {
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

    async fn review(&self, context: &Context, access: &Access, place: &Place) -> May {
        let of = Of::new(context, access.clone(), place);
        let known = self.lock().reviews.known(&of, self.now()).cloned();
        if let Some(known) = known {
            return known;
        }
        let request = access.review(place);
        let may = match self.alone(context, &request).await {
            Err(problem) => May::Unsaid(problem.said(&context.name)),
            Ok(way) => match self.sends(way.as_ref(), context, request, true).await {
                Came::Success(body) => May::read(&body),
                Came::Refused(status) => May::Unsaid(said(&status)),
                Came::NotSent(why) | Came::Lost(why) => May::Unsaid(why),
            },
        };
        self.with(|all, now| {
            // It was of another cluster, if that has changed meanwhile.
            if all.rules.contexts().get(&context.name).is_some_and(|it| it.is_same_way(context)) {
                all.reviews.keep(of, &may, now);
            }
        });
        may
    }

    /// Which object is there now, if there is one.
    async fn look(&self, context: &Context, place: &Place) -> Result<Option<Object>, String> {
        let accept = if place.is_secret() { ONLY_METADATA } else { METADATA };
        let object = self.reads(context, place, Ask { path: place.path(), accept }).await?;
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

    /// A way for that one request, opened on a thread of its own.
    async fn alone(&self, context: &Context, request: &Request) -> Result<Box<dyn Way>, Problem> {
        let (says, said) = oneshot::channel();
        let cancel = Cancel::new();
        let mut waits = Waits(Some(cancel.clone()));
        let (opens, context, only) = (self.0.opens.clone(), context.clone(), Only::of(request));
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

    /// Sends it, once. Of a success the body is read only where somebody wants it: it may be
    /// a Secret.
    async fn sends(&self, way: &dyn Way, context: &Context, request: Request, reads: bool) -> Came {
        let given_up = GivesUp(overterm_net::Cancel::new());
        let limits = Limits { body: LONGEST, timeout: UNANSWERED };
        let transport = self.0.net.transport(way.address(), told::HOST).limits(limits);
        let path = match request.query {
            "" => request.path,
            query => format!("{}?{query}", request.path),
        };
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
            let until = self.now() + A_WHILE;
            let rest = async {
                while body.len() < LONGEST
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
    /// Sends it and says what came of it. To be run to its end: whoever lets go of it now
    /// never hears whether it was done.
    pub async fn goes(self) -> Outcome {
        let Self { ways, asked, request, way, turn } = self;
        // Nothing is waited for between this and the sending.
        if let Err(why) = ways.still(&asked.context, asked.since) {
            return Outcome::Not(why);
        }
        let came = ways.sends(way.as_ref(), &asked.context, request, false).await;
        way.close();
        drop((way, turn));
        let why = match came {
            Came::Success(_) => return Outcome::Done(asked.done()),
            Came::Refused(status) => return Outcome::Not(asked.refused(&status)),
            Came::NotSent(why) => {
                let (word, object) = (asked.change.act().word(), spoken(&asked.place));
                return Outcome::Not(format!("Couldn't {word} {object}: {why}"));
            }
            Came::Lost(why) => why,
        };
        let looks = std::pin::pin!(async {
            match asked.counts() {
                true => ways.counted(&asked.context, &asked.place).await,
                false => ways.look(&asked.context, &asked.place).await,
            }
        });
        let sleeps = ways.0.clock.sleep_until(ways.now() + A_WHILE);
        let now = match future::select(looks, sleeps).await {
            Either::Left((now, _)) => now,
            Either::Right(_) => Err("the cluster doesn't answer.".into()),
        };
        Outcome::Unknown(asked.unknown(&why, now.as_ref().map(Option::as_ref).map_err(|it| &**it)))
    }
}

#[cfg(test)]
mod tests;
