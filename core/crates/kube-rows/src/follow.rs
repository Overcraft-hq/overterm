//! A list kept as its server has it: listed, then watched, and asked for again
//! as often as it takes and no oftener.
//!
//! Each part of a [`List`] is read for itself, and has at most one request open
//! at a time:
//!
//! - **List, then watch from the list's version.** Where the server can send
//!   the list as the watch's own beginning ([`Streams`]), that one request does
//!   for both; a server that refuses, or never comes to the end of the list, is
//!   asked for pages instead.
//! - **A watch that ends is no failure.** The server ends each after some
//!   minutes; the next begins where it got to. One that ends as soon as it
//!   began, again and again, is waited for longer each time.
//! - **A version too old** (410) is a list again, whether it is the answer or
//!   comes in the middle of a watch. The rows stay until the list is there. So
//!   it is where a watch says other columns than the list did: the definition of
//!   the kind was changed, and the rows that are there don't fit them.
//! - **A server that is busy** (429, 5xx) is asked the same again after a wait,
//!   and so is one there is no way to. The rows stay, and [`List::busy`] says
//!   that they are not all current.
//! - **What a person has to see to** stops: a 403 leaves out its part, and any
//!   other refusal (401, 404) or a sign-in that is needed stops them all. It is
//!   said once, and nothing more is asked before [`Follow::retry`].
//! - **What can't be watched is listed again** every half a minute: a list
//!   without a version, and one that may be read and not watched. So is one
//!   that isn't worth a watch, as often as is said ([`Follow::listed_every`]).
//! - **Nobody looks, nothing is asked** ([`Follow::look`]). The rows and the
//!   version stay, so that it goes on from there; the waits stay too.
//!
//! A request nothing is heard of is given up: a connection can be gone without
//! anybody being told.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use crate::ask::{Carried, Listing, Pages, refuses_streams, serves_streams};
use crate::kind::Kind;
use crate::list::List;
use crate::row::Keep;
use crate::selectors::Selectors;
use crate::status::Status;
use crate::table::Columns;
use crate::watch::{Decoder, What};
use crate::wire::{Chance, Heard, Now, Occasion, Request, Step};

const fn seconds(count: u64) -> Duration {
    Duration::from_secs(count)
}

/// The longest wait for a server that answers, and for one that doesn't: where
/// there is no way to it, each try is a connection that takes its time to fail.
const LONGEST_WAIT: Duration = seconds(5);
const LONGEST_WAIT_UNANSWERED: Duration = seconds(30);
/// When a server is to end a watch, `kubectl`'s way: somewhere between.
const WATCHED: (Duration, Duration) = (seconds(300), seconds(600));
/// How much later than that it is given up.
const OVERDUE: Duration = seconds(30);
/// A server gives up a request of its own after a minute.
const PAGE_OVERDUE: Duration = seconds(90);
/// A watch that stood this long began well.
const STOOD: Duration = seconds(2);
/// How often a list that can't be watched is read.
const AGAIN: Duration = seconds(30);
/// After so many of those the watch is tried again: it may be allowed by now.
const LISTS_FOR_A_WATCH: u32 = 10;
/// A list that comes as events: how long nothing at all may be heard, and how
/// long nothing more, before it is taken for one that will not end.
const STREAM_SILENT: Duration = seconds(30);
const STREAM_QUIET: Duration = seconds(5);

/// What one server is known to make of lists that stream, and the columns it
/// said for each kind. Kept for as long as it is the same server, by whoever
/// asks it; empty before its version was read, and then lists come in pages.
#[derive(Clone, Debug, Default)]
pub struct Streams {
    minor: Option<u32>,
    refused: bool,
    columns: HashMap<Kind, Arc<Columns>>,
}

impl Streams {
    /// The server is Kubernetes 1.`minor`. Another than before may serve what
    /// that one refused, and other columns.
    pub fn learn(&mut self, minor: u32) {
        if self.minor != Some(minor) {
            *self = Self { minor: Some(minor), ..Self::default() };
        }
    }

    pub fn are_served(&self) -> bool {
        !self.refused && self.minor.is_some_and(serves_streams)
    }

    /// What a follow [found out](Follow::found), for those that come after it.
    pub fn heed(&mut self, found: Found) {
        self.refused |= found.streams_refused;
        if !found.columns.is_empty() {
            self.columns.insert(found.kind, found.columns);
        }
    }
}

