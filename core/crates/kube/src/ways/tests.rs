//! Ways that lead to made-up servers, by a clock that is made up.

use std::collections::BTreeMap;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::SystemTime;

use futures::executor::{ThreadPool, block_on};
use futures::task::SpawnExt;
use overterm_kube_fake::{Fake, Reply};
use overterm_platform::{App, Folder};

use super::*;
use crate::Kubeconfigs;
use crate::proxy::tests::server::Server;
use crate::settings::ContextSettings;

/// What a kubeconfig of the test's own says.
/// Always in the same file for a test, so that what is in it is what differs.
pub(crate) fn contexts(text: &str) -> Contexts {
    contexts_set(text, &BTreeMap::new())
}

/// The same, where a person has set something for some of them.
pub(crate) fn contexts_set(text: &str, set: &BTreeMap<String, ContextSettings>) -> Contexts {
    thread_local! {
        static OWN: Platform = Platform::isolated(App::OVERTERM).unwrap();
    }
    let platform = OWN.with(Platform::clone);
    let file = platform.folders().make(Folder::Home).unwrap().join("contexts");
    std::fs::write(&file, text).unwrap();
    let environment = platform.environment().with("KUBECONFIG", &file);
    let mut files = Kubeconfigs::of(&platform, &environment, &[]);
    files.read(set, SystemTime::now()).contexts
}

/// Time that goes on when it is told to.
#[derive(Default)]
pub(crate) struct Hands(Mutex<Shown>);

#[derive(Default)]
struct Shown {
    now: Duration,
    asleep: Vec<(Duration, oneshot::Sender<()>)>,
}

impl Clock for Hands {
    fn now(&self) -> Now {
        let since = self.0.lock().unwrap().now;
        Now { since, clock: 1_790_000_000_000 + since.as_millis() as i64 }
    }

    fn sleep_until(&self, then: Duration) -> BoxFuture<'static, ()> {
        let (wakes, sleeps) = oneshot::channel();
        let mut hands = self.0.lock().unwrap();
        if then > hands.now {
            hands.asleep.push((then, wakes));
        }
        sleeps.map(|_| ()).boxed()
    }
}

impl Hands {
    /// Whether anybody sleeps until just then.
    fn is_awaited(&self, then: Duration) -> bool {
        self.0.lock().unwrap().asleep.iter().any(|(at, _)| *at == then)
    }

    /// Goes on to when somebody is to be woken, if that is soon: somebody who waits
    /// for hours isn't meant.
    pub fn go_to_the_next(&self) {
        let next = {
            let hands = self.0.lock().unwrap();
            let soon = hands.now + Duration::from_secs(10);
            hands.asleep.iter().map(|(at, _)| *at).filter(|at| *at <= soon).min()
        };
        if let Some(at) = next {
            self.go_to(at);
        }
    }

    pub fn go(&self, seconds: u64) {
        let now = self.0.lock().unwrap().now;
        self.go_to(now + Duration::from_secs(seconds));
    }

    fn go_to(&self, now: Duration) {
        let mut hands = self.0.lock().unwrap();
        hands.now = now;
        let due = hands.asleep.extract_if(.., |(at, _)| *at <= now).collect::<Vec<_>>();
        drop(hands);
        for (_, wakes) in due {
            let _ = wakes.send(());
        }
    }
}

/// How the ways are opened in a test.
#[derive(Default)]
pub(crate) struct Doors {
    /// Where each leads; who isn't here has a problem.
    pub to: HashMap<String, std::net::SocketAddr>,
    pub problems: HashMap<String, Problem>,
    /// Each that was opened, by its name.
    pub opened: Vec<(String, Arc<Door>)>,
    /// The same, of those that let one request through.
    pub only: Vec<(String, Arc<Door>)>,
    /// Held: whoever opens waits, but for the first so many.
    pub is_held: bool,
    pub let_go: usize,
    begun: usize,
    /// Whether they go on though they were given up.
    pub are_deaf: bool,
    pub cancelled: usize,
    /// The programs there are besides, as they are called.
    pub tools: HashMap<&'static str, String>,
    /// What each prints when it is asked.
    pub prints: String,
}

#[derive(Default)]
pub(crate) struct Door {
    is_dead: Mutex<bool>,
    pub is_closed: Mutex<bool>,
    printed: Mutex<String>,
    prints: Mutex<String>,
}

pub(crate) struct Opener(pub Arc<Mutex<Doors>>);

struct Open(std::net::SocketAddr, Arc<Door>);

impl Opens for Opener {
    fn finds(&self, tool: crate::tab::Tool) -> Option<String> {
        self.0.lock().unwrap().tools.get(tool.name()).cloned()
    }

