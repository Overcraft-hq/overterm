//! What is asked of one cluster: what it serves, lists that are followed, and the numbers
//! of its metrics-server and of its Prometheus.
//!
//! Who asks says what and when ([`Cluster`], [`Follow`]) and has no connection;
//! [`Ways`] has one and asks nothing by itself. [`Kept`] is the two together: it
//! asks what is wanted, hands back what is heard, and wakes when it is time. It can
//! only read.

use std::hash::{BuildHasher, RandomState};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::task::{self, Poll};
use std::time::Duration;

use futures::future::{self, AbortHandle, Abortable, BoxFuture};
use futures::stream::FuturesUnordered;
use futures::task::AtomicWaker;
use futures::{FutureExt, StreamExt};
use overterm_kube_detail::detail::Detail;
use overterm_kube_detail::health::report::Checkup;
use overterm_kube_detail::helm::reads::Reads as Releases;
use overterm_kube_detail::quick::Quick;
use overterm_kube_metrics::polls::Polls;
use overterm_kube_prometheus::find::Search;
use overterm_kube_prometheus::reads::Reads;
use overterm_kube_prometheus::service::Service;
use overterm_kube_rows::ask::Ask;
use overterm_kube_rows::cluster::Cluster;
use overterm_kube_rows::follow::{Follow, Found};
use overterm_kube_rows::slots::For;
use overterm_kube_rows::wire::{Heard, Now, Request, Step};

use crate::ways::{Answer, Began, Stream, Unanswered, Ways};
use crate::{Clock, Context};

/// Who asks, and is told what came of it.
pub trait Asks: Send + 'static {
    fn next(&mut self, now: Now) -> Option<Step>;
    fn heard(&mut self, request: Request, heard: Heard, now: Now);
    fn wakes(&self) -> Option<Duration>;

    /// What it knows of its cluster that others are to know, and whether what it
    /// asks for is gone.
    fn found(&self) -> Option<(Found, bool)> {
        None
    }
}

impl Asks for Cluster {
    fn next(&mut self, now: Now) -> Option<Step> {
        self.next(now)
    }

    fn heard(&mut self, request: Request, heard: Heard, now: Now) {
        self.heard(request, heard, now);
    }

    fn wakes(&self) -> Option<Duration> {
        self.wakes()
    }
}

impl Asks for Follow {
    fn next(&mut self, now: Now) -> Option<Step> {
        self.next(now)
    }

    fn heard(&mut self, request: Request, heard: Heard, now: Now) {
        self.heard(request, heard, now);
    }

    fn wakes(&self) -> Option<Duration> {
        self.wakes()
    }

    fn found(&self) -> Option<(Found, bool)> {
        let is_gone = self.stopped().is_some_and(|status| status.code == 404);
        Some((self.found(), is_gone))
    }
}

/// Nothing is asked before [`Reads::show`] says what somebody looks at.
impl Asks for Reads {
    fn next(&mut self, now: Now) -> Option<Step> {
        self.next(now)
    }

    fn heard(&mut self, request: Request, heard: Heard, now: Now) {
        self.heard(request, heard, now);
    }

    fn wakes(&self) -> Option<Duration> {
        self.wakes()
    }
}

/// Nothing is asked before [`Polls::show`] says what somebody looks at.
impl Asks for Polls {
    fn next(&mut self, now: Now) -> Option<Step> {
        self.next(now)
    }

    fn heard(&mut self, request: Request, heard: Heard, now: Now) {
        self.heard(request, heard, now);
    }

    fn wakes(&self) -> Option<Duration> {
        self.wakes()
    }
}

/// It asks at once, and is over once it has found one or none.
impl Asks for Search {
    fn next(&mut self, now: Now) -> Option<Step> {
        self.next(now)
    }

    fn heard(&mut self, request: Request, heard: Heard, _: Now) {
        self.heard(request, heard);
    }

    fn wakes(&self) -> Option<Duration> {
        self.wakes()
    }
}

/// Nothing is asked before [`Detail::look`] says that somebody looks at it.
impl Asks for Detail {
    fn next(&mut self, now: Now) -> Option<Step> {
        self.next(now)
    }

    fn heard(&mut self, request: Request, heard: Heard, now: Now) {
        self.heard(request, heard, now);
    }

    fn wakes(&self) -> Option<Duration> {
        self.wakes()
    }
}

impl Asks for Checkup {
    fn next(&mut self, now: Now) -> Option<Step> {
        self.next(now)
    }

    fn heard(&mut self, request: Request, heard: Heard, now: Now) {
        self.heard(request, heard, now);
    }

    fn wakes(&self) -> Option<Duration> {
        None
    }
}

impl Asks for Releases {
    fn next(&mut self, now: Now) -> Option<Step> {
        self.next(now)
    }