/// What a follow found out of its server, by itself: whoever keeps both that and
/// what is known of the server needn't have hold of the two at once.
#[derive(Clone, Debug)]
pub struct Found {
    streams_refused: bool,
    kind: Kind,
    columns: Arc<Columns>,
}

/// How much is new since it was last asked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum News {
    #[default]
    Nothing,
    /// What the list says of itself: that its server is busy, that it stopped.
    Standing,
    /// Rows, too.
    Rows,
}

/// A list that is followed. How it is driven: [`wire`](crate::wire).
#[derive(Debug)]
pub struct Follow {
    list: List,
    parts: Vec<Part>,
    chance: Chance,
    /// The number of the last request.
    last: u64,
    closing: VecDeque<Request>,
    is_looked_at: bool,
    stopped: Option<Status>,
    streams_refused: bool,
    /// How often it is listed, if it isn't to be watched.
    every: Option<Duration>,
    /// The kind's columns, from a list before this one.
    known: Arc<Columns>,
    news: News,
}

/// One read of the list, by its place in [`List::parts`].
#[derive(Debug)]
struct Part {
    listing: Listing,
    doing: Doing,
    /// The list, while its pages come.
    pages: Option<Pages>,
    /// Whether its list is asked for as a stream.
    streams: bool,
    /// How many more lists before a watch is tried.
    lists: u32,
    /// It is listed every so often, for it can't be watched.
    is_read_again: bool,
    /// How many times in a row it was asked for nothing.
    tries: u32,
    /// It waits because nothing answered.
    is_cut_off: bool,
}

#[derive(Debug)]
enum Doing {
    /// Something is to be asked, not before then.
    Due(Duration),
    Asked(Asked),
    /// It was refused.
    Nothing,
}

#[derive(Debug)]
struct Asked {
    request: Request,
    /// When it is given up.
    until: Duration,
    /// Its connection has nothing more to say.
    is_over: bool,
    /// `None`: a page.
    watch: Option<Box<Watch>>,
}

#[derive(Debug)]
struct Watch {
    decoder: Decoder,
    /// When the server is to end it.
    ends: Duration,
    /// When the server took it.
    began: Option<Duration>,
    /// The list is not whole yet that it began with.
    is_filling: bool,
    /// It said something.
    spoke: bool,
    /// It told of a change, after the list.
    told: bool,
}

impl Follow {
    /// Follows `list` from nothing, or from as far as it has come. `seed`: any
    /// number, another for each follow. It makes their waits differ.
    pub fn new(list: List, seed: u64) -> Self {
        let part = |namespace: Option<&str>| Part {
            listing: Listing::new(list.kind().clone(), namespace),
            doing: Doing::Due(Duration::ZERO),
            pages: None,
            streams: false,
            lists: 0,
            is_read_again: false,
            tries: 0,
            is_cut_off: false,
        };
        Self {
            parts: list.parts().map(part).collect(),
            list,
            chance: Chance::new(seed),
            last: 0,
            closing: VecDeque::new(),
            is_looked_at: true,
            stopped: None,
            streams_refused: false,
            every: None,
            known: Arc::default(),
            news: News::Nothing,
        }
    }

    /// Only what `selectors` hold.
    pub fn of(mut self, selectors: &Selectors) -> Self {
        for part in &mut self.parts {
            part.listing = part.listing.clone().of(selectors.clone());
        }
        self
    }

    /// With more than the rows.
    pub fn with(mut self, carried: Carried) -> Self {
        for part in &mut self.parts {
            part.listing = part.listing.clone().with(carried);
        }
        self
    }

    /// With what `keep` makes of each object's metadata.
    pub fn keeping(mut self, keep: Keep) -> Self {
        for part in &mut self.parts {
            part.listing = part.listing.clone().keeping(keep);
        }
        self
    }

    /// With what is known of the server.
    pub fn knowing(mut self, streams: &Streams) -> Self {
        for part in &mut self.parts {
            part.streams = streams.are_served();
        }
        self.known = streams.columns.get(self.list.kind()).cloned().unwrap_or_default();
        self
    }

    /// Listed every so often and never watched: for a list that nobody waits
    /// for, where there are more of them than watches ([`share`]).
    ///
    /// [`share`]: crate::slots::share
    pub fn listed_every(mut self, every: Duration) -> Self {
        self.every = Some(every);
        self
    }

    pub fn found(&self) -> Found {
        Found {
            streams_refused: self.streams_refused,
            kind: self.list.kind().clone(),
            columns: self.list.columns().clone(),
        }
    }

