//! A list followed against a server that is made up, by a clock that is made up:
//! what is asked, when, and whether the rows are the server's in the end.

mod common;
#[path = "common/server.rs"]
mod server;

use std::collections::BTreeMap;
use std::time::Duration;

use common::Chance;
use overterm_kube_rows::follow::{Follow, News, Streams as Known};
use overterm_kube_rows::kind::Kind;
use overterm_kube_rows::list::List;
use overterm_kube_rows::scope::Scope;
use overterm_kube_rows::status::Status;
use overterm_kube_rows::wire::{Heard, Now, Occasion, Request, Step};
use server::{Answer, Asked, Server, Streams, Watch, failure, ms, refusal};

/// A follow, its server, and the connections between them.
struct World {
    server: Server,
    follow: Follow,
    since: Duration,
    open: BTreeMap<Request, Open>,
    /// What was asked, and when.
    asked: Vec<(Duration, String)>,
    closed: usize,
    /// Whether a connection may be over before it could be closed.
    is_careless: bool,
    /// The rows and what was said of them, as they were drawn last.
    drawn: (Vec<String>, (String, String, bool)),
}

enum Open {
    /// Not answered yet.
    Waits(overterm_kube_rows::ask::Ask),
    Watch(Watch, Duration),
}

const HOUR: Duration = Duration::from_secs(3600);

fn seconds(count: u64) -> Duration {
    Duration::from_secs(count)
}

fn follow(namespaces: &[&str], known: &Known) -> Follow {
    Follow::new(List::new(Kind::pods(), Scope::of(namespaces)), 7).knowing(known)
}

fn streaming() -> Known {
    let mut known = Known::default();
    known.learn(34);
    known
}

/// Three objects in two namespaces.
fn shop() -> Server {
    let mut server = Server::new();
    server.put("shop", "web-1", "Running");
    server.put("shop", "web-2", "Running");
    server.put("payments", "api-1", "Pending");
    server
}

impl World {
    fn new(server: Server, follow: Follow) -> Self {
        let mut world = Self {
            server,
            follow,
            since: seconds(1),
            open: BTreeMap::new(),
            asked: Vec::new(),
            closed: 0,
            is_careless: false,
            drawn: Default::default(),
        };
        world.drive();
        world
    }

    fn now(&self) -> Now {
        Now { since: self.since, clock: 1_793_700_000_000 + self.since.as_millis() as i64 }
    }

    /// Does what the follow says, until it says no more.
    fn drive(&mut self) {
        while let Some(step) = self.follow.next(self.now()) {
            match step {
                Step::Close(request) => {
                    let was_open = self.open.remove(&request).is_some();
                    assert!(was_open || self.is_careless, "it was over");
                    self.closed += 1;
                }
                Step::Ask { request, ask, streams } => {
                    let asked = Asked::of(&ask.path);
                    assert_eq!(streams, asked.is_watch());
                    for other in self.open.values() {
                        if let Open::Waits(other) = other {
                            assert_ne!(
                                Asked::of(&other.path).namespace,
                                asked.namespace,
                                "one is enough"
                            );
                        }
                    }
                    self.asked.push((self.since, ask.path.clone()));
                    assert!(self.open.insert(request, Open::Waits(ask)).is_none());
                }
            }
        }
        assert!(self.open.len() <= self.follow.list().parts().len(), "one is enough");
        assert!(
            self.follow.wakes().is_none_or(|at| at > self.since),
            "it said it had no more to say"
        );
        self.draw();
    }

    /// Whoever draws only looks when there is news.
    fn draw(&mut self) {
        let said = |status: Option<&Status>| status.map(ToString::to_string).unwrap_or_default();
        let list = self.follow.list();
        let standing =
            (said(list.busy()), said(self.follow.stopped()), self.follow.is_read_again());
        let rows = self.rows();
        match self.follow.news() {
            News::Rows => self.drawn = (rows, standing),
            News::Standing => {
                assert_eq!(self.drawn.0, rows, "rows without news");
                self.drawn.1 = standing;
            }
            News::Nothing => assert_eq!(self.drawn, (rows, standing), "a change without news"),
        }
    }

    fn rows(&self) -> Vec<String> {
        let rows = self.follow.list().rows().into_iter().flat_map(|rows| rows.iter());
        let status = self.follow.list().columns().find("Status").unwrap_or(1);
        rows.map(|row| format!("{} {}", row.id(), row.row().cell(status).text)).collect()
    }

    fn heard(&mut self, request: Request, heard: Heard) {
        self.follow.heard(request, heard, self.now());
        self.draw();
    }

    /// The requests not answered yet.
    fn waiting(&self) -> Vec<Request> {
        self.open
            .iter()
            .filter(|(_, open)| matches!(open, Open::Waits(_)))
            .map(|(request, _)| *request)
            .collect()
    }

    fn watches(&self) -> Vec<Request> {
        self.open
            .iter()
            .filter(|(_, open)| matches!(open, Open::Watch(..)))
            .map(|(request, _)| *request)
            .collect()
    }

    /// The server answers `request` as it should.
    fn answer(&mut self, request: Request) {
        let Some(Open::Waits(ask)) = self.open.remove(&request) else { panic!("nothing waits") };
        match self.server.answer(&ask) {
            Answer::Whole(code, body) => {
                self.heard(request, Heard::Answer { code, retry_after: None, body: &body });
            }
            Answer::Watch(watch) => {
                let ends = self.since + seconds(watch.seconds);
                self.open.insert(request, Open::Watch(watch, ends));
                self.heard(request, Heard::Began);
            }
        }
    }

    /// The server answers it with a refusal or a failure.
    fn refuse(&mut self, request: Request, code: u16, retry_after: Option<&str>) {
        self.open.remove(&request).expect("it is open");
        self.heard(request, Heard::Answer { code, retry_after, body: &refusal(code, "Refused") });
    }

    fn breaks(&mut self, request: Request) {
        self.open.remove(&request).expect("it is open");
        self.heard(request, Heard::Broke("connection refused"));
    }