    fn heard(&mut self, request: Request, heard: Heard, now: Now) {
        self.heard(request, heard, now);
    }

    fn wakes(&self) -> Option<Duration> {
        None
    }
}

impl Asks for Quick {
    fn next(&mut self, now: Now) -> Option<Step> {
        self.next(now)
    }

    fn heard(&mut self, request: Request, heard: Heard, now: Now) {
        self.heard(request, heard, now);
    }

    fn wakes(&self) -> Option<Duration> {
        self.wakes()
    }
}

/// Something that asks a cluster for as long as this is there. Its requests end
/// with it.
pub struct Kept<A> {
    asks: Arc<Mutex<A>>,
    poke: Arc<Poke>,
    clock: Arc<dyn Clock>,
}

/// Wakes whoever does the asking, once however often it is done.
#[derive(Default)]
struct Poke {
    is_new: AtomicBool,
    /// Its [`Kept`] is gone, or as good as.
    is_over: AtomicBool,
    asleep: AtomicWaker,
}

impl Poke {
    fn wake(&self) {
        self.is_new.store(true, Ordering::Release);
        self.asleep.wake();
    }

    /// Whether anybody did since it was asked last.
    fn poll(&self, context: &task::Context) -> Poll<()> {
        self.asleep.register(context.waker());
        if self.is_new.swap(false, Ordering::AcqRel) { Poll::Ready(()) } else { Poll::Pending }
    }
}

impl<A> Drop for Kept<A> {
    fn drop(&mut self) {
        self.poke.is_over.store(true, Ordering::Release);
        self.poke.wake();
    }
}

/// One cluster, as somebody looks at it: what it serves, kept right, and what they
/// follow of it.
pub struct Client {
    pub(crate) ways: Ways,
    pub(crate) context: Context,
    pub(crate) whose: For,
    cluster: Arc<Kept<Cluster>>,
}

/// Chance for one who asks: waits that no two of them have alike.
pub fn seed() -> u64 {
    // The standard library's own, which is another each time.
    RandomState::new().hash_one(0)
}

impl<A> Kept<A> {
    /// Looks at it, or changes it: what is wanted then is asked at once. It is
    /// locked meanwhile, so only for a moment.
    pub fn with<R>(&self, with: impl FnOnce(&mut A, Now) -> R) -> R {
        let result = {
            let mut asks = self.asks.lock().unwrap_or_else(PoisonError::into_inner);
            with(&mut asks, self.clock.now())
        };
        self.poke.wake();
        result
    }