    pub fn list(&self) -> &List {
        &self.list
    }

    /// Why nothing more is asked, for any part: [`retry`](Self::retry) asks
    /// again. A 404 is a kind the server doesn't have, or no longer in this
    /// version: [`Cluster::read_again`](crate::cluster::Cluster::read_again).
    pub fn stopped(&self) -> Option<&Status> {
        self.stopped.as_ref()
    }

    /// When a server that is busy is asked again.
    pub fn again_at(&self) -> Option<Duration> {
        let waits = self.list.busy().is_some() && self.stopped.is_none() && self.is_looked_at;
        let due = |part: &Part| match part.doing {
            Doing::Due(at) if part.tries > 0 => Some(at),
            _ => None,
        };
        self.parts.iter().filter_map(due).min().filter(|_| waits)
    }

    /// Whether some of it is read every so often, and not watched.
    pub fn is_read_again(&self) -> bool {
        self.parts.iter().any(|part| part.is_read_again)
    }

    /// What is new, once: whoever draws asks after each `heard` and `next`.
    pub fn news(&mut self) -> News {
        std::mem::take(&mut self.news)
    }

    /// Whether somebody looks at the list. While nobody does, nothing is asked
    /// and nothing is open; what was waited for is still waited for after.
    pub fn look(&mut self, is_looked_at: bool, now: Now) {
        if self.is_looked_at && !is_looked_at {
            for part in 0..self.parts.len() {
                self.close(part, now);
                // The rest of a list that is minutes old is not worth having.
                self.parts[part].pages = None;
            }
        }
        self.is_looked_at = is_looked_at;
    }

    /// Asks now for what would wait. What is open stays open.
    ///
    /// A [`Press`](Occasion::Press) asks for all that stopped, was refused or
    /// waits. The other occasions are for a way that was missing: nothing tells a
    /// wait that a tunnel is up again, so it would go on for as long as half a
    /// minute. They ask for what nothing answered and leave the rest as it is.
    /// What stopped needs a person: after a sign-in that failed, asking runs
    /// their program for it once more, which may open a browser. A server that
    /// answered knows how long it wants to be left alone.
    pub fn retry(&mut self, on: Occasion) {
        if on != Occasion::Press {
            for part in &mut self.parts {
                if part.is_cut_off {
                    (part.tries, part.doing) = (0, Doing::Due(Duration::ZERO));
                }
            }
            return;
        }
        if self.stopped.take().is_some() {
            self.news = self.news.max(News::Standing);
        }
        for part in &mut self.parts {
            (part.tries, part.lists) = (0, 0);
            if !matches!(part.doing, Doing::Asked(_)) {
                part.doing = Doing::Due(Duration::ZERO);
            }
        }
    }

    /// When `next` has something to say, if nothing is heard before.
    pub fn wakes(&self) -> Option<Duration> {
        if !self.closing.is_empty() {
            return Some(Duration::ZERO);
        }
        let when = |part: &Part| match &part.doing {
            Doing::Due(at) => Some(*at),
            Doing::Asked(asked) => Some(asked.until),
            Doing::Nothing => None,
        };
        let is_going = self.is_looked_at && self.stopped.is_none();
        self.parts.iter().filter_map(when).min().filter(|_| is_going)
    }

    /// The next thing to do, until there is none.
    pub fn next(&mut self, now: Now) -> Option<Step> {
        for part in 0..self.parts.len() {
            if matches!(&self.parts[part].doing, Doing::Asked(asked) if asked.until <= now.since) {
                self.give_up(part, now);
            }
        }
        if let Some(request) = self.closing.pop_front() {
            return Some(Step::Close(request));
        }
        if !self.is_looked_at || self.stopped.is_some() {
            return None;
        }
        let is_due = |part: &Part| matches!(part.doing, Doing::Due(at) if at <= now.since);
        let part = self.parts.iter().position(is_due)?;
        Some(self.ask(part, now))
    }