    fn open(
        &self,
        context: &Context,
        prometheus: Option<&Service>,
        cancel: &Cancel,
    ) -> Result<Box<dyn Way>, Problem> {
        let name = match prometheus {
            Some(service) => format!("{} {service}", context.name),
            None => context.name.clone(),
        };
        let begun = {
            let mut doors = self.0.lock().unwrap();
            doors.begun += 1;
            doors.begun
        };
        loop {
            let mut doors = self.0.lock().unwrap();
            if cancel.is_cancelled() && !doors.are_deaf {
                doors.cancelled += 1;
                return Err(Problem::Closed);
            }
            if !doors.is_held || begun <= doors.let_go {
                if let Some(problem) = doors.problems.get(&name) {
                    return Err(problem.clone());
                }
                let prints = Mutex::new(doors.prints.clone());
                let door = Arc::new(Door { prints, ..Door::default() });
                doors.opened.push((name, door.clone()));
                return Ok(Box::new(Open(doors.to[&context.name], door)));
            }
            drop(doors);
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn open_only(
        &self,
        context: &Context,
        only: &Only,
        _: &Cancel,
    ) -> Result<Box<dyn Way>, Problem> {
        self.only(context, only)
    }
}

impl Opener {
    /// Those for one request are kept apart: `opened` is of the others.
    fn only(&self, context: &Context, only: &Only) -> Result<Box<dyn Way>, Problem> {
        let mut doors = self.0.lock().unwrap();
        let name = format!("{} {}", context.name, only.said());
        if let Some(problem) = doors.problems.get(&name) {
            return Err(problem.clone());
        }
        let door = Arc::new(Door::default());
        doors.only.push((name, door.clone()));
        Ok(Box::new(Open(doors.to[&context.name], door)))
    }
}

impl Way for Open {
    /// Whoever wants to know it asks now.
    fn address(&self) -> Address {
        self.1.printed.lock().unwrap().push_str(&self.1.prints.lock().unwrap());
        Address::Tcp { host: self.0.ip().to_string(), port: self.0.port() }
    }

    fn is_running(&self) -> bool {
        !*self.1.is_dead.lock().unwrap()
    }

    fn printed(&self) -> u64 {
        self.1.printed.lock().unwrap().len() as u64
    }

    fn printed_since(&self, length: u64) -> String {
        self.1.printed.lock().unwrap()[length as usize..].to_owned()
    }

    fn close(&self) {
        *self.1.is_closed.lock().unwrap() = true;
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        self.close();
    }
}

pub(crate) struct World {
    pub ways: Ways,
    pub contexts: Contexts,
    pub hands: Arc<Hands>,
    pub doors: Arc<Mutex<Doors>>,
    pub fake: Fake,
    pub pool: ThreadPool,
    told: Arc<AtomicUsize>,
}

pub(crate) const ALL: &str = "contexts:
- {name: shop, context: {cluster: shop, user: nobody}}
- {name: payments, context: {cluster: payments, user: nobody}}
- {name: aws, context: {cluster: shop, user: aws}}
- {name: one, context: {cluster: shop, user: browser}}
- {name: two, context: {cluster: payments, user: browser}}
users:
- {name: nobody, user: {token: ghp_fake}}
- {name: aws, user: {exec: {command: aws, args: [--profile, acme]}}}
- {name: browser, user: {exec: {command: kubectl, args: [oidc-login]}}}
";

impl World {
    /// All its contexts lead to the one server.
    pub fn new() -> Self {
        let (fake, contexts) = (Fake::start(), contexts(ALL));
        fake.says("/version", Some(Reply::json(200, "{}")));
        let to = contexts.iter().map(|context| (context.name.clone(), fake.address())).collect();
        let doors = Arc::new(Mutex::new(Doors { to, ..Doors::default() }));
        let (hands, told) = (Arc::<Hands>::default(), Arc::<AtomicUsize>::default());
        let tells = told.clone();
        let ways = Ways::new(
            net(),
            hands.clone(),
            Opener(doors.clone()),
            Limits { most: 2, idle: Duration::from_secs(600) },
            move || {
                tells.fetch_add(1, Ordering::SeqCst);
            },
        );
        ways.tell(&contexts);
        let pool = ThreadPool::builder().pool_size(2).create().unwrap();
        pool.spawn(ways.keep()).unwrap();
        Self { ways, contexts, hands, doors, fake, pool, told }
    }

    pub fn context(&self, name: &str) -> &Context {
        self.contexts.get(name).unwrap()
    }

    fn get(&self, name: &str) -> BoxFuture<'static, Result<Answer, Unanswered>> {
        self.ways.get(self.context(name), For::Page, version()).boxed()
    }

    fn asks(&self, name: &str) -> Result<Answer, Unanswered> {
        block_on(self.get(name))
    }

    pub fn opened(&self) -> Vec<String> {
        self.doors.lock().unwrap().opened.iter().map(|(name, _)| name.clone()).collect()
    }

    fn door(&self, at: usize) -> Arc<Door> {
        self.doors.lock().unwrap().opened[at].1.clone()
    }
}

fn version() -> Ask {
    Ask { path: "/version".into(), accept: "application/json" }
}

/// One for all tests, as the app has one: it is never let go of.
pub(crate) fn net() -> Net {
    static NET: LazyLock<Net> = LazyLock::new(|| Net::new().unwrap());
    NET.clone()
}

/// Waits for what comes on another thread.
pub(crate) fn until(what: &str, mut is_so: impl FnMut() -> bool) {
    let start = std::time::Instant::now();
    while !is_so() {
        assert!(start.elapsed() < Duration::from_secs(20), "never so: {what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn no_way(answer: Result<Answer, Unanswered>) -> Problem {
    match answer {
        Err(Unanswered::NoWay(problem)) => problem,
        other => panic!("{other:?}"),
    }
}

#[test]
fn one_way_serves_all_who_ask_and_asks_as_it_has_to() {
    let world = World::new();
    world.fake.holds(true);
    world.doors.lock().unwrap().is_held = true;
    let asks: Vec<_> =
        (0..5).map(|_| world.pool.spawn_with_handle(world.get("shop")).unwrap()).collect();
    until("it opens", || world.ways.stand("shop") == Stand::Opens);
    world.doors.lock().unwrap().is_held = false;
    until("all have asked", || world.fake.asked().len() == 5);
    assert_eq!(world.ways.stand("shop"), Stand::Open);
    world.fake.holds(false);
    for ask in asks {
        assert_eq!(block_on(ask).unwrap().body, b"{}");
    }
    assert_eq!(world.opened(), ["shop"]);
    let asked = &world.fake.requests()[0];
    assert_eq!((&*asked.method, &*asked.path), ("GET", "/version"));
    assert_eq!(asked.headers["host"], "localhost");
    assert_eq!(asked.headers["accept"], "application/json");
    let told = world.told.load(Ordering::SeqCst);
    assert!(told >= 2, "that it opens, and that it is open");
    for _ in 0..3 {
        assert!(world.asks("shop").is_ok());
    }
    assert_eq!(world.told.load(Ordering::SeqCst), told, "nothing is new by that");
}

#[test]
fn the_servers_own_refusals_are_answers() {
    let world = World::new();
    for code in [403, 404, 429, 500, 503] {
        let reply = Reply { retry_after: Some("7"), ..Reply::json(code, "{\"message\": \"no\"}") };
        world.fake.says("/version", Some(reply));
        let answer = world.asks("shop").unwrap();
        assert_eq!((answer.code, answer.retry_after.as_deref()), (code, Some("7")));
        assert_eq!(world.ways.stand("shop"), Stand::Open);
    }
    let answer = Answer { code: 200, retry_after: None, body: b"hunter22".to_vec() };
    assert_eq!(format!("{answer:?}"), "Answer { code: 200, length: 8 }");
}

#[test]
fn a_program_that_fails_to_sign_in_isnt_run_again() {
    let world = World::new();
    let said =
        "Get \"https://shop\": getting credentials: exec: executable aws failed with exit code 255";
    world.fake.says("/version", Some(Reply::words(500, said)));
    world.doors.lock().unwrap().prints = format!("Error while proxying request: {said}\n");
    let expired = Problem::AwsSignIn { profile: Some("acme".into()) };
    assert_eq!(no_way(world.asks("aws")), expired);
    assert_eq!(world.ways.stand("aws"), Stand::Failed(expired.clone()));
    for _ in 0..3 {
        assert_eq!(no_way(world.asks("aws")), expired);
        world.hands.go(3600);
        world.ways.retry(None, Occasion::Front);
    }
    assert_eq!(world.fake.asked().len(), 1, "nobody was asked again");
    // The person signed in, and says so: a new program is run.
    world.fake.says("/version", Some(Reply::json(200, "{}")));
    world.ways.retry(Some("aws"), Occasion::Press);
    until("the old one is ended", || *world.door(0).is_closed.lock().unwrap());
    assert!(world.asks("aws").is_ok());
    assert_eq!(world.opened(), ["aws", "aws"]);
}

/// The answer and what is printed come by two ways, and either may be first.
#[test]
fn what_a_program_said_is_waited_for() {
    let world = World::new();
    let said = "getting credentials: exec: executable kubectl failed with exit code 1";
    world.fake.says("/version", Some(Reply::words(500, said)));
    let one = world.pool.spawn_with_handle(world.get("one")).unwrap();
    until("it waits", || world.hands.is_awaited(A_LOOK));
    // The program's own words alone may not be all of them.
    let printed = |text: &str| world.door(0).printed.lock().unwrap().push_str(text);
    printed("the server wasn't reached: connection refused\n");
    world.hands.go_to_the_next();
    until("it waits on", || world.hands.is_awaited(A_LOOK * 2));
    printed(&format!("the token has expired\nError while proxying request: {said}\n"));
    world.hands.go_to_the_next();
    assert_eq!(no_way(block_on(one)), Problem::SignInFailed(Some(Why::Expired)));

    // Nothing is printed, by another `kubectl` than those we know: it is waited no longer.
    world.ways.retry(Some("one"), Occasion::Press);
    let one = world.pool.spawn_with_handle(world.get("one")).unwrap();
    until("it waits again", || world.hands.is_awaited(A_LOOK * 3));
    world.hands.go(PRINTS.as_secs());
    assert_eq!(no_way(block_on(one)), Problem::SignInFailed(Some(Why::Exit(1))));
}

#[test]
fn an_unreachable_cluster_is_asked_every_half_minute() {
    let world = World::new();
    let said = "dial tcp 10.0.0.1:443: i/o timeout";
    world.fake.says("/version", Some(Reply::words(500, said)));
    assert_eq!(no_way(world.asks("shop")), Problem::Unreachable);
    assert_eq!(no_way(world.asks("shop")), Problem::Unreachable);
    assert_eq!(world.fake.asked().len(), 1);
    world.hands.go(30);
    assert_eq!(no_way(world.asks("shop")), Problem::Unreachable);
    assert_eq!(world.fake.asked().len(), 2);
    world.ways.retry(None, Occasion::Network);
    assert_eq!(no_way(world.asks("shop")), Problem::Unreachable);
    assert_eq!(world.fake.asked().len(), 3, "in another network at once");
}

#[test]
fn what_doesnt_open_is_told_to_all_who_wait() {
    let world = World::new();
    {
        let mut doors = world.doors.lock().unwrap();
        doors.is_held = true;
        doors.problems.insert("shop".into(), Problem::NoKubectl);
    }
    let asks: Vec<_> =
        (0..3).map(|_| world.pool.spawn_with_handle(world.get("shop")).unwrap()).collect();
    until("it opens", || world.ways.stand("shop") == Stand::Opens);
    world.doors.lock().unwrap().is_held = false;
    for ask in asks {
        assert_eq!(no_way(block_on(ask)), Problem::NoKubectl);
    }
    assert_eq!(world.ways.stand("shop"), Stand::Failed(Problem::NoKubectl));
    assert!(world.fake.asked().is_empty());
}

#[test]
fn a_way_that_nobody_waits_for_any_more_isnt_opened() {
    let world = World::new();
    world.doors.lock().unwrap().is_held = true;
    let ask = world.pool.spawn_with_handle(world.get("shop")).unwrap();
    until("it opens", || world.ways.stand("shop") == Stand::Opens);
    drop(ask);
    until("it is given up", || world.doors.lock().unwrap().cancelled == 1);
    until("nothing is left", || world.ways.stand("shop") == Stand::Closed);
    world.doors.lock().unwrap().is_held = false;
    assert!(world.asks("shop").is_ok());
}

#[test]
fn a_way_that_comes_too_late_isnt_taken_for_another() {
    let world = World::new();
    {
        let mut doors = world.doors.lock().unwrap();
        (doors.is_held, doors.are_deaf) = (true, true);
    }
    let first = world.pool.spawn_with_handle(world.get("shop")).unwrap();
    until("it opens", || world.doors.lock().unwrap().begun == 1);
    drop(first);
    until("it is given up", || world.ways.stand("shop") == Stand::Closed);
    let second = world.pool.spawn_with_handle(world.get("shop")).unwrap();
    until("another opens", || world.doors.lock().unwrap().begun == 2);
    world.doors.lock().unwrap().let_go = 1;
    until("the first is ended", || {
        world.opened().len() == 1 && *world.door(0).is_closed.lock().unwrap()
    });
    world.doors.lock().unwrap().let_go = 2;
    assert!(block_on(second).is_ok());
    assert!(!*world.door(1).is_closed.lock().unwrap());
}

#[test]
fn a_request_that_is_given_up_ends() {
    let world = World::new();
    world.fake.says("/version", None);
    world.fake.list("/api/v1/pods", |pods| pods.put("shop", "cart", "Running"));
    let path = "/api/v1/pods?watch=1&resourceVersion=2&timeoutSeconds=300";
    let ask = Ask { path: path.into(), accept: "application/json" };
    let began = block_on(world.ways.stream(world.context("shop"), For::Watch, ask)).unwrap();
    let Began::Stream(mut stream) = began else { panic!() };
    until("it is open", || world.fake.watches() == 1);
    world.fake.list("/api/v1/pods", |pods| pods.put("shop", "desk", "Pending"));
    let said = block_on(stream.next()).unwrap().unwrap();
    assert!(String::from_utf8(said).unwrap().contains("desk"));
    // Nobody closes a way that is watched by.
    world.hands.go(3600);
    assert!(world.asks("payments").is_ok());
    assert_eq!(world.ways.stand("shop"), Stand::Open);
    drop(stream);
    until("it is closed", || world.fake.watches() == 0);
}

#[test]
fn a_stream_may_be_refused_or_break() {
    let world = World::new();
    let reply = Reply { retry_after: Some("3"), ..Reply::json(422, "{\"reason\": \"Invalid\"}") };
    world.fake.says("/api", Some(reply));
    let ask = |path: &str| Ask { path: path.into(), accept: "application/json" };
    let stream = |ask: Ask| block_on(world.ways.stream(world.context("shop"), For::Page, ask));
    let Ok(Began::Refused(answer)) = stream(ask("/api/v1/pods?watch=1")) else { panic!() };
    assert_eq!((answer.code, answer.retry_after.as_deref()), (422, Some("3")));
    assert_eq!(answer.body, b"{\"reason\": \"Invalid\"}");

    world.fake.says("/api", None);
    world.fake.list("/api/v1/pods", |pods| pods.put("shop", "cart", "Running"));
    let watch = "/api/v1/pods?watch=1&resourceVersion=2&timeoutSeconds=300";
    let Ok(Began::Stream(mut stream)) = stream(ask(watch)) else { panic!() };
    world.fake.cuts();
    let broke = block_on(stream.next()).unwrap().unwrap_err();
    assert_eq!(broke, Problem::Broken(Some(Why::Broke)));

    // One that begins is news of the cluster as an answer is.
    let said = Reply::words(500, "dial tcp 10.0.0.1:443: i/o timeout");
    world.fake.says("/version", Some(said));
    assert_eq!(no_way(world.asks("shop")), Problem::Unreachable);
    world.hands.go(30);
    let again = block_on(world.ways.stream(world.context("shop"), For::Page, ask(watch)));
    let Ok(Began::Stream(mut stream)) = again else { panic!() };
    world.fake.says("/version", Some(Reply::json(200, "{}")));
    assert!(world.asks("shop").is_ok());
    // Its way is closed under it, for a context that is another now.
    world.ways.tell(&contexts("contexts: []"));
    world.fake.cuts();
    assert_eq!(block_on(stream.next()).unwrap().unwrap_err(), Problem::Closed);
}

#[test]
fn whoever_may_ask_and_waits_too_long_opens_nothing() {
    let world = World::new();
    let shop = world.context("shop").clone();
    let mut asking = block_on(world.ways.enter(shop, To::cluster("shop"), For::Page)).unwrap();
    world.ways.tell(&contexts("contexts: []"));
    let Err(why) = block_on(asking.way()) else { panic!() };
    assert_eq!(why, Problem::Closed);
    assert!(world.opened().is_empty());
}

#[test]
fn a_proxy_that_died_is_opened_again_at_the_next_use() {
    let world = World::new();
    assert!(world.asks("shop").is_ok());
    *world.door(0).is_dead.lock().unwrap() = true;
    assert!(world.asks("shop").is_ok());
    assert_eq!(world.opened(), ["shop", "shop"]);
    assert!(*world.door(0).is_closed.lock().unwrap());
    // One that takes no connection any more.
    let nobody = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    world.doors.lock().unwrap().to.insert("payments".into(), nobody);
    assert_eq!(no_way(world.asks("payments")), Problem::Broken(None));
}

#[test]
fn a_way_nobody_uses_is_closed_after_a_while() {
    let world = World::new();
    assert!(world.asks("shop").is_ok());
    world.hands.go(599);
    std::thread::sleep(Duration::from_millis(20));
    assert!(!*world.door(0).is_closed.lock().unwrap());
    world.hands.go(1);
    until("it is closed", || *world.door(0).is_closed.lock().unwrap());
    assert_eq!(world.ways.stand("shop"), Stand::Closed);
}

#[test]
fn ways_that_nobody_has_any_more_are_closed() {
    let world = World::new();
    assert!(world.asks("shop").is_ok());
    let door = world.door(0);
    let World { ways, pool, hands, .. } = world;
    until("they are kept", || hands.is_awaited(Duration::from_secs(600)));
    drop(ways);
    until("it is closed", || *door.is_closed.lock().unwrap());
    drop(pool);
}

#[test]
fn the_page_gets_a_way_and_another_is_closed_for_it() {
    let world = World::new();
    for name in ["shop", "payments", "aws"] {
        assert!(world.asks(name).is_ok(), "{name}");
    }
    until("the oldest is closed", || *world.door(0).is_closed.lock().unwrap());
    assert!(!*world.door(1).is_closed.lock().unwrap());
    // Whoever looks at nothing gets none while all are used.
    world.fake.holds(true);
    let asks =
        ["payments", "aws"].map(|name| world.pool.spawn_with_handle(world.get(name)).unwrap());
    until("both ask", || world.fake.asked().len() == 5);
    let spare = world.ways.get(world.context("shop"), For::Watch, version());
    let refused = no_way(block_on(spare));
    assert_eq!(refused, Problem::AllInUse { most: 2 });
    world.fake.holds(false);
    assert!(asks.into_iter().all(|ask| block_on(ask).is_ok()));
}

#[test]
fn the_second_browser_waits_for_the_first() {
    let world = World::new();
    world.fake.holds(true);
    let one = world.pool.spawn_with_handle(world.get("one")).unwrap();
    until("it asks", || world.fake.asked().len() == 1);
    let two = world.pool.spawn_with_handle(world.get("two")).unwrap();
    until("it waits", || world.ways.stand("two") == Stand::Behind("one".into()));
    until("it is looked at again then", || world.hands.is_awaited(Duration::from_secs(8)));
    let before = world.told.load(Ordering::SeqCst);
    world.hands.go(8);
    until("it is said", || world.told.load(Ordering::SeqCst) > before);
    assert_eq!(world.ways.stand("one"), Stand::NeedsSignIn);
    assert_eq!(world.opened(), ["one"]);
    world.fake.holds(false);
    assert!(block_on(one).is_ok() && block_on(two).is_ok());
    assert_eq!(world.opened(), ["one", "two"]);
}

#[test]
fn a_stream_that_began_is_signed_in() {
    let world = World::new();
    world.fake.list("/api/v1/pods", |pods| pods.put("shop", "cart", "Running"));
    world.fake.holds(true);
    let path = "/api/v1/pods?watch=1&resourceVersion=2&timeoutSeconds=300";
    let ask = Ask { path: path.into(), accept: "application/json" };
    let one = world.ways.stream(world.context("one"), For::Page, ask);
    let one = world.pool.spawn_with_handle(one).unwrap();
    until("it asks", || world.fake.asked().len() == 1);
    let two = world.pool.spawn_with_handle(world.get("two")).unwrap();
    until("it waits", || world.ways.stand("two") == Stand::Behind("one".into()));
    world.fake.holds(false);
    let Ok(Began::Stream(_open)) = block_on(one) else { panic!() };
    assert!(block_on(two).is_ok(), "while the first goes on");
}

#[test]
fn what_kubectl_says_of_a_program_we_ended_is_no_news() {
    let world = World::new();
    world.fake.holds(true);
    let one = world.pool.spawn_with_handle(world.get("one")).unwrap();
    until("it asks", || world.fake.asked().len() == 1);
    world.ways.signs_in_elsewhere("one");
    let said = "getting credentials: exec: executable kubectl failed: signal: terminated";
    world.fake.says("/version", Some(Reply::words(500, said)));
    world.fake.holds(false);
    assert_eq!(no_way(block_on(one)), Problem::Closed);
    assert_eq!(world.ways.stand("one"), Stand::Failed(Problem::SigningIn));
}

#[test]
fn a_sign_in_at_a_terminal_ends_the_one_that_waits() {
    let world = World::new();
    world.fake.holds(true);
    let one = world.pool.spawn_with_handle(world.get("one")).unwrap();
    until("it asks", || world.fake.asked().len() == 1);
    world.ways.signs_in_elsewhere("one");
    until("its program is ended", || *world.door(0).is_closed.lock().unwrap());
    assert_eq!(world.ways.stand("one"), Stand::Failed(Problem::SigningIn));
    assert_eq!(no_way(world.asks("one")), Problem::SigningIn);
    // As a proxy does that ends.
    world.fake.cuts();
    assert_eq!(no_way(block_on(one)), Problem::Closed);
    world.fake.holds(false);
    assert_eq!(world.ways.stand("one"), Stand::Failed(Problem::SigningIn), "no news of it");
    world.ways.retry(Some("one"), Occasion::Press);
    assert!(world.asks("one").is_ok());
}

#[test]
fn a_context_that_leads_elsewhere_now_is_asked_by_a_new_way() {
    let world = World::new();
    assert!(world.asks("shop").is_ok());
    let old = world.context("shop").clone();
    let now =
        contexts(&format!("{ALL}clusters: [{{name: shop, cluster: {{server: 'https://new'}}}}]\n"));
    world.ways.tell(&now);
    until("the old one is closed", || *world.door(0).is_closed.lock().unwrap());
    let asks = |context: &Context| block_on(world.ways.get(context, For::Page, version()));
    assert_eq!(no_way(asks(&old)), Problem::Closed, "its rows are of another cluster");
    assert!(asks(now.get("shop").unwrap()).is_ok());
    assert_eq!(world.opened(), ["shop", "shop"]);
}

fn prometheus() -> Service {
    Service::new("monitoring", "prometheus", "9090").unwrap()
}

#[test]
fn a_prometheus_is_asked_its_queries_and_nothing_else() {
    let world = World::new();
    world.fake.says("/api", Some(Reply::json(200, "{}")));
    let service = prometheus();
    let get = |path: String| {
        let ask = Ask { path, accept: "application/json" };
        block_on(world.ways.get_of(&service, world.context("shop"), For::Page, ask))
    };
    let query = service.instant("up", None).path;
    let root = query.split_once("/query").unwrap().0.to_owned();
    for path in [
        "/version".to_owned(),
        "/api/v1/namespaces/shop/secrets".into(),
        format!("{root}/admin/tsdb/snapshot"),
        format!("{root}/query_exemplars?query=up"),
        format!("{root}/query/../series"),
        format!("{root}/%71uery?query=up"),
        query.replace("prometheus:", "prometheus-2:"),
        query.replace("monitoring", "shop"),
    ] {
        let answer = get(path.clone()).unwrap();
        assert_eq!((answer.code, &*answer.body), (403, &b"Forbidden"[..]), "{path}");
    }
    assert_eq!((world.opened().len(), world.fake.asked().len()), (0, 0), "nobody was asked");
    assert_eq!(get(query.clone()).unwrap().code, 200);
    assert!(world.asks("shop").is_ok());
    assert_eq!(world.opened(), ["shop monitoring/prometheus:9090", "shop"]);
    assert_eq!(world.fake.asked()[0], format!("GET {query}"));
}

/// `aws`' page, which goes on, and a query to its Prometheus.
struct Charts {
    world: World,
    ask: Ask,
}

const UNREACHABLE: &str = "dial tcp 10.0.0.1:9090: connect: connection refused";
const EXPIRED: &str = "getting credentials: exec: executable aws failed with exit code 255";

impl Charts {
    fn new() -> Self {
        let world = World::new();
        // Something else goes wrong each time.
        world.doors.lock().unwrap().prints = "Error while proxying request: EOF\n".into();
        assert!(world.asks("aws").is_ok());
        Self { world, ask: prometheus().instant("up", None) }
    }

    fn asks(&self, reply: Reply) -> BoxFuture<'static, Result<Answer, Unanswered>> {
        let path = self.ask.path.split_once('?').unwrap().0;
        self.world.fake.says(path, Some(reply));
        let context = self.world.context("aws");
        self.world.ways.get_of(&prometheus(), context, For::Page, self.ask.clone()).boxed()
    }

    /// What is behind the Service says this, and that is all it is.
    fn is_its_own(&self, reply: Reply) {
        let (tells, mut told) = oneshot::channel();
        let one = self.asks(reply.clone());
        self.world.pool.spawn(async { drop(tells.send(one.await)) }).unwrap();
        let mut answer = None;
        until("it is waited for no longer", || {
            // Whether `kubectl` says so too may take a moment. A 401 waits for nothing.
            if reply.code == 500 {
                self.world.hands.go_to_the_next();
            }
            answer = told.try_recv().unwrap();
            answer.is_some()
        });
        let answer = answer.unwrap().unwrap();
        assert_eq!((answer.code, answer.body), (reply.code, reply.body));
        assert_eq!(self.world.ways.stand("aws"), Stand::Open);
        assert!(self.world.asks("aws").is_ok(), "its page goes on");
    }

    /// `kubectl` says this, and prints it.
    fn kubectl_says(&self, words: &str) -> Problem {
        let printed = format!("Error while proxying request: {words}\n");
        let door = self.world.door(self.world.opened().len() - 1);
        let before = std::mem::replace(&mut *door.prints.lock().unwrap(), printed);
        let problem = no_way(block_on(self.asks(Reply::words(500, words))));
        *door.prints.lock().unwrap() = before;
        problem
    }
}

/// Whoever answers behind a Service knows them too, and could stop the cluster's page.
#[test]
fn kubectls_words_are_believed_only_where_it_printed_them() {
    let charts = Charts::new();
    let begins = format!("Error\n{EXPIRED}");
    let ends = format!("{EXPIRED}\" EOF");
    for words in [EXPIRED, &begins, &ends, UNREACHABLE, "it broke", ""] {
        charts.is_its_own(Reply::words(500, words));
    }
    assert_eq!(charts.kubectl_says(UNREACHABLE), Problem::Unreachable);
    assert!(charts.world.asks("aws").is_ok(), "that is of the Service, or passes");
    charts.world.ways.retry(None, Occasion::Press);
    // A sign-in that failed is the cluster's too.
    let problem = charts.kubectl_says(EXPIRED);
    assert!(problem.stops(), "{problem:?}");
    assert_eq!(charts.world.ways.stand("aws"), Stand::Failed(problem));
}

/// It can be guessed what `kubectl` said, and said again once somebody is signed in.
#[test]
fn what_kubectl_printed_for_another_request_isnt_said_of_this_one() {
    let charts = Charts::new();
    charts.is_its_own(Reply::json(200, "{}"));
    // The page and a chart ask, and what they ask is answered after all.
    let to = To { prometheus: Some(prometheus()), ..To::cluster("aws") };
    let asking = [To::cluster("aws"), to].map(|to| {
        let enters = charts.world.ways.enter(charts.world.context("aws").clone(), to, For::Page);
        block_on(enters).unwrap()
    });
    assert!(charts.kubectl_says(EXPIRED).stops());
    for mut asking in asking {
        asking.answered();
    }
    assert_eq!(charts.world.ways.stand("aws"), Stand::Open);
    charts.is_its_own(Reply::json(200, "{}"));
    charts.is_its_own(Reply::words(500, EXPIRED));
    assert_eq!(charts.world.opened().len(), 2, "by the same ways all the time");
    assert!(charts.kubectl_says(EXPIRED).stops(), "it prints it again, and is believed");
}

#[test]
fn a_401_behind_a_service_doesnt_stop_the_cluster() {
    let charts = Charts::new();
    charts.is_its_own(Reply::words(401, "Unauthorized"));
    // As the cluster's API would say it. Whether it does is heard on its own way.
    let status = r#"{"kind":"Status","apiVersion":"v1","status":"Failure","code":401,
        "reason":"Unauthorized","message":"Unauthorized"}"#;
    charts.is_its_own(Reply::json(401, status));
    charts.world.fake.says("/version", Some(Reply::json(401, status)));
    let refused = Problem::Refused { program: "aws".into() };
    assert_eq!(no_way(charts.world.asks("aws")), refused);
    let answer = block_on(charts.asks(Reply::json(200, "{}")));
    assert_eq!(no_way(answer), refused, "then nothing in it is asked either");
}

#[test]
fn nobody_goes_where_a_prometheus_sends_them() {
    let (server, elsewhere) = (Server::start(), Server::start());
    let charts = Charts::new();
    charts.world.doors.lock().unwrap().to.insert("aws".into(), server.address);
    for to in [format!("http://{}/api/v1/secrets", elsewhere.address), "/api/v1/secrets".into()] {
        for code in ["301 Moved Permanently", "302 Found", "307 Temporary Redirect"] {
            let location = format!("Location: {to}\r\nContent-Length: 0");
            server.says(&format!("HTTP/1.1 {code}\r\n{location}\r\n\r\n"));
            let answer = block_on(charts.asks(Reply::json(200, "{}"))).unwrap();
            assert_eq!(answer.code.to_string(), code[..3]);
        }
    }
    assert_eq!(server.asked(), vec![format!("GET {}", charts.ask.path); 6]);
    assert!(elsewhere.asked().is_empty());
}

#[test]
fn a_prometheus_that_says_nothing_or_too_much_is_no_news_of_a_sign_in() {
    let world = World::new();
    let service = prometheus();
    let to = To { prometheus: Some(service.clone()), ..To::cluster("aws") };
    let enters = world.ways.enter(world.context("aws").clone(), to, For::Page);
    let mut asking = block_on(enters).unwrap();
    let none = asking.has_none(&overterm_net::Error::TimedOut);
    assert_eq!(none, Problem::Broken(Some(Why::TookTooLong)).into());
    drop(asking);

    let ask = service.instant("up", None);
    let long = "a".repeat(LONGEST + 1);
    world.fake.says("/api", Some(Reply::words(200, &long)));
    let get = world.ways.get_of(&service, world.context("aws"), For::Page, ask);
    assert_eq!(block_on(get).unwrap_err(), Unanswered::TooLong { most: LONGEST });
    assert_eq!(world.ways.stand("aws"), Stand::Closed, "nobody asked the cluster");
}

#[test]
fn the_way_to_a_prometheus_is_closed_like_the_others() {
    let is_closed = |door: &Door| *door.is_closed.lock().unwrap();
    let world = |name: &str| {
        let world = World::new();
        world.fake.says("/api", Some(Reply::json(200, "{}")));
        assert!(world.asks(name).is_ok());
        let ask = prometheus().instant("up", None);
        let context = world.context(name);
        let answer = block_on(world.ways.get_of(&prometheus(), context, For::Page, ask));
        assert_eq!(answer.unwrap().code, 200);
        let doors = (world.door(0), world.door(1));
        (world, doors)
    };
    // Its chart is gone: ten minutes later, while the page goes on.
    let (one, doors) = world("shop");
    one.hands.go(300);
    assert!(one.asks("shop").is_ok());
    one.hands.go(300);
    until("it is closed", || is_closed(&doors.1));
    assert!(!is_closed(&doors.0));

    // The context is another cluster now.
    let (one, doors) = world("shop");
    one.ways.tell(&contexts("contexts: []"));
    until("both are closed", || is_closed(&doors.0) && is_closed(&doors.1));

    // The app quits.
    let (one, doors) = world("shop");
    let World { ways, pool, hands, .. } = one;
    until("they are kept", || hands.is_awaited(Duration::from_secs(600)));
    drop(ways);
    until("both are closed", || is_closed(&doors.0) && is_closed(&doors.1));
    drop(pool);

    // It counts: here two may be open, and these are both.
    let (one, doors) = world("shop");
    let asked = one.ways.get(one.context("payments"), For::Asked, version());
    assert!(block_on(asked).is_ok());
    until("nobody reads it, so it goes", || is_closed(&doors.1));
    assert!(!is_closed(&doors.0), "the page keeps its own");
    assert_eq!(one.opened(), ["shop", "shop monitoring/prometheus:9090", "payments"]);
}