    /// Looks at it, or takes its news, and leaves what is wanted as it is: nobody is
    /// woken, so whoever draws may do it for every cell.
    pub fn read<R>(&self, read: impl FnOnce(&mut A) -> R) -> R {
        read(&mut self.asks.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// The time as its answers are stamped with.
    pub fn now(&self) -> Now {
        self.clock.now()
    }
}

impl Client {
    /// The future is to be run, for as long as the client is there. `tells` is
    /// called when [`cluster`](Self::cluster) may have news, on whatever thread.
    pub fn new(
        ways: &Ways,
        context: &Context,
        whose: For,
        tells: impl Fn() + Send + Sync + 'static,
    ) -> (Self, impl Future<Output = ()> + Send + 'static) {
        let cluster = Cluster::new(seed());
        let (cluster, runs) = keep(ways, context, None, whose, cluster, tells, None);
        let (ways, context) = (ways.clone(), context.clone());
        (Self { ways, context, whose, cluster: Arc::new(cluster) }, runs)
    }

    pub fn cluster(&self) -> &Kept<Cluster> {
        &self.cluster
    }

    /// Follows a list. What it learns of the server the cluster learns too: one
    /// that has the kind no longer is asked again what it serves.
    pub fn follow(
        &self,
        follow: Follow,
        tells: impl Fn() + Send + Sync + 'static,
    ) -> (Kept<Follow>, impl Future<Output = ()> + Send + 'static) {
        let follow = self.cluster.with(|cluster, _| follow.knowing(cluster.streams()));
        let cluster = Some(Arc::downgrade(&self.cluster));
        keep(&self.ways, &self.context, None, self.whose, follow, tells, cluster)
    }

    /// One object, for as long as somebody looks at it.
    pub fn detail(
        &self,
        detail: Detail,
        tells: impl Fn() + Send + Sync + 'static,
    ) -> (Kept<Detail>, impl Future<Output = ()> + Send + 'static) {
        keep(&self.ways, &self.context, None, self.whose, detail, tells, None)
    }

    /// The health of what is there: a few lists, each asked for once.
    pub fn checkup(
        &self,
        checkup: Checkup,
        tells: impl Fn() + Send + Sync + 'static,
    ) -> (Kept<Checkup>, impl Future<Output = ()> + Send + 'static) {
        keep(&self.ways, &self.context, None, self.whose, checkup, tells, None)
    }

    /// Helm's releases, by their records' labels: a few lists, each asked for once.
    pub fn releases(
        &self,
        releases: Releases,
        tells: impl Fn() + Send + Sync + 'static,
    ) -> (Kept<Releases>, impl Future<Output = ()> + Send + 'static) {
        keep(&self.ways, &self.context, None, self.whose, releases, tells, None)
    }

    /// A look at one row, each part of it asked for once.
    pub fn quick(
        &self,
        quick: Quick,
        tells: impl Fn() + Send + Sync + 'static,
    ) -> (Kept<Quick>, impl Future<Output = ()> + Send + 'static) {
        keep(&self.ways, &self.context, None, self.whose, quick, tells, None)
    }

    /// What is used of the cluster, by its metrics-server, and what its objects say of
    /// themselves: one for all that look at this cluster.
    pub fn metrics(
        &self,
        tells: impl Fn() + Send + Sync + 'static,
    ) -> (Kept<Polls>, impl Future<Output = ()> + Send + 'static) {
        keep(&self.ways, &self.context, None, self.whose, Polls::default(), tells, None)
    }

    /// Looks for the cluster's Prometheus.
    pub fn search(
        &self,
        tells: impl Fn() + Send + Sync + 'static,
    ) -> (Kept<Search>, impl Future<Output = ()> + Send + 'static) {
        keep(&self.ways, &self.context, None, self.whose, Search::default(), tells, None)
    }

    /// Reads the cluster's Prometheus at `service`, by a proxy of its own, which is there
    /// from the first chart that is shown until some time after the last.
    pub fn prometheus(
        &self,
        service: Service,
        tells: impl Fn() + Send + Sync + 'static,
    ) -> (Kept<Reads>, impl Future<Output = ()> + Send + 'static) {
        let reads = Reads::new(service.clone());
        keep(&self.ways, &self.context, Some(service), self.whose, reads, tells, None)
    }

    /// One GET of its own: an object, its events.
    pub fn get(
        &self,
        ask: Ask,
    ) -> impl Future<Output = Result<Answer, Unanswered>> + Send + 'static {
        self.ways.get(&self.context, self.whose, ask)
    }

    /// The same of what may be large and is worth only so many bytes: an answer that is
    /// longer is given up as it comes.
    pub fn get_at_most(
        &self,
        most: usize,
        ask: Ask,
    ) -> impl Future<Output = Result<Answer, Unanswered>> + Send + 'static {
        self.ways.get_at_most(most, &self.context, self.whose, ask)
    }
}

/// What comes of a request that is out.
enum Came {
    Answer(Result<Answer, Unanswered>),
    Began(Result<Began, Unanswered>),
    Next(Box<Stream>, Option<Result<Vec<u8>, overterm_kube_rows::problem::Problem>>),
}

enum Woken {
    Poked,
    /// By what came, or by the time.
    By(Option<(Request, Came)>),
}

type Out = FuturesUnordered<Abortable<BoxFuture<'static, (Request, Came)>>>;

pub(crate) fn keep<A: Asks>(
    ways: &Ways,
    context: &Context,
    prometheus: Option<Service>,
    whose: For,
    asks: A,
    tells: impl Fn() + Send + Sync + 'static,
    cluster: Option<Weak<Kept<Cluster>>>,
) -> (Kept<A>, impl Future<Output = ()> + Send + 'static) {
    let poke = Arc::<Poke>::default();
    let asks = Arc::new(Mutex::new(asks));
    let clock = ways.clock();
    let runs = Runs {
        asks: Arc::downgrade(&asks),
        ways: ways.clone(),
        context: context.clone(),
        prometheus,
        whose,
        clock: clock.clone(),
        out: Out::new(),
        open: Vec::new(),
        cluster,
        was_gone: false,
    };
    (Kept { asks, poke: poke.clone(), clock }, runs.run(poke, tells))
}

struct Runs<A> {
    /// Its [`Kept`] has it.
    asks: Weak<Mutex<A>>,
    ways: Ways,
    context: Context,
    /// What is asked is asked of this in the cluster, and not of the cluster.
    prometheus: Option<Service>,
    whose: For,
    clock: Arc<dyn Clock>,
    out: Out,
    /// Each that is out, and how it is given up.
    open: Vec<(Request, AbortHandle)>,
    /// Who is to know what it finds out.
    cluster: Option<Weak<Kept<Cluster>>>,
    was_gone: bool,
}