    fn ask(&mut self, at: usize, now: Now) -> Step {
        self.last += 1;
        let request = Request(self.last);
        let ends = self.chance.between(WATCHED.0, WATCHED.1);
        let part = &mut self.parts[at];
        let is_watched = self.every.is_none() && part.lists == 0 && part.pages.is_none();
        let version = self.list.version(at).filter(|_| is_watched);
        let (ask, watched, is_filling) = if let Some(version) = version {
            (part.listing.watch(version, ends.as_secs() as u32), true, false)
        } else if part.streams && self.every.is_none() && part.pages.is_none() {
            self.list.begin(at);
            (part.listing.stream(ends.as_secs() as u32), true, true)
        } else {
            let pages = part.pages.get_or_insert_with(|| Pages::new(part.listing.clone()));
            (pages.ask(), false, false)
        };
        let columns = Some(self.list.columns()).filter(|columns| !columns.is_empty());
        let columns = columns.unwrap_or(&self.known).clone();
        let watch = watched.then(|| {
            let decoder = Decoder::new(part.listing.reader(), columns);
            let ends = now.since + ends;
            Box::new(Watch { decoder, ends, began: None, is_filling, spoke: false, told: false })
        });
        let until = match &watch {
            None => now.since + PAGE_OVERDUE,
            Some(_) if is_filling => now.since + STREAM_SILENT,
            Some(watch) => watch.ends + OVERDUE,
        };
        part.is_cut_off = false;
        part.doing = Doing::Asked(Asked { request, until, is_over: false, watch });
        Step::Ask { request, ask, streams: watched }
    }

    /// Something is heard of a request.
    pub fn heard(&mut self, request: Request, heard: Heard, now: Now) {
        let is_its =
            |part: &Part| matches!(&part.doing, Doing::Asked(asked) if asked.request == request);
        let Some(at) = self.parts.iter().position(is_its) else { return };
        match heard {
            Heard::Stopped(why) | Heard::TooLong(why) => {
                self.over(at, now);
                self.stop(Status::unanswered(why), now);
            }
            Heard::Broke(why) => self.broke(at, why, now),
            Heard::Answer { code: 200..300, body, .. } => {
                if self.watch(at).is_some() {
                    self.began(at, now);
                    self.bytes(at, body, true, now);
                } else {
                    self.page(at, body, now);
                }
            }
            Heard::Answer { code, retry_after, body } => {
                let asked = self.over(at, now);
                self.refused(at, asked, Status::of_answer(code, retry_after, body), now);
            }
            Heard::Began => self.began(at, now),
            Heard::Bytes(bytes) => self.bytes(at, bytes, false, now),
            Heard::Ended if self.watch(at).is_some() => self.bytes(at, b"", true, now),
            Heard::Ended => self.broke(at, "The answer never came.", now),
        }
    }

    fn watch(&mut self, at: usize) -> Option<&mut Watch> {
        match &mut self.parts[at].doing {
            Doing::Asked(asked) => asked.watch.as_deref_mut(),
            _ => None,
        }
    }

    fn began(&mut self, at: usize, now: Now) {
        let Some(watch) = self.watch(at) else { return };
        watch.began = Some(now.since);
        // Not one that still brings the list: the rows are the old ones yet.
        if !watch.is_filling {
            if self.list.busy().is_some() || self.parts[at].is_read_again {
                self.news = self.news.max(News::Standing);
            }
            self.list.go_on(at);
            self.parts[at].is_read_again = false;
        }
    }

    /// A page of the list.
    fn page(&mut self, at: usize, body: &[u8], now: Now) {
        self.over(at, now);
        let Some(pages) = &mut self.parts[at].pages else { return };
        match pages.take(body) {
            Ok(None) => {}
            Ok(Some(table)) => {
                let before = self.list.columns().clone();
                self.list.list(at, table, now.clock);
                self.lay_out(at, &before, now);
                self.news = News::Rows;
                let part = &mut self.parts[at];
                part.pages = None;
                let is_watched = self.every.is_none() && part.lists == 0;
                if !is_watched || self.list.version(at).is_none() {
                    // No watch follows that would show how the server does.
                    (part.tries, part.lists) = (0, part.lists.saturating_sub(1));
                    self.again(at, now);
                }
            }
            Err(malformed) => {
                self.parts[at].pages = None;
                self.wait(at, Status::unanswered(&malformed.to_string()), now);
            }
        }
    }