    fn ends(&mut self, request: Request) {
        self.open.remove(&request).expect("it is open");
        self.heard(request, Heard::Ended);
    }

    /// The server says on `request` what happened since.
    fn tell(&mut self, request: Request) {
        let Some(Open::Watch(watch, _)) = self.open.get_mut(&request) else { return };
        let said = self.server.tell(watch);
        if !said.is_empty() {
            self.heard(request, Heard::Bytes(&said));
        }
    }

    /// The server does all it should, at once.
    fn settle(&mut self) {
        loop {
            self.drive();
            let waiting = self.waiting();
            waiting.iter().for_each(|request| self.answer(*request));
            self.watches().into_iter().for_each(|request| self.tell(request));
            if waiting.is_empty() && self.follow.wakes().is_none_or(|at| at > self.since) {
                return self.drive();
            }
        }
    }

    /// Time goes by, and `each` time something is due the server does all it
    /// should, or something else.
    fn pass_with(&mut self, time: Duration, mut each: impl FnMut(&mut Self)) {
        let until = self.since + time;
        loop {
            each(self);
            let due =
                |open: &Open| if let Open::Watch(_, ends) = open { Some(*ends) } else { None };
            let ends = self.open.values().filter_map(due).min();
            let next = self.follow.wakes().into_iter().chain(ends).min();
            let Some(next) = next.filter(|next| *next <= until) else {
                self.since = until;
                return;
            };
            self.since = self.since.max(next);
            for request in self.watches() {
                if matches!(self.open[&request], Open::Watch(_, ends) if ends <= self.since) {
                    self.ends(request);
                }
            }
        }
    }

    fn pass(&mut self, time: Duration) {
        self.pass_with(time, Self::settle);
    }

    /// Time goes by, and every answer is what `each` makes of it.
    fn pass_refusing(&mut self, time: Duration, each: impl Fn(&mut Self, Request)) {
        self.pass_with(time, |world| {
            world.drive();
            while !world.waiting().is_empty() {
                world.waiting().into_iter().for_each(|request| each(world, request));
                world.drive();
            }
        });
    }

    /// The paths asked for since the last time, without what is the same in all.
    fn asks(&mut self) -> Vec<String> {
        let short = |(_, path): (Duration, String)| {
            let asked = Asked::of(&path);
            let what = match (asked.is_stream(), asked.version(), asked.query.get("continue")) {
                (true, _, _) => "stream".into(),
                (_, Some(version), _) => format!("watch {version}"),
                (_, _, Some(next)) => format!("list {next}"),
                _ => "list".into(),
            };
            asked.namespace.map_or(what.clone(), |namespace| format!("{namespace}: {what}"))
        };
        self.asked.drain(..).map(short).collect()
    }

    /// How long after one another the asks came.
    fn gaps(&mut self) -> Vec<f64> {
        let times: Vec<_> = self.asked.drain(..).map(|(at, _)| at.as_secs_f64()).collect();
        times.windows(2).map(|two| two[1] - two[0]).collect()
    }

    fn busy(&self) -> Option<u16> {
        self.follow.list().busy().map(|status| status.code)
    }
}

#[test]
fn a_list_is_asked_for_once_and_then_watched() {
    let mut world = World::new(shop(), follow(&["shop"], &Known::default()));
    assert!(world.follow.list().rows().is_none(), "nothing is shown before it is there");
    world.settle();
    assert_eq!(world.rows(), ["shop/web-1 Running", "shop/web-2 Running"]);
    assert_eq!(world.asked[0].1, "/api/v1/namespaces/shop/pods?limit=500&includeObject=None");
    assert_eq!(world.asks(), ["shop: list", "shop: watch 4"]);
    world.server.put("shop", "web-3", "Pending");
    world.server.put("shop", "web-3", "Running");
    world.server.delete("shop", "web-1");
    world.server.put("payments", "api-2", "Running");
    world.settle();
    assert_eq!(world.rows(), ["shop/web-2 Running", "shop/web-3 Running"]);
    assert_eq!(world.asks(), [""; 0]);
    // The server ends each watch after five to ten minutes: the next goes on.
    world.pass(HOUR);
    let asks = world.asks();
    assert!((6..=12).contains(&asks.len()), "{asks:?}");
    assert!(asks.iter().all(|ask| ask == "shop: watch 7"), "{asks:?}");
    assert_eq!((world.busy(), world.closed, world.open.len()), (None, 0, 1));
}

#[test]
fn a_list_comes_in_pages_of_one_moment() {
    let mut server = shop();
    server.page = 2;
    server.put("shop", "web-3", "Running");
    let mut world = World::new(server, follow(&[], &Known::default()));
    world.answer(world.waiting()[0]);
    world.server.delete("shop", "web-3");
    assert!(world.follow.list().rows().is_none(), "half a list is none");
    world.settle();
    assert_eq!(world.asks(), ["list", "list 5-2", "watch 5"]);
    assert_eq!(world.rows(), world.server.truth(&[]));
    // The place of the next page is forgotten: from the start, at once, and
    // after some times of that later.
    world.server.put("shop", "web-4", "Running");
    let mut again = World::new(world.server, follow(&[], &Known::default()));
    for _ in 0..3 {
        again.answer(again.waiting()[0]);
        again.server.put("shop", "web-5", "Running");
        again.server.forget();
        again.drive();
        again.answer(again.waiting()[0]);
        assert_eq!(again.busy(), None);
        again.pass_with(seconds(2), World::drive);
    }
    again.answer(again.waiting()[0]);
    again.server.put("shop", "web-5", "Running");
    again.server.forget();
    again.drive();
    again.answer(again.waiting()[0]);
    assert_eq!(again.busy(), Some(410));
    again.pass(seconds(5));
    assert_eq!((again.rows(), again.busy()), (again.server.truth(&[]), None));
}