impl<A: Asks> Runs<A> {
    async fn run(mut self, poke: Arc<Poke>, tells: impl Fn()) {
        // Whoever pokes knows what they did, and may do it for having been told.
        let mut is_news = false;
        while !poke.is_over.load(Ordering::Acquire)
            && let Some(wakes) = self.asks_all()
        {
            if is_news {
                tells();
            }
            let mut sleeps = match wakes {
                Some(at) => self.clock.sleep_until(at),
                None => future::pending().boxed(),
            };
            let came = future::poll_fn(|context| {
                if let Poll::Ready(Some(came)) = self.out.poll_next_unpin(context) {
                    // One that was given up says nothing.
                    return Poll::Ready(Woken::By(came.ok()));
                }
                if poke.poll(context).is_ready() {
                    return Poll::Ready(Woken::Poked);
                }
                sleeps.poll_unpin(context).map(|()| Woken::By(None))
            });
            let woken = came.await;
            is_news = matches!(woken, Woken::By(_));
            if let Woken::By(Some((request, came))) = woken {
                self.hears(request, came);
            }
        }
    }

    /// Asks all that is wanted now. When it is wanted again, or `None` when nobody
    /// is there to want anything.
    fn asks_all(&mut self) -> Option<Option<Duration>> {
        let asks = self.asks.upgrade()?;
        let mut asks = asks.lock().unwrap_or_else(PoisonError::into_inner);
        let now = self.clock.now();
        while let Some(step) = asks.next(now) {
            match step {
                Step::Ask { request, ask, streams } => self.sends(request, ask, streams),
                Step::Close(request) => {
                    self.open.extract_if(.., |(open, _)| *open == request).for_each(|(_, open)| {
                        open.abort();
                    });
                }
            }
        }
        let (wakes, found) = (asks.wakes(), asks.found());
        // Never both locked: whoever looks at one while they look at the other
        // may do it in the other order.
        drop(asks);
        if let Some((found, is_gone)) = found {
            self.teaches(found, is_gone, now);
        }
        Some(wakes)
    }

    fn teaches(&mut self, found: Found, is_gone: bool, now: Now) {
        let is_new = is_gone && !self.was_gone;
        self.was_gone = is_gone;
        let Some(cluster) = self.cluster.as_ref().and_then(Weak::upgrade) else { return };
        let mut known = cluster.asks.lock().unwrap_or_else(PoisonError::into_inner);
        known.heed(found);
        if is_new {
            known.read_again(now);
            drop(known);
            cluster.poke.wake();
        }
    }

    fn sends(&mut self, request: Request, ask: Ask, streams: bool) {
        let came: BoxFuture<_> = if let Some(service) = &self.prometheus {
            // A query is answered as a whole.
            let answer = self.ways.get_of(service, &self.context, self.whose, ask);
            async move { (request, Came::Answer(answer.await)) }.boxed()
        } else if streams {
            let began = self.ways.stream(&self.context, self.whose, ask);
            async move { (request, Came::Began(began.await)) }.boxed()
        } else {
            let answer = self.ways.get(&self.context, self.whose, ask);
            async move { (request, Came::Answer(answer.await)) }.boxed()
        };
        self.waits(request, came);
    }

    fn waits(&mut self, request: Request, came: BoxFuture<'static, (Request, Came)>) {
        let (gives_up, given_up) = AbortHandle::new_pair();
        self.open.push((request, gives_up));
        self.out.push(Abortable::new(came, given_up));
    }

    fn hears(&mut self, request: Request, came: Came) {
        self.open.retain(|(open, _)| *open != request);
        let Some(asks) = self.asks.upgrade() else { return };
        let mut asks = asks.lock().unwrap_or_else(PoisonError::into_inner);
        let now = self.clock.now();
        let goes_on = match came {
            Came::Answer(Ok(answer)) | Came::Began(Ok(Began::Refused(answer))) => {
                let Answer { code, retry_after, body } = &answer;
                let retry_after = retry_after.as_deref();
                asks.heard(request, Heard::Answer { code: *code, retry_after, body }, now);
                None
            }
            Came::Answer(Err(why)) | Came::Began(Err(why)) => {
                let words = why.said(&self.context.name);
                asks.heard(request, why.heard(&words), now);
                None
            }
            Came::Began(Ok(Began::Stream(stream))) => {
                asks.heard(request, Heard::Began, now);
                Some(stream)
            }
            Came::Next(stream, Some(Ok(bytes))) => {
                asks.heard(request, Heard::Bytes(&bytes), now);
                Some(stream)
            }
            Came::Next(_, Some(Err(problem))) => {
                let words = problem.said(&self.context.name);
                asks.heard(request, problem.heard(&words), now);
                None
            }
            Came::Next(_, None) => {
                asks.heard(request, Heard::Ended, now);
                None
            }
        };
        drop(asks);
        if let Some(mut stream) = goes_on {
            let next = async move {
                let next = stream.next().await;
                (request, Came::Next(stream, next))
            };
            self.waits(request, next.boxed());
        }
    }
}

#[cfg(test)]
mod tests;