    /// Some of a watch, or with `ends` the last of it.
    fn bytes(&mut self, at: usize, bytes: &[u8], ends: bool, now: Now) {
        let Some(watch) = self.watch(at) else { return };
        let mut events = Vec::new();
        let read = watch.decoder.take(bytes, &mut events);
        if ends {
            watch.decoder.finish(&mut events);
        }
        let columns = watch.decoder.columns().clone();
        let changes = events
            .iter()
            .any(|event| !matches!(event.what, What::Bookmark { .. } | What::Failed(_)));
        watch.spoke |= !bytes.is_empty();
        watch.told |= changes && !watch.is_filling;
        let was_filling = watch.is_filling;
        if let Doing::Asked(asked) = &mut self.parts[at].doing {
            asked.is_over = ends;
        }
        let before = self.list.columns().clone();
        if !was_filling && is_other(&before, &columns) {
            // The rows that are there have the old ones: all of them come anew.
            self.close(at, now);
            return self.list_again(at, now);
        }
        if !events.is_empty() {
            let news = if changes || was_filling { News::Rows } else { News::Standing };
            self.news = self.news.max(news);
        }
        let taken = self.list.take(at, events, &columns, now.clock);
        let is_filling = was_filling && self.list.version(at).is_none();
        if let Doing::Asked(Asked { until, watch: Some(watch), .. }) = &mut self.parts[at].doing {
            watch.is_filling = is_filling;
            if is_filling && watch.spoke {
                *until = now.since + STREAM_QUIET;
            } else if was_filling && !is_filling {
                *until = watch.ends + OVERDUE;
            }
        }
        self.lay_out(at, &before, now);
        if let Err(status) = taken {
            let asked = self.close(at, now);
            return self.refused(at, asked, status, now);
        }
        if let Err(malformed) = read {
            // A change is lost, and would be again: only a list has it.
            self.close(at, now);
            self.list.forget(at);
            return self.wait(at, Status::unanswered(&malformed.to_string()), now);
        }
        if was_filling && !is_filling && columns.is_empty() {
            // Nothing is there, and nobody said what it would look like.
            self.parts[at].streams = false;
            self.list.forget(at);
            self.close(at, now);
        } else if ends {
            self.ended(at, now);
        }
    }

    /// A watch came to its end.
    fn ended(&mut self, at: usize, now: Now) {
        let Some(asked) = self.over(at, now) else { return };
        let part = &mut self.parts[at];
        if asked.is_filling() {
            part.streams = false;
        } else if !asked.stood(now) {
            part.tries = if asked.told() { 1 } else { part.tries + 1 };
            let wait = self.chance.wait(part.tries, LONGEST_WAIT, None);
            part.doing = Doing::Due(now.since + wait);
        }
    }

    /// Its connection broke, or was never made. Half an event may have come: it
    /// is one that comes again.
    fn broke(&mut self, at: usize, why: &str, now: Now) {
        let asked = self.over(at, now);
        let part = &mut self.parts[at];
        if asked.as_ref().is_some_and(Asked::told) {
            part.tries = 0;
        }
        if asked.as_ref().is_some_and(Asked::is_filling) {
            part.streams = false;
        }
        self.wait(at, Status::unanswered(why), now);
    }

    /// Nothing was heard of it for too long.
    fn give_up(&mut self, at: usize, now: Now) {
        let Some(asked) = self.close(at, now) else { return };
        match asked.watch {
            Some(watch) if watch.is_filling => {
                // Quiet in the middle, it is how this server is; without a word,
                // it may be the way there.
                if watch.spoke {
                    self.refuse_streams();
                }
                self.parts[at].streams = false;
            }
            Some(_) => self.wait(at, Status::unanswered("The watch went silent."), now),
            None => self.wait(at, Status::unanswered("The server didn't answer in time."), now),
        }
    }

    /// The server refused what was `asked`, as its answer or in the middle of
    /// a watch.
    fn refused(&mut self, at: usize, asked: Option<Asked>, status: Status, now: Now) {
        let Some(asked) = asked else { return };
        let is_filling = asked.is_filling();
        let part = &mut self.parts[at];
        if is_filling {
            // Whatever it was, the list is asked for as a list next.
            part.streams = false;
            if refuses_streams(&status) {
                return self.refuse_streams();
            }
        }
        let is_watch = asked.watch.is_some();
        if status.is_passing() {
            self.wait(at, status, now);
        } else if status.is_gone() && (is_watch || part.pages.is_some()) {
            if !is_watch && !part.pages.as_mut().is_some_and(|pages| pages.refused(&status)) {
                part.pages = None;
                return self.wait(at, status, now);
            }
            if !is_filling {
                self.list_again(at, now);
            }
        } else if is_watch && matches!(status.code, 403 | 405) {
            part.lists = LISTS_FOR_A_WATCH;
            if !is_filling {
                self.again(at, now);
            }
        } else if status.is_forbidden() {
            (part.pages, part.doing) = (None, Doing::Nothing);
            self.list.refuse(at, status);
            self.news = News::Rows;
        } else {
            self.stop(status, now);
        }
    }