#[test]
fn a_server_that_streams_is_asked_once() {
    let mut server = shop();
    server.streams = Streams::Serves;
    let mut world = World::new(server, follow(&["shop"], &streaming()));
    world.settle();
    assert_eq!(world.asks(), ["shop: stream"]);
    assert_eq!(world.rows(), ["shop/web-1 Running", "shop/web-2 Running"]);
    assert_eq!(world.follow.list().columns().len(), 2);
    world.server.delete("shop", "web-1");
    world.pass(HOUR);
    assert_eq!(world.rows(), ["shop/web-2 Running"]);
    let asks = world.asks();
    assert!(asks.iter().all(|ask| ask == "shop: watch 5"), "goes on from there: {asks:?}");
    // Too old: the list again, as it came the first time.
    let watch = world.watches()[0];
    world.server.put("shop", "web-3", "Running");
    world.heard(watch, Heard::Bytes(&failure(410, "Expired")));
    assert_eq!(world.rows(), ["shop/web-2 Running"], "what was there stays");
    world.settle();
    assert_eq!(world.asks(), ["shop: stream"]);
    assert_eq!(world.rows(), ["shop/web-2 Running", "shop/web-3 Running"]);
}

/// A server that says it streams and refuses is asked once for all the lists.
#[test]
fn a_server_that_refuses_to_stream_is_asked_for_lists() {
    let mut known = streaming();
    let mut world = World::new(shop(), follow(&["shop", "payments"], &known));
    world.answer(world.waiting()[0]);
    world.settle();
    assert_eq!(world.rows(), world.server.truth(&[]));
    let asks = world.asks();
    assert_eq!(asks[..3], ["payments: stream", "shop: stream", "payments: list"], "{asks:?}");
    known.heed(&world.follow);
    assert!(!known.are_served());
    known.learn(34);
    assert!(!known.are_served(), "it is the same server");
    let mut next = World::new(world.server, follow(&["shop"], &known));
    next.settle();
    assert_eq!(next.asks(), ["shop: list", "shop: watch 4"]);
    known.learn(35);
    assert!(known.are_served(), "it may by now");
    known.learn(33);
    assert!(!known.are_served() && !Known::default().are_served());
}

#[test]
fn a_stream_that_never_ends_its_list_is_given_up() {
    for (streams, after, refused) in [(Streams::NeverEnds, 5, true), (Streams::IsSilent, 30, false)]
    {
        let mut server = shop();
        server.streams = streams;
        let mut world = World::new(server, follow(&["shop"], &streaming()));
        world.settle();
        world.pass(seconds(after - 1));
        assert!(world.follow.list().rows().is_none(), "nobody said that these were all");
        assert_eq!((world.asks().len(), world.closed), (1, 0));
        world.pass(seconds(2));
        assert_eq!(world.rows(), ["shop/web-1 Running", "shop/web-2 Running"]);
        assert_eq!(
            (world.asks(), world.closed),
            (vec!["shop: list".into(), "shop: watch 4".into()], 1)
        );
        let mut known = streaming();
        known.heed(&world.follow);
        assert_eq!(known.are_served(), !refused, "{streams:?}");
    }
    // A great list that keeps coming is not.
    let mut server = shop();
    server.streams = Streams::IsSilent;
    let mut world = World::new(server, follow(&["shop"], &streaming()));
    let request = world.waiting()[0];
    world.answer(request);
    for name in 0..20 {
        world.since += seconds(4);
        let one = format!(
            r#"{{"type":"ADDED","object":{{"kind":"Table","metadata":{{"resourceVersion":"9"}},"columnDefinitions":[{{"name":"Name"}}],"rows":[{{"cells":["{name}"]}}]}}}}"#
        );
        world.heard(request, Heard::Bytes(format!("{one}\n").as_bytes()));
        world.drive();
    }
    assert_eq!((world.asks().len(), world.closed), (1, 0));
}

#[test]
fn an_empty_list_that_streams_has_its_columns() {
    // The server says them with the end of the list; or a list does; or they
    // are known from another list of the kind.
    let mut known = streaming();
    for (hides, asks) in
        [(false, vec!["x: stream"]), (true, vec!["x: stream", "x: list", "x: watch 4"])]
    {
        let mut server = shop();
        (server.streams, server.hides_columns) = (Streams::Serves, hides);
        let mut world = World::new(server, follow(&["x"], &known));
        world.settle();
        assert_eq!(world.asks(), asks);
        assert_eq!(world.follow.list().rows().map(|rows| rows.columns().len()), Some(2));
    }
    let mut server = shop();
    (server.streams, server.hides_columns) = (Streams::Serves, true);
    let mut world = World::new(server, follow(&["shop"], &known));
    world.settle();
    known.heed(&world.follow);
    let mut world = World::new(world.server, follow(&["x"], &known));
    world.settle();
    assert_eq!(world.asks(), ["x: stream"]);
    assert_eq!(world.follow.list().rows().map(|rows| rows.columns().len()), Some(2));
}