    /// The part's version is no good any more. The first time that is only what
    /// was to be expected.
    fn list_again(&mut self, at: usize, now: Now) {
        self.list.forget(at);
        let part = &mut self.parts[at];
        part.tries += 1;
        if part.tries > 1 {
            let wait = self.chance.wait(part.tries, LONGEST_WAIT, None);
            part.doing = Doing::Due(now.since + wait);
        }
    }

    /// `at` came with its columns. If they are others than `before`, the kind is
    /// another one, and the rows of the other parts are to come anew too.
    fn lay_out(&mut self, at: usize, before: &Arc<Columns>, now: Now) {
        if !is_other(before, self.list.columns()) {
            return;
        }
        for other in (0..self.parts.len()).filter(|other| *other != at) {
            if self.list.version(other).is_none() {
                continue;
            }
            self.list.forget(other);
            // One that waits still waits.
            if self.close(other, now).is_some() {
                self.list_again(other, now);
            }
        }
    }

    /// No list of this server streams.
    fn refuse_streams(&mut self) {
        self.streams_refused = true;
        self.parts.iter_mut().for_each(|part| part.streams = false);
    }

    /// The part is asked the same again, later.
    fn wait(&mut self, at: usize, status: Status, now: Now) {
        let part = &mut self.parts[at];
        part.tries += 1;
        let answered = status.code != 0;
        part.is_cut_off = !answered;
        let longest = if answered { LONGEST_WAIT } else { LONGEST_WAIT_UNANSWERED };
        let asked = status.retry_after.map(|count| seconds(count.into()));
        part.doing = Doing::Due(now.since + self.chance.wait(part.tries, longest, asked));
        // A connection that broke once is there again before anybody has read
        // that it did.
        if answered || part.tries > 1 {
            let was_shown = self.list.rows().is_some();
            self.list.wait(at, status);
            // It may have been the last one that nothing was heard of.
            let is_shown = self.list.rows().is_some();
            let news = if is_shown == was_shown { News::Standing } else { News::Rows };
            self.news = self.news.max(news);
        }
    }

    /// The part is listed again in half a minute, or as was said.
    fn again(&mut self, at: usize, now: Now) {
        let every = self.every.unwrap_or(AGAIN);
        let wait = self.chance.between(every, every + every / 5);
        let part = &mut self.parts[at];
        (part.doing, part.is_read_again) = (Doing::Due(now.since + wait), true);
        self.news = self.news.max(News::Standing);
    }

    fn stop(&mut self, status: Status, now: Now) {
        for part in 0..self.parts.len() {
            self.close(part, now);
        }
        self.stopped = Some(status);
        self.news = self.news.max(News::Standing);
    }

    /// The part's request, if it has one, is over: something else is due, at
    /// once unless somebody says otherwise.
    fn over(&mut self, at: usize, now: Now) -> Option<Asked> {
        let part = &mut self.parts[at];
        if !matches!(part.doing, Doing::Asked(_)) {
            return None;
        }
        let Doing::Asked(asked) = std::mem::replace(&mut part.doing, Doing::Due(now.since)) else {
            unreachable!("it was just looked at");
        };
        if asked.stood(now) {
            part.tries = 0;
        }
        Some(asked)
    }

    /// The same, and its connection is to be closed, if it is open yet.
    fn close(&mut self, at: usize, now: Now) -> Option<Asked> {
        let asked = self.over(at, now)?;
        if !asked.is_over {
            self.closing.push_back(asked.request);
        }
        Some(asked)
    }
}

/// Whether the rows that have the columns `ours` don't fit `theirs`.
fn is_other(ours: &Arc<Columns>, theirs: &Arc<Columns>) -> bool {
    !ours.is_empty() && !theirs.is_empty() && ours != theirs
}

impl Asked {
    /// Whether it is a watch the server took, and not only to end it.
    fn stood(&self, now: Now) -> bool {
        let began = self.watch.as_ref().and_then(|watch| watch.began);
        began.is_some_and(|began| now.since >= began + STOOD)
    }

    /// Whether it brought a change: its server does what it should.
    fn told(&self) -> bool {
        self.watch.as_ref().is_some_and(|watch| watch.told)
    }

    fn is_filling(&self) -> bool {
        self.watch.as_ref().is_some_and(|watch| watch.is_filling)
    }
}