/// As the answer to a watch, or in the middle of one.
#[test]
fn what_is_kept_of_metadata_is_kept_of_every_change() {
    for known in [Known::default(), streaming()] {
        let follow = follow(&["shop", "payments"], &known);
        let mut world =
            World::new(shop(), follow.keeping(|metadata| vec![Some(metadata.get().into())]));
        world.settle();
        world.server.put("shop", "web-3", "Pending");
        world.server.put("payments", "api-1", "Running");
        world.settle();
        let rows: Vec<_> = world.follow.list().rows().unwrap().iter().collect();
        assert_eq!(rows.len(), 4);
        for row in rows {
            let namespace = format!(r#"{{"namespace":"{}"}}"#, row.id().namespace.unwrap());
            assert_eq!(row.row().kept().collect::<Vec<_>>(), [Some(&*namespace)]);
        }
        assert!(world.asked.iter().all(|(_, path)| path.contains("includeObject=Metadata")));
    }
}

#[test]
fn a_version_too_old_lists_again() {
    let mut world = World::new(shop(), follow(&["shop"], &Known::default()));
    world.settle();
    world.pass(seconds(60));
    world.asks();
    world.server.put("shop", "web-3", "Running");
    world.server.forget();
    world.ends(world.watches()[0]);
    world.settle();
    assert_eq!(world.asks(), ["shop: watch 4", "shop: list", "shop: watch 5"], "at once");
    assert_eq!((world.rows(), world.busy()), (world.server.truth(&["shop"]), None));
    // A server that lists and calls its own version too old, always.
    let refuse = |world: &mut World, request| match &world.open[&request] {
        Open::Waits(ask) if Asked::of(&ask.path).is_watch() => world.refuse(request, 410, None),
        _ => world.answer(request),
    };
    world.pass(seconds(60));
    world.ends(world.watches()[0]);
    world.asks();
    world.pass_refusing(seconds(600), refuse);
    let count = world.asks().len();
    assert!((200..340).contains(&count), "two asks every four seconds, not more: {count}");
}

#[test]
fn a_busy_server_is_waited_for_as_long_as_it_says() {
    let mut world = World::new(shop(), follow(&["shop"], &Known::default()));
    world.refuse(world.waiting()[0], 429, Some("3"));
    assert_eq!((world.busy(), world.rows().len()), (Some(429), 0));
    let again = world.follow.again_at().expect("it is asked again");
    assert!((3.0..=3.75).contains(&(again - world.since).as_secs_f64()), "{again:?}");
    world.pass(ms(2990));
    assert_eq!(world.asked.len(), 1);
    world.pass(ms(800));
    assert_eq!(
        (world.asks(), world.busy()),
        (vec!["shop: list".into(), "shop: list".into(), "shop: watch 4".into()], None)
    );
    assert_eq!(world.follow.again_at(), None);
    // On a watch: from where it got to, and the rows stay.
    world.pass(seconds(60));
    world.ends(world.watches()[0]);
    world.drive();
    world.refuse(world.waiting()[0], 503, None);
    assert_eq!((world.busy(), world.rows().len()), (Some(503), 2));
    world.pass(seconds(1));
    assert_eq!(world.asks(), ["shop: watch 4", "shop: watch 4"]);
    assert_eq!(world.busy(), None, "the server took it, and has nothing to say yet");
}

/// Never sooner than a moment, always later than before, up to a longest wait.
#[test]
fn a_failing_server_is_asked_less_and_less() {
    let slowly = |world: &mut World, request| {
        world.since += seconds(3);
        world.refuse(request, 500, None);
    };
    for (each, takes, longest) in [
        (
            &(|world: &mut World, request| world.refuse(request, 500, None))
                as &dyn Fn(&mut World, Request),
            0.0,
            5.0,
        ),
        (&slowly, 3.0, 5.0),
        (&|world: &mut World, request| world.refuse(request, 429, Some("0")), 0.0, 5.0),
        (&|world: &mut World, request| world.breaks(request), 0.0, 30.0),
    ] {
        for watches in [false, true] {
            let mut world = World::new(shop(), follow(&["shop"], &Known::default()));
            if watches {
                world.settle();
                world.pass(seconds(60));
                world.breaks(world.watches()[0]);
                world.asks();
            }
            world.pass_refusing(HOUR, each);
            let gaps: Vec<_> = world.gaps().iter().map(|gap| gap - takes).collect();
            for (at, gap) in gaps.iter().enumerate() {
                let most = f64::min(0.2 * 2_f64.powi(at as i32 + i32::from(watches)), longest);
                assert!((most / 2.0..=most + 1e-6).contains(gap), "{at}: {gap} of {most}");
            }
            assert!(gaps.len() > 100, "and never given up: {}", gaps.len());
            world.pass(seconds(40));
            assert_eq!((world.rows(), world.busy()), (world.server.truth(&["shop"]), None));
        }
    }
}

#[test]
fn a_connection_that_breaks_once_is_not_worth_a_word() {
    let mut world = World::new(shop(), follow(&["shop"], &Known::default()));
    world.settle();
    world.pass(seconds(60));
    world.breaks(world.watches()[0]);
    assert_eq!(world.busy(), None);
    world.pass_refusing(ms(250), World::breaks);
    assert_eq!(world.busy(), Some(0));
    assert_eq!(
        world.follow.list().busy().map(ToString::to_string),
        Some("connection refused".into())
    );
    world.pass(seconds(2));
    assert_eq!(world.busy(), None);
    assert!(
        world.asks().iter().skip(2).all(|ask| ask == "shop: watch 4"),
        "nothing was lost by it"
    );
}

/// Its own end is no failure; only one that comes at once, again and again, is
/// waited for.
#[test]
fn a_watch_that_ends_at_once_is_not_begun_at_once() {
    let mut world = World::new(shop(), follow(&["shop"], &Known::default()));
    world.settle();
    world.asks();
    let end = |world: &mut World, tells: bool| {
        world.pass_refusing(seconds(300), |world, request| {
            world.answer(request);
            if tells {
                world.server.put("shop", "web-1", "Again");
                world.tell(request);
            }
            world.ends(request);
            assert_eq!(world.busy(), None);
        });
        world.gaps()
    };
    world.ends(world.watches()[0]);
    let gaps = end(&mut world, false);
    assert!(gaps[0] < 0.5 && gaps.iter().skip(6).all(|gap| (2.5..=5.0).contains(gap)), "{gaps:?}");
    // One that tells something each time does what it should.
    let gaps = end(&mut world, true);
    assert!(gaps.iter().skip(1).all(|gap| (0.1..=0.2).contains(gap)), "{gaps:?}");
}

#[test]
fn what_a_person_has_to_see_to_is_said_once() {
    let refuse = |code| move |world: &mut World, request| world.refuse(request, code, None);
    for (code, watches) in
        [(401, false), (401, true), (404, false), (404, true), (400, false), (302, true)]
    {
        let mut world = World::new(shop(), follow(&["shop", "payments"], &Known::default()));
        if watches {
            world.settle();
            world.pass(seconds(60));
            world.ends(world.watches()[0]);
            world.drive();
        }
        world.refuse(world.waiting()[0], code, None);
        assert_eq!(world.follow.stopped().map(|status| status.code), Some(code));
        world.asks();
        world.pass_refusing(HOUR * 24, refuse(code));
        assert_eq!(
            (world.asks(), world.open.len(), world.follow.wakes()),
            (vec![], 0, None),
            "{code}"
        );
        assert_eq!(world.rows().len(), if watches { 3 } else { 0 }, "what was there stays");
        world.follow.retry(Occasion::Press);
        world.settle();
        assert_eq!((world.rows(), world.follow.stopped()), (world.server.truth(&[]), None));
    }
    // A sign-in, as whoever holds the connection says it.
    let mut world = World::new(shop(), follow(&["shop"], &streaming()));
    let request = world.waiting()[0];
    world.open.remove(&request);
    world.heard(request, Heard::Stopped("Sign in first."));
    world.pass(HOUR);
    assert_eq!(world.follow.stopped().map(ToString::to_string), Some("Sign in first.".into()));
    assert_eq!(world.asks(), ["shop: stream"]);
}

#[test]
fn a_namespace_that_refuses_is_left_out() {
    let mut server = shop();
    server.refuses = vec![Some("payments".into())];
    let mut world = World::new(server, follow(&["shop", "payments"], &Known::default()));
    world.pass(HOUR);
    assert_eq!(world.rows(), ["shop/web-1 Running", "shop/web-2 Running"]);
    let refused: Vec<_> =
        world.follow.list().refused().map(|(namespace, status)| (namespace, status.code)).collect();
    assert_eq!(refused, [(Some("payments"), 403)]);
    let asks = world.asks();
    assert_eq!(asks.iter().filter(|ask| ask.starts_with("payments")).count(), 1, "{asks:?}");
    world.server.refuses.clear();
    world.follow.retry(Occasion::Press);
    world.settle();
    assert_eq!(world.rows(), world.server.truth(&[]));
    assert_eq!(
        (world.follow.list().refused().count(), world.asks()),
        (0, vec!["payments: list".into(), "payments: watch 4".into()])
    );
    // All of them.
    world.server.refuses = vec![None];
    let mut all = World::new(world.server, follow(&[], &streaming()));
    all.pass(HOUR);
    assert!(all.follow.list().is_refused() && all.follow.list().rows().is_none());
    assert_eq!((all.asks(), all.follow.wakes()), (vec!["stream".into(), "list".into()], None));
}

/// It starts over: no long wait is left of the failures before, and a watch
/// that was refused is tried again.
#[test]
fn a_person_who_tries_again_doesnt_wait() {
    let mut world = World::new(shop(), follow(&["shop"], &Known::default()));
    world.pass_refusing(seconds(60), |world, request| world.refuse(request, 503, None));
    let since = world.since;
    assert!(world.follow.again_at().expect("it waits") > since + seconds(1));
    world.follow.retry(Occasion::Press);
    world.drive();
    world.refuse(world.waiting()[0], 503, None);
    world.drive();
    assert!(world.follow.again_at().expect("it waits") <= since + ms(200));
    let mut server = shop();
    server.refuses_watches = true;
    let mut world = World::new(server, follow(&["shop"], &Known::default()));
    world.pass(seconds(60));
    world.server.refuses_watches = false;
    world.asks();
    world.follow.retry(Occasion::Press);
    world.settle();
    assert_eq!(world.asks(), ["shop: watch 4"]);
    assert!(!world.follow.is_read_again());
}

#[test]
fn a_window_or_a_network_brings_back_only_what_was_cut_off() {
    for occasion in [Occasion::Front, Occasion::Network] {
        // The way was missing, and the wait has grown long.
        let mut world = World::new(shop(), follow(&["shop", "payments"], &Known::default()));
        world.pass_refusing(seconds(300), World::breaks);
        let since = world.since;
        assert!(world.follow.again_at().expect("it waits") > since + seconds(1));
        world.asks();
        world.follow.retry(occasion);
        world.drive();
        // A tunnel takes a moment, so the next wait is short again.
        world.breaks(world.waiting()[0]);
        assert!(world.follow.again_at().is_none_or(|at| at <= since + ms(200)));
        world.follow.retry(occasion);
        world.settle();
        assert_eq!((world.since, world.rows()), (since, world.server.truth(&[])));
        // Nothing waits: what is open stays open.
        world.asks();
        let open = world.watches();
        world.follow.retry(occasion);
        world.settle();
        assert_eq!((world.asks(), world.watches()), (vec![], open));

        // What a person has to see to.
        let stopped = Heard::Stopped("Sign in first.");
        let answer = |code| Heard::Answer { code, retry_after: None, body: b"" };
        for heard in [stopped, answer(401), answer(404), answer(302)] {
            let mut world = World::new(shop(), follow(&["shop", "payments"], &Known::default()));
            let request = world.waiting()[0];
            world.open.remove(&request);
            world.heard(request, heard);
            world.drive();
            world.asks();
            world.follow.retry(occasion);
            world.pass(HOUR);
            assert_eq!(world.asks(), [""; 0], "{heard:?}");
            assert!(world.follow.stopped().is_some() && world.follow.wakes().is_none());
            world.follow.retry(Occasion::Press);
            world.settle();
            assert_eq!(world.rows(), world.server.truth(&[]));
        }

        // A server that said how long, and one that said no.
        let mut world = World::new(shop(), follow(&["shop", "payments"], &Known::default()));
        let asked = world.waiting();
        world.breaks(asked[0]);
        world.refuse(asked[1], 403, None);
        world.drive();
        world.since = world.follow.wakes().expect("one waits");
        world.drive();
        world.refuse(world.waiting()[0], 503, Some("50"));
        world.asks();
        world.follow.retry(occasion);
        world.pass(seconds(49));
        assert_eq!(world.asks(), [""; 0]);
        world.follow.retry(Occasion::Press);
        world.drive();
        assert_eq!(world.asks().len(), 2);

        // One that is read every so often is not read for each look at the window.
        let every = follow(&["shop"], &Known::default()).listed_every(seconds(300));
        let mut world = World::new(shop(), every);
        world.breaks(world.waiting()[0]);
        world.pass(seconds(60));
        world.asks();
        world.follow.retry(occasion);
        world.pass(seconds(60));
        assert_eq!(world.asks(), [""; 0]);
    }
}

/// A role may read a list and not watch it.
#[test]
fn what_may_not_be_watched_is_listed_again() {
    for known in [Known::default(), streaming()] {
        let mut server = shop();
        (server.refuses_watches, server.streams) = (true, Streams::Serves);
        let mut world = World::new(server, follow(&["shop"], &known));
        world.settle();
        assert!(world.follow.is_read_again() && world.busy().is_none());
        world.asks();
        world.server.put("shop", "web-3", "Running");
        world.pass(seconds(37));
        assert_eq!((world.asks(), world.rows().len()), (vec!["shop: list".into()], 3));
        world.pass(HOUR);
        let asks = world.asks();
        let watches = asks.iter().filter(|ask| ask.contains("watch")).count();
        assert!(
            (90..=120).contains(&(asks.len() - watches)) && (8..=12).contains(&watches),
            "{asks:?}"
        );
        // It may, by now.
        world.server.refuses_watches = false;
        world.pass(seconds(400));
        world.asks();
        world.pass(seconds(200));
        assert_eq!((world.asks(), world.follow.is_read_again()), (vec![], false));
    }
}

/// One of more kinds than there are watches for.
#[test]
fn a_list_may_be_read_every_so_often() {
    for known in [Known::default(), streaming()] {
        let mut server = shop();
        server.streams = Streams::Serves;
        let every = follow(&["shop"], &known).listed_every(seconds(300));
        let mut world = World::new(server, every);
        world.settle();
        world.asks();
        world.server.put("shop", "web-3", "Running");
        world.pass(seconds(299));
        assert_eq!((world.asks().len(), world.rows().len()), (0, 2));
        world.pass(seconds(62));
        assert_eq!((world.asks(), world.rows().len()), (vec!["shop: list".into()], 3));
        world.pass(HOUR);
        let asks = world.asks();
        assert!((10..=12).contains(&asks.len()), "{asks:?}");
        assert!(asks.iter().all(|ask| ask == "shop: list"), "{asks:?}");
        // A person asks for it, and nothing is watched for that.
        world.follow.retry(Occasion::Press);
        world.settle();
        world.pass(seconds(299));
        assert_eq!(world.asks(), ["shop: list"]);
        assert!(world.follow.is_read_again() && world.busy().is_none());
    }
}

#[test]
fn a_list_without_a_version_is_never_watched() {
    let mut server = shop();
    server.is_unversioned = true;
    let mut world = World::new(server, follow(&["shop"], &Known::default()));
    world.settle();
    assert!(world.follow.is_read_again());
    world.server.put("shop", "web-3", "Running");
    world.pass(HOUR);
    let asks = world.asks();
    assert!(
        (100..=121).contains(&asks.len()) && asks.iter().all(|ask| ask == "shop: list"),
        "{asks:?}"
    );
    assert_eq!(world.rows().len(), 3);
}

#[test]
fn nothing_is_asked_for_what_nobody_looks_at() {
    let mut world = World::new(shop(), follow(&["shop", "payments"], &Known::default()));
    world.settle();
    world.asks();
    let look = |world: &mut World, looks| {
        let now = world.now();
        world.follow.look(looks, now);
    };
    look(&mut world, false);
    world.pass(HOUR);
    assert_eq!(
        (world.asks(), world.closed, world.open.len(), world.follow.wakes()),
        (vec![], 2, 0, None)
    );
    assert_eq!(world.rows().len(), 3, "what was there is there");
    world.server.put("shop", "web-3", "Running");
    look(&mut world, true);
    world.settle();
    assert_eq!(world.asks(), ["payments: watch 4", "shop: watch 4"], "it goes on from there");
    assert_eq!(world.rows(), world.server.truth(&[]));
    // Looking away and back is no way past a wait.
    let payments = world.watches()[0];
    world.breaks(payments);
    for _ in 0..8 {
        world.pass_refusing(seconds(4), |world, request| world.refuse(request, 503, None));
    }
    let due = world.follow.again_at().expect("it waits");
    let count = world.asked.iter().filter(|(_, path)| path.contains("payments")).count();
    for _ in 0..10 {
        look(&mut world, false);
        world.drive();
        look(&mut world, true);
        world.drive();
    }
    let since = |world: &World| {
        world.asked.iter().filter(|(_, path)| path.contains("payments")).count() - count
    };
    assert_eq!((since(&world), world.follow.again_at()), (0, Some(due)));
}

/// A connection may be gone and nobody told of it.
#[test]
fn what_nothing_is_heard_of_is_given_up() {
    let mut world = World::new(shop(), follow(&["shop"], &Known::default()));
    world.pass_with(seconds(89), World::drive);
    assert_eq!((world.asked.len(), world.closed), (1, 0));
    world.pass_with(ms(1100), World::drive);
    world.pass(seconds(3));
    assert_eq!((world.closed, world.rows().len(), world.busy()), (1, 2, None));
    // The watch says no more, not even that it ends.
    world.server.put("shop", "web-3", "Running");
    let request = world.watches()[0];
    let Some(Open::Watch(_, ends)) = world.open.get_mut(&request) else { panic!("a watch") };
    *ends += HOUR;
    world.asks();
    world.pass_with(seconds(631), |world| {
        world.drive();
        world.waiting().into_iter().for_each(|request| world.answer(request));
    });
    world.pass(seconds(1));
    assert_eq!((world.asks(), world.closed), (vec!["shop: watch 4".into()], 2));
    assert_eq!(world.rows(), world.server.truth(&["shop"]));
}

#[test]
fn what_makes_no_sense_is_asked_again() {
    let mut world = World::new(shop(), follow(&["shop"], &Known::default()));
    let request = world.waiting()[0];
    world.open.remove(&request);
    world.heard(
        request,
        Heard::Answer { code: 200, retry_after: None, body: b"<html>Sign in</html>" },
    );
    world.pass(seconds(1));
    assert_eq!((world.rows().len(), world.asks().len()), (2, 3));
    // An event that can't be read is a change that is lost: a list has it.
    world.server.put("shop", "web-3", "Running");
    let request = world.watches()[0];
    let Some(Open::Watch(watch, _)) = world.open.get_mut(&request) else { panic!("a watch") };
    let mut said = world.server.tell(watch);
    said.extend(b"{\"type\":\"ADDED\",\"obj\n");
    world.heard(request, Heard::Bytes(&said));
    assert_eq!(world.rows().len(), 3, "what came before it is there");
    world.server.delete("shop", "web-1");
    world.pass(seconds(1));
    assert_eq!(
        (world.asks(), world.closed),
        (vec!["shop: list".into(), "shop: watch 6".into()], 1)
    );
    assert_eq!(world.rows(), world.server.truth(&["shop"]));
}

/// Someone changed the definition of the kind while its list is open.
#[test]
fn other_columns_bring_every_row_anew() {
    let mut world = World::new(shop(), follow(&["shop", "payments"], &Known::default()));
    world.settle();
    world.pass(seconds(60));
    world.asks();
    world.server.is_wide = true;
    world.watches().into_iter().for_each(|request| world.ends(request));
    world.settle();
    assert_eq!(world.follow.list().columns().len(), 2, "nobody said so yet");
    world.server.put("shop", "web-3", "Pending");
    world.settle();
    assert_eq!(world.follow.list().columns().len(), 3);
    assert_eq!(world.rows(), world.server.truth(&[]));
    let lists = world.asks().into_iter().filter(|ask| ask.ends_with("list")).collect::<Vec<_>>();
    assert_eq!(lists, ["shop: list", "payments: list"], "the other one's rows too, once each");
    // A server that says it otherwise in a list than in a watch, always.
    world.pass(seconds(60));
    world.asks();
    world.pass_refusing(seconds(600), |world, request| {
        let Open::Waits(ask) = &world.open[&request] else { unreachable!() };
        world.server.is_wide = !Asked::of(&ask.path).is_watch();
        world.answer(request);
        world.server.put("shop", "web-3", "Again");
        world.watches().into_iter().for_each(|request| world.tell(request));
    });
    assert!(world.asks().len() < 1000, "it is not asked without a pause");
}

/// What a server says last may be whole without its newline, and an answer may
/// come in one piece where a stream was asked for.
#[test]
fn a_connection_that_is_over_is_not_closed() {
    for ends in [false, true] {
        for said in
            [failure(410, "Expired"), failure(500, "InternalError"), b"{\"type\":\n".to_vec()]
        {
            let mut world = World::new(shop(), follow(&["shop"], &Known::default()));
            world.answer(world.waiting()[0]);
            world.drive();
            let request = world.waiting()[0];
            world.open.remove(&request);
            let said = said.trim_ascii_end();
            if ends {
                world.heard(request, Heard::Bytes(said));
                world.heard(request, Heard::Ended);
            } else {
                world.heard(request, Heard::Answer { code: 200, retry_after: None, body: said });
            }
            world.pass(seconds(3));
            assert_eq!((world.closed, world.open.len(), world.busy()), (0, 1, None));
            assert_eq!(world.rows(), world.server.truth(&["shop"]));
        }
    }
}

#[test]
fn what_comes_late_is_passed_over() {
    let mut world = World::new(shop(), follow(&["shop"], &Known::default()));
    let first = world.waiting()[0];
    world.settle();
    let watch = world.watches()[0];
    let rows = world.rows();
    for request in [first, watch] {
        if request == watch {
            world.follow.look(false, world.now());
            world.drive();
        }
        for heard in [
            Heard::Began,
            Heard::Bytes(b"{\n"),
            Heard::Ended,
            Heard::Broke("late"),
            Heard::Stopped("late"),
            Heard::Answer { code: 401, retry_after: None, body: b"" },
            Heard::Answer { code: 200, retry_after: None, body: b"{}" },
        ] {
            world.heard(request, heard);
        }
    }
    assert_eq!((world.rows(), world.busy(), world.follow.stopped().is_none()), (rows, None, true));
}

/// Watches that begin together don't end together, nor wait alike.
#[test]
fn no_two_are_alike() {
    let mut world = World::new(shop(), follow(&["a", "b", "c", "d", "e", "f"], &Known::default()));
    world.waiting().into_iter().for_each(|request| world.breaks(request));
    world.pass_refusing(ms(300), World::answer);
    let times: std::collections::BTreeSet<_> = world.asked.iter().map(|(at, _)| *at).collect();
    assert_eq!(times.len(), 7, "all at first, then each at its own time");
    let ends = world.asked.iter().map(|(_, path)| Asked::of(path)).filter(Asked::is_watch);
    let ends: std::collections::BTreeSet<_> =
        ends.map(|asked| asked.query["timeoutSeconds"].clone()).collect();
    assert!(ends.len() >= 5, "{ends:?}");
}

/// All of it at once, in any order. In the end the rows are the server's, and
/// what is open is one watch for each part.
#[test]
fn whatever_goes_wrong_the_rows_are_the_servers_in_the_end() {
    let mut seen = BTreeMap::<&str, usize>::new();
    for seed in 0..600 {
        let mut chance = Chance(seed);
        let spaces = *chance.one(&[&["a"][..], &["a", "b", "c"], &[]]);
        let refuses = seed % 2 == 1;
        let mut server = Server::new();
        server.page = 1 + chance.below(4);
        server.streams = *chance.one(&[
            Streams::Serves,
            Streams::Refuses,
            Streams::NeverEnds,
            Streams::IsSilent,
        ]);
        server.hides_columns = chance.below(2) == 0;
        let list = List::new(Kind::pods(), Scope::of(spaces));
        let known = if chance.below(3) == 0 { Known::default() } else { streaming() };
        let mut world = World::new(server, Follow::new(list, seed).knowing(&known));
        world.is_careless = true;
        let mut looked = true;
        // When each part may be asked again, after it failed, and whether that was
        // because nothing answered.
        let mut waits = BTreeMap::<Option<String>, (Duration, bool)>::new();
        let mut happens = |what| *seen.entry(what).or_default() += 1;
        for _ in 0..250 {
            let from = world.asked.len();
            match chance.below(20) {
                0..6 => {
                    let (space, name) =
                        (*chance.one(&["a", "b", "c", "d"]), format!("p{}", chance.below(6)));
                    if chance.below(3) == 0 {
                        world.server.delete(space, &name);
                    } else {
                        world.server.put(space, &name, &format!("s{}", chance.below(99)));
                    }
                }
                6 if chance.below(3) == 0 => world.server.is_wide = !world.server.is_wide,
                6 => world.server.forget(),
                7..12 => {
                    let waiting = world.waiting();
                    if let Some(request) = waiting.get(chance.below(waiting.len())) {
                        let Open::Waits(ask) = &world.open[request] else { unreachable!() };
                        let asked = Asked::of(&ask.path);
                        let since = world.since;
                        let mut failed = |wait: u64, is_cut_off| {
                            waits.insert(asked.namespace.clone(), (since + ms(wait), is_cut_off))
                        };
                        match chance.below(14) {
                            0 => {
                                failed(100, false);
                                world.refuse(*request, *chance.one(&[500, 503, 504]), None);
                            }
                            1 => {
                                failed(2000, false);
                                world.refuse(*request, 429, Some("2"));
                            }
                            2 => {
                                failed(100, true);
                                world.breaks(*request);
                            }
                            3 => {
                                world.open.remove(request);
                                world.heard(
                                    *request,
                                    Heard::Answer {
                                        code: 200,
                                        retry_after: None,
                                        body: b"{\"kind\":",
                                    },
                                );
                            }
                            4 if refuses => {
                                happens("refused");
                                world.refuse(*request, *chance.one(&[401, 403, 404]), None);
                            }
                            5 => {
                                // Nobody will ever answer it, nor say so.
                                happens("silent");
                                let nobody = Watch::nobody();
                                world.open.insert(*request, Open::Watch(nobody, Duration::MAX));
                            }
                            _ => world.answer(*request),
                        }
                    }
                }
                12..17 => {
                    let watches = world.watches();
                    if let Some(request) = watches.get(chance.below(watches.len())) {
                        let Some(Open::Watch(watch, _)) = world.open.get_mut(request) else {
                            unreachable!()
                        };
                        let mut said =
                            if watch.is_nobody() { Vec::new() } else { world.server.tell(watch) };
                        let mut is_whole = true;
                        match chance.below(12) {
                            0 => said.extend(failure(410, "Expired")),
                            1 => said.extend(failure(500, "InternalError")),
                            2 => said.extend(b"{\"type\":\"ADDED\"\n"),
                            3 | 4 => {
                                said.truncate(chance.below(said.len() + 1));
                                is_whole = false;
                            }
                            5 if !watch.is_nobody() => {
                                said.extend(world.server.bookmark(watch, false))
                            }
                            _ => {}
                        }
                        // Wherever it is cut.
                        let cut = chance.below(said.len() + 1);
                        world.heard(*request, Heard::Bytes(&said[..cut]));
                        world.heard(*request, Heard::Bytes(&said[cut..]));
                        if !is_whole {
                            happens("cut");
                            world.open.remove(request);
                            let how = *chance.one(&[Heard::Ended, Heard::Broke("cut")]);
                            world.heard(*request, how);
                        }
                    }
                }
                17 => {
                    looked = !looked;
                    world.follow.look(looked, world.now());
                }
                18 if refuses && chance.below(3) == 0 => {
                    world.follow.retry(Occasion::Press);
                    waits.clear();
                }
                18 => {
                    let was_stopped = world.follow.stopped().cloned();
                    world.follow.retry(*chance.one(&[Occasion::Front, Occasion::Network]));
                    assert_eq!(world.follow.stopped(), was_stopped.as_ref(), "seed {seed}");
                    waits.retain(|_, (_, is_cut_off)| !*is_cut_off);
                }
                _ => {
                    let to = *chance.one(&[ms(30), ms(300), seconds(3), seconds(40)]);
                    let wakes = world.follow.wakes().unwrap_or(world.since + to).max(world.since);
                    world.since = wakes.min(world.since + to);
                }
            }
            world.drive();
            assert!(looked || world.open.is_empty(), "seed {seed}: open, and nobody looks");
            for (at, path) in &world.asked[from..] {
                assert!(looked && world.follow.stopped().is_none(), "seed {seed}");
                let wait = waits.get(&Asked::of(path).namespace).copied();
                let (not_before, _) = wait.unwrap_or_default();
                assert!(
                    *at >= not_before,
                    "seed {seed}: {path} at {at:?}, not before {not_before:?}"
                );
            }
            let is_over =
                !looked || world.follow.stopped().is_some() || world.follow.list().is_refused();
            assert!(is_over || world.follow.wakes().is_some(), "seed {seed}: none for ever");
        }
        // From here on all is well, and nobody but a person who was needed does
        // anything. The longest anything may take is a watch that went silent.
        world.follow.look(true, world.now());
        if refuses {
            world.follow.retry(Occasion::Press);
        }
        world.pass(seconds(700));
        world.pass(seconds(700));
        world.settle();
        assert_eq!(world.rows(), world.server.truth(spaces), "seed {seed}");
        assert_eq!((world.busy(), world.open.len()), (None, spaces.len().max(1)), "seed {seed}");
        assert_eq!(world.watches().len(), world.open.len(), "seed {seed}");
        world.asks();
        world.pass(seconds(250));
        assert!(world.asks().len() <= world.open.len(), "seed {seed}: it is all there");
    }
    assert!(seen.len() == 3 && seen.values().all(|count| *count > 100), "{seen:?}");
}
