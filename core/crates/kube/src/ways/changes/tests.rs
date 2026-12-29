//! Changes of a made-up cluster, by ways that are made up too.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;

use futures::executor::block_on;
use futures::task::SpawnExt as _;
use overterm_kube_fake::{Asked as Request, Reply};
use overterm_kube_rows::discovery::Discovery;
use overterm_kube_rows::kind::Kind;
use overterm_kube_rows::problem::Why;

use super::*;
use crate::change::{Change, NO_NUMBER, READ_ONLY, REVIEWS, Replicas, summed};
use crate::settings::{Class, ContextSettings};
use crate::ways::tests::{ALL, World, contexts, contexts_set, until};

const CART: &str = "/apis/apps/v1/namespaces/shop/deployments/cart";

/// What the server says of itself, with nobody between.
pub(crate) fn served(resource: &str) -> Served {
    served_by(overterm_kube_fake::api::acme_with_jobs(), resource)
}

pub(crate) fn served_by(api: overterm_kube_fake::api::Api, resource: &str) -> Served {
    use overterm_kube_rows::cluster::Cluster;
    use overterm_kube_rows::wire::{Heard, Now, Step};
    let mut cluster = Cluster::new(1);
    let now = Now { since: Duration::ZERO, clock: 0 };
    let discovery: Discovery = loop {
        if let Some(found) = cluster.discovery() {
            break found.clone();
        }
        let Some(Step::Ask { request, ask, .. }) = cluster.next(now) else {
            panic!("it asks no more");
        };
        let (code, body) = api.answer(&ask.path, ask.accept);
        let body = body.to_string();
        let heard = Heard::Answer { code, retry_after: None, body: body.as_bytes() };
        cluster.heard(request, heard, now);
    };
    let found = discovery.kinds().iter().find(|it| it.kind.resource == resource);
    found.unwrap_or_else(|| panic!("no {resource}")).clone()
}

const SCALED: &str = "/apis/apps/v1/namespaces/shop/deployments/cart/scale";

fn cart() -> Place {
    let kind = Kind {
        group: "apps".into(),
        version: "v1".into(),
        resource: "deployments".into(),
        namespaced: true,
    };
    Place::new(kind, "Deployment", Some("shop"), "cart")
}

fn object(uid: &str, generation: u64) -> Reply {
    let text = format!(
        "{{\"metadata\": {{\"name\": \"cart\", \"namespace\": \"shop\", \"uid\": \"{uid}\", \
         \"generation\": {generation}}}}}"
    );
    Reply::json(200, text)
}

fn status(code: u16, message: &str, field: &str) -> Reply {
    let text = format!(
        "{{\"kind\": \"Status\", \"message\": \"{message}\", \
         \"details\": {{\"causes\": [{{\"field\": \"{field}\"}}]}}}}"
    );
    Reply::json(code, text)
}

/// A cluster that is connected, where one deployment may be changed.
struct Shop(World);

impl Shop {
    fn new() -> Self {
        let world = World::new();
        block_on(world.ways.get(world.context("shop"), For::Page, version())).unwrap();
        world.fake.says(CART, Some(object("u-1", 3)));
        let shop = Self(world);
        shop.reviews("{\"allowed\": true}");
        shop.0.fake.takes("PATCH", CART, |_| Some(Reply::json(200, "{}")));
        shop
    }

    fn reviews(&self, status: &str) {
        let body = format!("{{\"status\": {status}}}");
        self.0.fake.takes("POST", REVIEWS, move |_| Some(Reply::json(201, body.clone())));
    }

    fn asks(&self) -> Result<Asked, String> {
        self.asks_to(Wish::Restart)
    }

    fn asks_to(&self, wish: Wish) -> Result<Asked, String> {
        let world = &self.0;
        let context = world.context("shop");
        block_on(world.ways.asks(context, wish, &served("deployments"), &cart()))
    }

    /// It is to have so many, by an object that was read at a version.
    fn has(&self, uid: &str, version: &str, replicas: u32) {
        let text = format!(
            "{{\"kind\": \"Scale\", \"metadata\": {{\"name\": \"cart\", \"namespace\": \"shop\", \
             \"uid\": \"{uid}\", \"resourceVersion\": \"{version}\"}}, \
             \"spec\": {{\"replicas\": {replicas}}}}}"
        );
        // The last that was said comes first.
        self.0.fake.says(SCALED, Some(Reply::json(200, text)));
    }

    fn change(&self, asked: Asked) -> Outcome {
        match block_on(self.0.ways.change(vec![asked.person_said_yes()])) {
            Ok(changing) => goes(changing),
            Err(why) => Outcome::Not(why),
        }
    }

    /// Several pods of `shop`, each with a uid of its own, and which of them are there.
    fn asks_of(&self, names: &[&str], there: &[&str]) -> Result<Several, String> {
        for name in names {
            let text = format!(
                "{{\"metadata\": {{\"name\": \"{name}\", \"namespace\": \"shop\", \
                 \"uid\": \"u-{name}\"}}}}"
            );
            let is_there = there.contains(name);
            self.0.fake.says(&pod(name).path(), is_there.then(|| Reply::json(200, text)));
            self.0.fake.takes("DELETE", &pod(name).path(), |_| Some(Reply::json(200, "{}")));
        }
        let places = names.iter().map(|it| pod(it)).collect();
        let (context, pods) = (self.0.context("shop"), served("pods"));
        block_on(self.0.ways.asks_of_several(context, Wish::Delete, &pods, places))
    }

    fn changing(&self, several: Several) -> Result<Changing, String> {
        let confirmed = several.asked.into_iter().map(Asked::person_said_yes);
        block_on(self.0.ways.change(confirmed.collect()))
    }

    fn deleted(&self) -> Vec<String> {
        let sent = self.sent().into_iter().filter(|it| it.method == "DELETE");
        sent.map(|it| it.path.rsplit('/').next().unwrap().to_owned()).collect()
    }

    /// Everything that wasn't a GET.
    fn sent(&self) -> Vec<Request> {
        let all = self.0.fake.requests();
        all.into_iter().filter(|it| it.method != "GET").collect()
    }

    fn sent_changes(&self) -> usize {
        self.sent().iter().filter(|it| it.method != "POST").count()
    }

    /// The ways that let one request through, and whether each is closed.
    fn only(&self) -> Vec<(String, bool)> {
        let doors = self.0.doors.lock().unwrap();
        let of = doors.only.iter();
        of.map(|(name, door)| (name.clone(), *door.is_closed.lock().unwrap())).collect()
    }
}

fn pod(name: &str) -> Place {
    Place::new(Kind::new("", "v1", "pods", true), "Pod", Some("shop"), name)
}

/// What came of the one.
fn goes(changing: Changing) -> Outcome {
    let mut became = block_on(changing.goes(|_| true));
    assert_eq!(became.len(), 1);
    became.remove(0).1
}

fn version() -> Ask {
    Ask { path: "/version".into(), accept: "application/json" }
}

#[test]
fn a_change_goes_by_a_way_of_its_own_and_once() {
    let shop = Shop::new();
    let asked = shop.asks().unwrap();
    assert_eq!((asked.note(), asked.wants_the_name()), (None, false));
    assert_eq!(shop.sent_changes(), 0, "nobody has said yes");
    assert_eq!(shop.only(), [(format!("shop POST {REVIEWS}"), true)]);

    let done = shop.change(asked);
    assert_eq!(done, Outcome::Done("Restarted deployment shop/cart's rollout in shop.".into()));
    assert_eq!(shop.only()[1], (format!("shop PATCH {CART}"), true));
    assert_eq!(shop.0.opened(), ["shop"], "what is read goes on by its own");
    let sent = shop.sent();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[1].path, format!("{CART}?fieldManager=overterm"));
    assert_eq!(sent[1].headers["content-type"], "application/strategic-merge-patch+json");
    assert!(sent[1].headers["accept"].starts_with("application/json;as=PartialObjectMetadata"));
    let body = String::from_utf8(sent[1].body.clone()).unwrap();
    assert!(body.contains("\"uid\":\"u-1\"") && body.contains("restartedAt"), "{body}");
    assert!(!shop.0.ways.is_changing());
}

#[test]
fn whoever_may_not_isnt_asked() {
    let shop = Shop::new();
    shop.reviews("{\"allowed\": false, \"reason\": \"ask acme\"}");
    let no =
        "The cluster's access review says you may not patch deployments.apps in shop: ask acme";
    assert_eq!(shop.asks().unwrap_err(), no);
    let known = |shop: &Shop| shop.0.ways.refused(shop.0.context("shop"), Act::Restart, &cart());
    assert_eq!(known(&shop).as_deref(), Some(no));
    // It is known for a minute, and then asked anew.
    assert_eq!(shop.asks().unwrap_err(), no);
    assert_eq!(shop.sent().len(), 1);
    shop.0.hands.go(61);
    assert_eq!(known(&shop), None);
    shop.reviews("{\"allowed\": true}");
    assert!(shop.asks().is_ok());
    assert_eq!(shop.sent_changes(), 0);
}

#[test]
fn the_server_has_the_last_word() {
    let shop = Shop::new();
    let asked = shop.asks().unwrap();
    shop.0.fake.takes("PATCH", CART, |_| Some(status(403, "no such role", "")));
    let Outcome::Not(why) = shop.change(asked) else { panic!("it was refused") };
    assert_eq!(why, "shop refused it — you may not restart deployment shop/cart: no such role");
    assert_eq!(shop.sent_changes(), 1);
}

#[test]
fn a_review_that_isnt_answered_is_said_and_the_question_asked() {
    let shop = Shop::new();
    shop.0.fake.takes("POST", REVIEWS, |_| Some(status(403, "no reviews here", "")));
    let asked = shop.asks().unwrap();
    assert_eq!(
        asked.note().unwrap(),
        "Whether you may patch deployments.apps couldn't be reviewed: no reviews here. The \
         cluster decides."
    );
    // Its connection breaks, and its program doesn't start.
    shop.0.fake.takes("POST", REVIEWS, |_| None);
    assert!(shop.asks().unwrap().note().unwrap().contains("the connection broke"));
    let name = format!("shop POST {REVIEWS}");
    shop.0.doors.lock().unwrap().problems.insert(name, Problem::NoKubectl);
    assert!(shop.asks().unwrap().note().is_some());
}

#[test]
fn another_object_of_that_name_isnt_hit() {
    let shop = Shop::new();
    let asked = shop.asks().unwrap();
    shop.0.fake.says(CART, Some(object("u-2", 1)));
    // As the API server does: an object's uid can't be changed.
    shop.0.fake.takes("PATCH", CART, |asked| {
        let is_other = !String::from_utf8_lossy(&asked.body).contains("u-2");
        Some(if is_other { status(422, "is immutable", "metadata.uid") } else { object("u-2", 2) })
    });
    let Outcome::Not(why) = shop.change(asked) else { panic!("it was refused") };
    assert_eq!(
        why,
        "deployment shop/cart was replaced meanwhile by another of its name: nothing was restarted \
         — look again."
    );
    // One that is gone, before the question and after it.
    shop.0.fake.says(CART, None);
    assert!(shop.asks().unwrap_err().ends_with("isn't there any more: nothing to restart."));
}

fn set(of: ContextSettings) -> crate::Contexts {
    contexts_set(ALL, &BTreeMap::from([("shop".to_owned(), of)]))
}

#[test]
fn nothing_is_asked_where_nothing_may_be_changed() {
    let shop = Shop::new();
    let read_only = set(ContextSettings { writable: Some(false), ..Default::default() });
    shop.0.ways.tell(&read_only);
    let context = read_only.get("shop").unwrap();
    let served = served("deployments");
    let asks = block_on(shop.0.ways.asks(context, Wish::Restart, &served, &cart()));
    assert_eq!(asks.unwrap_err(), READ_ONLY);
    // Nor by who still has the context as it was.
    assert!(shop.asks().is_err());
    assert!(shop.sent().is_empty() && shop.only().is_empty());
}

#[test]
fn a_context_that_changed_while_it_was_asked_gets_nothing() {
    let production = ContextSettings { class: Some(Class::Production), ..Default::default() };
    let unclear = ContextSettings { is_class_unclear: true, ..Default::default() };
    let read_only = ContextSettings { writable: Some(false), ..Default::default() };
    let elsewhere =
        ALL.replacen("cluster: shop, user: nobody", "cluster: payments, user: nobody", 1);
    let nobody = ALL.replacen("name: shop", "name: other", 1);
    for (contexts, says) in [
        (set(production), CHANGED_CONTEXT),
        (set(unclear), CHANGED_CONTEXT),
        (set(read_only), CHANGED_CONTEXT),
        (contexts(&elsewhere), CHANGED_CONTEXT),
        (contexts(&nobody), GONE_CONTEXT),
    ] {
        // Before the yes is looked at, and between its way and the sending.
        for is_late in [false, true] {
            let shop = Shop::new();
            let asked = shop.asks().unwrap();
            let ways = &shop.0.ways;
            let outcome = if is_late {
                let changing = block_on(ways.change(vec![asked.person_said_yes()])).unwrap();
                ways.tell(&contexts);
                goes(changing)
            } else {
                ways.tell(&contexts);
                shop.change(asked)
            };
            let says = says.to_owned();
            let expected = if is_late { Outcome::Left(says) } else { Outcome::Not(says) };
            assert_eq!(outcome, expected);
            assert_eq!(shop.sent_changes(), 0);
            assert!(shop.only().iter().all(|it| it.1), "{:?}", shop.only());
        }
    }
}

/// It is as it was, and was another in between, or not there.
#[test]
fn a_question_doesnt_outlive_its_context() {
    let own = contexts_set(ALL, &BTreeMap::new());
    let read_only = set(ContextSettings { writable: Some(false), ..Default::default() });
    for between in [read_only, crate::Contexts::default()] {
        let shop = Shop::new();
        let asked = shop.asks().unwrap();
        shop.0.ways.tell(&between);
        shop.0.ways.tell(&own);
        assert!(own.as_asked(asked.context()).is_some());
        assert_eq!(shop.change(asked), Outcome::Not(CHANGED_CONTEXT.into()));
        assert_eq!(shop.sent_changes(), 0);
        // One that is asked from then on holds, however often the same is told.
        let context = shop.0.context("shop");
        block_on(shop.0.ways.get(context, For::Page, version())).unwrap();
        let asked = shop.asks().unwrap();
        shop.0.ways.tell(&own);
        assert!(matches!(shop.change(asked), Outcome::Done(_)));
    }
}

#[test]
fn a_mark_that_cant_be_understood_is_productions() {
    let of = |settings| set(settings).get("shop").unwrap().is_as_production();
    let class = |class| ContextSettings { class, ..Default::default() };
    assert!(of(class(Some(Class::Production))));
    assert!(!of(class(Some(Class::Remote))) && !of(class(None)));
    assert!(of(ContextSettings { is_class_unclear: true, ..Default::default() }));
}

#[test]
fn a_lost_answer_is_neither_done_nor_undone_and_nothing_is_sent_again() {
    let shop = Shop::new();
    for (generation, now) in [
        (3, "So far it is as it was."),
        (4, "It was changed since the question, by this or by another."),
    ] {
        shop.0.fake.says(CART, Some(object("u-1", 3)));
        let asked = shop.asks().unwrap();
        let before = shop.sent_changes();
        shop.0.fake.says(CART, Some(object("u-1", generation)));
        shop.0.fake.takes("PATCH", CART, |_| None);
        let Outcome::Unknown(says) = shop.change(asked) else { panic!("nobody knows") };
        assert_eq!(
            says,
            format!(
                "It isn't known whether deployment shop/cart was restarted (the connection \
                 broke). {now} It isn't sent again."
            )
        );
        assert_eq!(shop.sent_changes(), before + 1);
    }
    // A server that fails may have done it, and so may one that kubectl lost.
    for reply in [
        status(500, "etcdserver: request timed out", ""),
        status(504, "timeout", ""),
        Reply::words(500, "unexpected EOF"),
    ] {
        shop.0.fake.says(CART, Some(object("u-1", 3)));
        let asked = shop.asks().unwrap();
        shop.0.fake.takes("PATCH", CART, move |_| Some(reply.clone()));
        assert!(matches!(shop.change(asked), Outcome::Unknown(_)));
    }
}

#[test]
fn what_never_reached_the_cluster_wasnt_done() {
    let shop = Shop::new();
    for said in [
        "dial tcp 10.0.0.1:443: i/o timeout",
        "getting credentials: exec: executable aws failed with exit code 255",
    ] {
        let asked = shop.asks().unwrap();
        shop.0.fake.takes("PATCH", CART, move |_| Some(Reply::words(500, said)));
        let outcome = shop.change(asked);
        assert!(matches!(outcome, Outcome::Not(_)), "{said}: {outcome:?}");
    }
    let asked = shop.asks().unwrap();
    let name = format!("shop PATCH {CART}");
    let problem = Problem::SignInFailed(Some(Why::Expired));
    shop.0.doors.lock().unwrap().problems.insert(name, problem);
    let Outcome::Not(why) = shop.change(asked) else { panic!("there was no way") };
    assert!(why.starts_with("Nothing was changed. "), "{why}");
    let error = Came::of_error(&Error::TimedOut);
    assert!(matches!(error, Came::Lost(why) if why == "no answer in 30 s"));
}

#[test]
fn one_change_at_a_time_and_none_for_who_has_left() {
    let shop = Shop::new();
    let (first, second) = (shop.asks().unwrap(), shop.asks().unwrap());
    let third = shop.asks().unwrap();
    let (goes_on, waits) = mpsc::channel::<()>();
    let waits = std::sync::Mutex::new(waits);
    shop.0.fake.takes("PATCH", CART, move |_| {
        let _ = waits.lock().unwrap().recv();
        Some(Reply::json(200, "{}"))
    });
    let ways = &shop.0.ways;
    let changing = block_on(ways.change(vec![first.person_said_yes()])).unwrap();
    let going = shop.0.pool.spawn_with_handle(changing.goes(|_| true)).unwrap();
    until("it is sent", || shop.sent_changes() == 1);
    assert!(ways.is_changing());

    // The second waits for its turn. Whoever leaves before that sends nothing.
    let ready = Arc::new(AtomicUsize::new(0));
    let counts = ready.clone();
    let waiting = ways.change(vec![second.person_said_yes()]);
    let waiting = shop.0.pool.spawn_with_handle(async move {
        let changing = waiting.await;
        counts.fetch_add(1, Ordering::SeqCst);
        changing
    });
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(ready.load(Ordering::SeqCst), 0);
    goes_on.send(()).unwrap();
    assert!(matches!(block_on(going)[..], [(_, Outcome::Done(_))]));
    let changing = block_on(waiting.unwrap()).unwrap();
    drop(changing);
    assert!(!ways.is_changing());
    assert_eq!(shop.sent_changes(), 1);
    assert!(shop.only().iter().all(|it| it.1), "each is closed: {:?}", shop.only());

    // One that is left while its way opens.
    drop(ways.change(vec![third.person_said_yes()]));
    assert_eq!(shop.sent_changes(), 1);
}

#[test]
fn a_context_that_isnt_connected_takes_none() {
    let shop = Shop::new();
    let ways = &shop.0.ways;
    let served = served("deployments");
    let payments = shop.0.context("payments");
    let asks = block_on(ways.asks(payments, Wish::Restart, &served, &cart()));
    assert_eq!(asks.unwrap_err(), "payments isn't connected now: nothing was changed.");
    assert!(shop.sent().is_empty());
}

#[test]
fn a_pod_has_no_restart() {
    let shop = Shop::new();
    let refused = Act::Restart.refused(&served("pods"), shop.0.context("shop"));
    assert_eq!(refused.unwrap(), "A Pod has no restart.");
}

fn to(many: u32) -> Wish {
    Wish::Scale(Replicas::To(many))
}

fn by(many: i32) -> Wish {
    Wish::Scale(Replicas::By(many))
}

#[test]
fn a_scale_is_sent_at_the_version_it_was_read_at_last() {
    let shop = Shop::new();
    shop.has("u-1", "41", 3);
    shop.0.fake.takes("PATCH", SCALED, |_| Some(Reply::json(200, "{}")));
    let asked = shop.asks_to(by(1)).unwrap();
    assert_eq!(asked.change(), Change::Scale { from: 3, to: 4 });
    let review = String::from_utf8(shop.sent()[0].body.clone()).unwrap();
    assert!(review.contains("\"subresource\":\"scale\""), "{review}");
    // A pod has come since: another version, and as many as were asked about.
    shop.has("u-1", "42", 3);
    let done = shop.change(asked);
    assert_eq!(done, Outcome::Done("Scaled deployment shop/cart from 3 to 4 in shop.".into()));
    let sent = shop.sent().pop().unwrap();
    assert_eq!((&*sent.method, sent.path), ("PATCH", format!("{SCALED}?fieldManager=overterm")));
    assert_eq!(sent.headers["content-type"], "application/merge-patch+json");
    let body = String::from_utf8(sent.body).unwrap();
    assert_eq!(body, "{\"metadata\":{\"resourceVersion\":\"42\"},\"spec\":{\"replicas\":4}}");
    assert_eq!(shop.only().pop().unwrap(), (format!("shop PATCH {SCALED}"), true));
}

#[test]
fn a_number_that_is_none_or_is_there_already_isnt_asked_about() {
    let shop = Shop::new();
    shop.has("u-1", "41", 3);
    let already = |many| format!("deployment shop/cart has {many} replicas already.");
    assert_eq!(shop.asks_to(to(3)).unwrap_err(), already(3));
    assert_eq!(shop.asks_to(to(10_001)).unwrap_err(), NO_NUMBER);
    assert!(!shop.asks_to(to(2)).unwrap().change().is_grave());
    assert!(shop.asks_to(to(0)).unwrap().change().is_grave());
    shop.has("u-1", "42", 0);
    assert_eq!(shop.asks_to(by(-1)).unwrap_err(), already(0));
    let context = shop.0.context("shop");
    assert_eq!(block_on(shop.0.ways.replicas(context, &cart())), Ok(0));
    // One that says nothing of them isn't guessed at.
    let nothing = "{\"metadata\": {\"name\": \"cart\", \"namespace\": \"shop\", \"uid\": \"u-1\"}}";
    shop.0.fake.says(SCALED, Some(Reply::json(200, nothing)));
    let why = "Couldn't read deployment shop/cart: the answer has no replicas.";
    assert_eq!(shop.asks_to(by(1)).unwrap_err(), why);
    assert_eq!(shop.sent_changes(), 0);
}

#[test]
fn a_scale_hits_what_was_asked_about_or_nothing() {
    let shop = Shop::new();
    shop.0.fake.takes("PATCH", SCALED, |_| Some(status(409, "it was modified", "")));
    let after = |uid: &str, many| {
        shop.has("u-1", "41", 3);
        let asked = shop.asks_to(by(1)).unwrap();
        shop.has(uid, "50", many);
        let Outcome::Not(why) = shop.change(asked) else { panic!("it was another") };
        why
    };
    assert!(after("u-2", 3).contains("was replaced meanwhile by another of its name"));
    assert_eq!(
        after("u-1", 5),
        "deployment shop/cart has 5 replicas by now, which the question wasn't about: nothing \
         was done — look again."
    );
    assert_eq!(shop.sent_changes(), 0);
    // Between that look and the sending.
    let why = after("u-1", 3);
    assert_eq!(
        why,
        "deployment shop/cart changed meanwhile, and nothing was done: it was modified — look \
         again."
    );
    assert_eq!(shop.sent_changes(), 1);
}

#[test]
fn a_scale_whose_answer_is_lost_says_how_many_it_is_to_have_now() {
    let shop = Shop::new();
    shop.has("u-1", "41", 3);
    let asked = shop.asks_to(by(1)).unwrap();
    shop.0.fake.takes("PATCH", SCALED, |_| None);
    let Outcome::Unknown(says) = shop.change(asked) else { panic!("nobody knows") };
    assert_eq!(
        says,
        "It isn't known whether deployment shop/cart was scaled (the connection broke). It is to \
         have 3 replicas now. It isn't sent again."
    );
    assert_eq!(shop.sent_changes(), 1);
}

#[test]
fn who_may_not_scale_may_restart_all_the_same() {
    let shop = Shop::new();
    shop.has("u-1", "41", 3);
    shop.0.fake.takes("POST", REVIEWS, |asked| {
        let is_scale = String::from_utf8_lossy(&asked.body).contains("\"scale\"");
        let body = format!("{{\"status\": {{\"allowed\": {}}}}}", !is_scale);
        Some(Reply::json(201, body))
    });
    let no = "The cluster's access review says you may not patch deployments.apps/scale in shop.";
    assert_eq!(shop.asks_to(by(1)).unwrap_err(), no);
    assert!(shop.asks().is_ok());
    let context = shop.0.context("shop");
    assert_eq!(shop.0.ways.refused(context, Act::Scale, &cart()).as_deref(), Some(no));
    assert_eq!(shop.0.ways.refused(context, Act::Restart, &cart()), None);
}

#[test]
fn a_delete_goes_once_to_the_object_that_was_asked_about() {
    let shop = Shop::new();
    shop.0.fake.takes("DELETE", CART, |_| Some(Reply::json(200, "{}")));
    let asked = shop.asks_to(Wish::Delete).unwrap();
    assert!(asked.change().is_grave());
    let done = shop.change(asked);
    assert_eq!(done, Outcome::Done("Deleted deployment shop/cart in shop.".into()));
    let sent = shop.sent().pop().unwrap();
    assert_eq!((&*sent.method, &*sent.path), ("DELETE", CART));
    assert!(String::from_utf8_lossy(&sent.body).contains("\"preconditions\":{\"uid\":\"u-1\"}"));
    assert_eq!(shop.only().pop().unwrap(), (format!("shop DELETE {CART}"), true));

    // Another has its name by now: the server says so by both uids.
    let asked = shop.asks_to(Wish::Delete).unwrap();
    let no = "Precondition failed: UID in precondition: u-1, UID in object meta: u-2";
    shop.0.fake.takes("DELETE", CART, move |_| Some(status(409, no, "")));
    let Outcome::Not(why) = shop.change(asked) else { panic!("it was refused") };
    assert_eq!(
        why,
        "deployment shop/cart was replaced meanwhile by another of its name: nothing was deleted \
         — look again."
    );
    let asked = shop.asks_to(Wish::Delete).unwrap();
    shop.0.fake.takes("DELETE", CART, |_| Some(status(404, "not found", "")));
    let Outcome::Not(why) = shop.change(asked) else { panic!("it was refused") };
    assert_eq!(why, "deployment shop/cart isn't there any more: nothing to delete.");
}

#[test]
fn a_delete_whose_answer_is_lost_says_whether_it_is_there() {
    let shop = Shop::new();
    let going = "{\"metadata\": {\"name\": \"cart\", \"namespace\": \"shop\", \"uid\": \"u-1\", \
                 \"deletionTimestamp\": \"2026-12-28T04:24:10Z\"}}";
    for (now, says) in [
        (None, "It isn't there any more."),
        (Some(Reply::json(200, going)), "It is being deleted."),
        (Some(object("u-1", 3)), "So far it is as it was."),
        (Some(object("u-2", 1)), "Another object has its name by now."),
    ] {
        shop.0.fake.says(CART, Some(object("u-1", 3)));
        let asked = shop.asks_to(Wish::Delete).unwrap();
        shop.0.fake.says(CART, now);
        shop.0.fake.takes("DELETE", CART, |_| None);
        let before = shop.sent_changes();
        let Outcome::Unknown(why) = shop.change(asked) else { panic!("nobody knows") };
        assert!(
            why.starts_with("It isn't known whether deployment shop/cart was deleted"),
            "{why}"
        );
        assert!(why.contains(says), "{why}");
        assert_eq!(shop.sent_changes(), before + 1);
    }
}

#[test]
fn several_are_deleted_one_after_another_each_by_its_uid() {
    let shop = Shop::new();
    let several = shop.asks_of(&["a", "b", "c", "d"], &["a", "b", "d"]).unwrap();
    assert_eq!(several.gone, [pod("c")]);
    assert_eq!(shop.sent_changes(), 0, "nobody has said yes");
    // One way for all the reviews, and one review for each.
    assert_eq!(shop.only(), [(format!("shop POST {REVIEWS}"), true)]);
    assert_eq!(shop.sent().len(), 4);
    let changing = shop.changing(several).unwrap();
    let mut begun = Vec::new();
    let became = block_on(changing.goes(|at| {
        begun.push(at);
        true
    }));
    assert!(became.iter().all(|it| matches!(it.1, Outcome::Done(_))), "{became:?}");
    assert_eq!((begun, shop.deleted()), (vec![0, 1, 2], vec!["a".into(), "b".into(), "d".into()]));
    let paths = ["a", "b", "d"].map(|it| pod(it).path()).join(" ");
    assert_eq!(shop.only()[1..], [(format!("shop DELETE {paths}"), true)]);
    for (sent, name) in shop.sent()[4..].iter().zip(["a", "b", "d"]) {
        let body = String::from_utf8_lossy(&sent.body).into_owned();
        assert!(body.contains(&format!("\"preconditions\":{{\"uid\":\"u-{name}\"}}")), "{body}");
    }
    assert!(!shop.0.ways.is_changing());
}

#[test]
fn one_that_is_refused_doesnt_keep_the_others() {
    let shop = Shop::new();
    let several = shop.asks_of(&["a", "b", "c"], &["a", "b", "c"]).unwrap();
    let no = "Precondition failed: UID in precondition: u-b, UID in object meta: u-9";
    shop.0.fake.takes("DELETE", &pod("b").path(), move |_| Some(status(409, no, "")));
    let became = block_on(shop.changing(several).unwrap().goes(|_| true));
    let says = summed(Act::Delete, &became, "shop");
    assert_eq!(says.0, "Deleted 2 of 3 pods in shop.");
    let [why] = &says.1[..] else { panic!("{says:?}") };
    assert!(why.starts_with("pod shop/b was replaced meanwhile"), "{why}");
    assert_eq!(shop.deleted(), ["a", "b", "c"]);
}

/// Each by its own uid, and one that is another by now keeps nobody else.
#[test]
fn several_are_restarted_each_by_its_own_uid() {
    let shop = Shop::new();
    let of = |name: &str| Place { name: name.into(), ..cart() };
    for name in ["cart", "desk", "till"] {
        let text = format!(
            "{{\"metadata\": {{\"name\": \"{name}\", \"namespace\": \"shop\", \"uid\": \
             \"u-{name}\"}}}}"
        );
        shop.0.fake.says(&of(name).path(), Some(Reply::json(200, text)));
        let another = "metadata.uid: Invalid value: field is immutable";
        shop.0.fake.takes("PATCH", &of(name).path(), move |_| {
            Some(match name {
                "desk" => status(422, another, "metadata.uid"),
                _ => Reply::json(200, "{}"),
            })
        });
    }
    let places = ["cart", "desk", "gone", "till"].map(of).to_vec();
    let (context, served) = (shop.0.context("shop"), served("deployments"));
    let asks = shop.0.ways.asks_of_several(context, Wish::Restart, &served, places.clone());
    let several = block_on(asks).unwrap();
    assert_eq!((several.asked.len(), &several.gone[..]), (3, &places[2..3]));
    assert!(!several.wants_the_number());
    assert_eq!(shop.sent_changes(), 0, "nobody has said yes");
    let became = block_on(shop.changing(several).unwrap().goes(|_| true));
    let (line, others) = summed(Act::Restart, &became, "shop");
    assert_eq!(line, "Restarted 2 of 3 deployments in shop.");
    let [why] = &others[..] else { panic!("{others:?}") };
    assert!(why.starts_with("deployment shop/desk was replaced meanwhile"), "{why}");
    let sent: Vec<_> = shop.sent().into_iter().filter(|it| it.method == "PATCH").collect();
    assert_eq!(sent.len(), 3);
    for (sent, name) in sent.iter().zip(["cart", "desk", "till"]) {
        let body = String::from_utf8_lossy(&sent.body);
        assert!(sent.path.starts_with(&of(name).path()), "{}", sent.path);
        assert!(body.contains(&format!("\"uid\":\"u-{name}\"")), "{body}");
    }
    // Nothing else is done to several.
    for wish in [to(2), Wish::Pause] {
        let asks = shop.0.ways.asks_of_several(context, wish, &served, places.clone());
        let word = wish.act().word();
        let no = format!("Several are selected: {word} is for one at a time.");
        assert_eq!(block_on(asks).unwrap_err(), no);
    }
}

/// Nobody knows what the one that wasn't answered did, or why: the others stay.
#[test]
fn after_one_that_isnt_answered_no_other_is_sent() {
    let busy = || Some(status(429, "too many requests", ""));
    for (is_lost, says, why) in [
        (true, "It isn't known whether pod shop/b was deleted", "wasn't answered."),
        (false, "The cluster is busy (429)", "The cluster is busy."),
    ] {
        let shop = Shop::new();
        let several = shop.asks_of(&["a", "b", "c", "d"], &["a", "b", "c", "d"]).unwrap();
        let answer = move |_: &Request| if is_lost { None } else { busy() };
        shop.0.fake.takes("DELETE", &pod("b").path(), answer);
        let became = block_on(shop.changing(several).unwrap().goes(|_| true));
        let (line, others) = summed(Act::Delete, &became, "shop");
        assert_eq!((&*line, others.len()), ("Deleted 1 of 4 pods in shop.", 2));
        assert!(others[0].starts_with(says), "{others:?}");
        assert!(others[1].starts_with("Not deleted: shop/c, shop/d. "), "{others:?}");
        assert!(others[1].ends_with(why), "{others:?}");
        assert_eq!(shop.deleted(), ["a", "b"]);
        assert!(shop.only().iter().all(|it| it.1), "{:?}", shop.only());
        assert!(!shop.0.ways.is_changing());
    }
}

#[test]
fn a_context_that_changes_between_two_ends_it() {
    let shop = Shop::new();
    let several = shop.asks_of(&["a", "b", "c"], &["a", "b", "c"]).unwrap();
    let read_only = set(ContextSettings { writable: Some(false), ..Default::default() });
    let changing = shop.changing(several).unwrap();
    let became = block_on(changing.goes(|at| {
        if at == 1 {
            shop.0.ways.tell(&read_only);
        }
        true
    }));
    let left = Outcome::Left(CHANGED_CONTEXT.into());
    assert!(matches!(became[0].1, Outcome::Done(_)));
    assert_eq!((&became[1].1, &became[2].1), (&left, &left));
    assert_eq!(shop.deleted(), ["a"]);

    // Nobody looks at it any more.
    let shop = Shop::new();
    let several = shop.asks_of(&["a", "b"], &["a", "b"]).unwrap();
    let became = block_on(shop.changing(several).unwrap().goes(|at| at == 0));
    assert!(matches!(became[1].1, Outcome::Left(_)));
    assert_eq!(shop.deleted(), ["a"]);
}

#[test]
fn several_that_cant_be_asked_about_are_said() {
    let shop = Shop::new();
    let none = shop.asks_of(&["a", "b"], &[]).unwrap_err();
    assert_eq!(none, "None of them is there any more: nothing to delete.");
    // One that may not be is enough.
    shop.0.ways.tell(&crate::Contexts::default());
    let shop = Shop::new();
    shop.0.fake.takes("POST", REVIEWS, |asked| {
        let is_b = String::from_utf8_lossy(&asked.body).contains("\"name\":\"b\"");
        Some(Reply::json(201, format!("{{\"status\": {{\"allowed\": {}}}}}", !is_b)))
    });
    let no = "The cluster's access review says you may not delete pods in shop — of pod shop/b. \
              Nothing was changed.";
    assert_eq!(shop.asks_of(&["a", "b"], &["a", "b"]).unwrap_err(), no);
    let context = shop.0.context("shop");
    assert!(shop.0.ways.refused(context, Act::Delete, &pod("b")).is_some());
    assert_eq!(shop.0.ways.refused(context, Act::Delete, &pod("a")), None);

    let names: Vec<_> = (0..51).map(|it| format!("p{it}")).collect();
    let names: Vec<_> = names.iter().map(|it| &**it).collect();
    let before = shop.sent().len();
    assert!(shop.asks_of(&names, &[]).unwrap_err().starts_with("51 are selected: at most 50"));
    assert_eq!(shop.sent().len(), before);
    // Who doesn't answer isn't asked for each of them.
    shop.0.fake.takes("POST", REVIEWS, |_| None);
    let several = shop.asks_of(&names[..50], &names[..50]).unwrap();
    assert!(several.asked.iter().all(|it| it.note().is_some()));
    assert_eq!(shop.sent().len(), before + TOGETHER);
}

/// One yes is for one question: what is put together from two of them isn't sent.
#[test]
fn what_wasnt_asked_together_isnt_done_together() {
    let shop = Shop::new();
    let restarts = [shop.asks().unwrap(), shop.asks().unwrap()];
    let several = Several { asked: restarts.into(), gone: Vec::new() };
    assert_eq!(
        shop.changing(several).err().unwrap(),
        "The same object is among them twice: nothing was changed."
    );
    let restart = shop.asks().unwrap();
    let mut several = shop.asks_of(&["a"], &["a"]).unwrap();
    several.asked.push(restart);
    assert!(shop.changing(several).is_err());
    assert!(shop.changing(Several { asked: Vec::new(), gone: Vec::new() }).is_err());
    assert_eq!(shop.sent_changes(), 0);
}

#[test]
fn what_holds_values_is_asked_for_its_metadata_alone() {
    let shop = Shop::new();
    for resource in ["secrets", "configmaps"] {
        let mut served = served("pods");
        served.kind = Kind::new("", "v1", resource, true);
        let place = Place::new(served.kind.clone(), &served.name, Some("shop"), "keys");
        let text = "{\"metadata\": {\"name\": \"keys\", \"namespace\": \"shop\", \"uid\": \"u\"}}";
        shop.0.fake.says(&place.path(), Some(Reply::json(200, text)));
        let context = shop.0.context("shop");
        block_on(shop.0.ways.asks(context, Wish::Delete, &served, &place)).unwrap();
        let all = shop.0.fake.requests();
        let reads: Vec<_> = all.iter().filter(|it| it.path == place.path()).collect();
        assert_eq!(reads.len(), 1);
        assert_eq!(reads[0].headers["accept"], ONLY_METADATA);
    }
}

/// The whole of it, as a GET of it says.
fn live(version: &str, replicas: u32, more: &str) -> String {
    format!(
        "{{\"apiVersion\": \"apps/v1\", \"kind\": \"Deployment\", \"metadata\": {{\"name\": \
         \"cart\", \"namespace\": \"shop\", \"uid\": \"u-1\", \"generation\": 3, \
         \"resourceVersion\": \"{version}\"{more}}}, \"spec\": {{\"replicas\": {replicas}, \
         \"template\": {{\"spec\": {{\"containers\": [{{\"name\": \"app\", \"env\": [{{\"name\": \
         \"DB_PASSWORD\", \"value\": \"hunter22\"}}]}}]}}}}}}}}"
    )
}

const CONFLICT: &str = "{\"kind\": \"Status\", \"reason\": \"Conflict\", \"message\": \"Apply \
    failed with 1 conflict\", \"details\": {\"causes\": [{\"reason\": \"FieldManagerConflict\", \
    \"message\": \"conflict with \\\"helm\\\" using apps/v1\", \"field\": \".spec.replicas\"}]}}";

impl Shop {
    /// Its deployment is there whole, at 3 replicas, and a dry run makes 5 of them.
    fn editable() -> Self {
        let shop = Self::new();
        shop.0.fake.says(CART, Some(Reply::json(200, live("41", 3, ""))));
        shop.0.fake.takes("PATCH", CART, |_| Some(Reply::json(200, live("41", 5, ""))));
        shop
    }

    fn edited(&self) -> Edited {
        let whole: Value = serde_json::from_str(&live("41", 3, "")).unwrap();
        let base = yaml::text(&whole).unwrap();
        let typed = base.replace("replicas: 3", "replicas: 5");
        Edited { typed, base, uid: "u-1".into() }
    }

    fn tries(&self, context: &str, edited: Edited) -> Result<Tried, Untried> {
        let context = self.0.context(context);
        block_on(self.0.ways.tries(context, &served("deployments"), &cart(), edited))
    }

    fn patches(&self) -> Vec<Request> {
        self.sent().into_iter().filter(|it| it.method == "PATCH").collect()
    }
}

#[test]
fn a_text_is_tried_and_then_applied_once() {
    let shop = Shop::editable();
    let tried = shop.tries("shop", shop.edited()).unwrap();
    let dry = shop.patches();
    assert_eq!(dry.len(), 1);
    assert_eq!(dry[0].path, format!("{CART}?fieldManager=overterm&dryRun=All"));
    let new: Vec<_> = tried.lines.iter().map(|it| it.text.trim()).collect();
    assert!(new.contains(&"replicas: 3") && new.contains(&"replicas: 5"), "{new:?}");
    assert!(!format!("{tried:?}").contains("hunter22"));
    let asked = tried.asked;
    assert_eq!(asked.change(), Change::Apply { forced: false });
    assert!(asked.tells().is_empty() && !asked.wants_the_name());

    let done = shop.change(asked);
    assert_eq!(done, Outcome::Done("Applied the edits to deployment shop/cart in shop.".into()));
    let sent = shop.patches();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[1].path, format!("{CART}?fieldManager=overterm"));
    assert_eq!(sent[1].headers["content-type"], "application/apply-patch+yaml");
    assert_eq!(sent[0].body, sent[1].body, "what was tried and nothing else");
    let body: Value = serde_json::from_slice(&sent[1].body).unwrap();
    let metadata = &body["metadata"];
    assert_eq!((&metadata["uid"], &metadata["resourceVersion"]), (&"u-1".into(), &"41".into()));
    assert_eq!(body["spec"]["replicas"], 5);
    let env = &body["spec"]["template"]["spec"]["containers"][0]["env"][0];
    assert_eq!(env["value"], "hunter22");
    // Each by a way of its own, which is closed.
    let own = (format!("shop PATCH {CART}"), true);
    assert_eq!(shop.only()[1..], [own.clone(), own]);
}

#[test]
fn a_text_of_what_changed_meanwhile_isnt_tried() {
    let shop = Shop::editable();
    let edited = shop.edited();
    shop.0.fake.says(CART, Some(Reply::json(200, live("42", 4, ""))));
    assert_eq!(shop.tries("shop", edited.clone()).unwrap_err(), Untried::Moved);
    let another = live("43", 3, "").replace("u-1", "u-2");
    shop.0.fake.says(CART, Some(Reply::json(200, another)));
    assert_eq!(shop.tries("shop", edited.clone()).unwrap_err(), Untried::Moved);
    assert!(shop.patches().is_empty());
    // Only its state is another: it is tried at the version that it has.
    shop.0.fake.says(CART, Some(Reply::json(200, live("44", 3, ""))));
    let tried = shop.tries("shop", edited.clone()).unwrap();
    assert!(String::from_utf8_lossy(&shop.patches()[0].body).contains("\"44\""));
    // And changed after that, it is refused by the server and not sent again.
    shop.0.fake.takes("PATCH", CART, |_| Some(status(409, "the object has been modified", "")));
    let Outcome::Not(why) = shop.change(tried.asked) else { panic!("it was done") };
    assert!(why.contains("changed meanwhile, and nothing was done"), "{why}");
    assert_eq!(shop.patches().len(), 2);
    // While it is tried.
    assert_eq!(shop.tries("shop", edited).unwrap_err(), Untried::Moved);
}

#[test]
fn a_field_of_anothers_is_taken_over_only_as_the_question_says() {
    let shop = Shop::editable();
    shop.0.fake.takes("PATCH", CART, |asked| {
        let is_forced = asked.path.contains("force=true");
        Some(if is_forced {
            Reply::json(200, live("41", 5, ""))
        } else {
            Reply::json(409, CONFLICT)
        })
    });
    let tried = shop.tries("shop", shop.edited()).unwrap();
    let sent = shop.patches();
    assert!(sent.len() == 2 && sent.iter().all(|it| it.path.contains("dryRun=All")));
    assert_eq!(tried.asked.change(), Change::Apply { forced: true });
    let tells = tried.asked.tells().join("\n");
    assert!(tells.contains(".spec.replicas (helm)") && tells.contains("takes these over"));
    assert!(matches!(shop.change(tried.asked), Outcome::Done(_)));
    let last = shop.patches().pop().unwrap();
    assert_eq!(last.path, format!("{CART}?fieldManager=overterm&force=true"));
}

#[test]
fn on_production_the_name_is_typed_and_nothing_taken_over() {
    let production = ContextSettings { class: Some(Class::Production), ..Default::default() };
    on_production(set(production));
    on_production(set(ContextSettings { is_class_unclear: true, ..Default::default() }));
}

fn on_production(contexts: crate::Contexts) {
    let shop = Shop::editable();
    shop.0.ways.tell(&contexts);
    let context = contexts.get("shop").unwrap();
    block_on(shop.0.ways.get(context, For::Page, version())).unwrap();
    let tries =
        |edited| block_on(shop.0.ways.tries(context, &served("deployments"), &cart(), edited));
    assert!(tries(shop.edited()).unwrap().asked.wants_the_name());
    shop.0.fake.takes("PATCH", CART, |_| Some(Reply::json(409, CONFLICT)));
    let Untried::Why(why) = tries(shop.edited()).unwrap_err() else { panic!("it moved") };
    assert!(why.contains("(helm)") && why.contains("never taken over on production"), "{why}");
    assert!(shop.patches().iter().all(|it| !it.path.contains("force")));
}

#[test]
fn a_trial_that_fails_changes_nothing_and_is_said() {
    let shop = Shop::editable();
    let why = |shop: &Shop| match shop.tries("shop", shop.edited()).unwrap_err() {
        Untried::Why(why) | Untried::NoPlace(why) => why,
        Untried::Moved => panic!("it moved"),
    };
    let webhook = "admission webhook \\\"acme\\\" does not support dry run";
    shop.0.fake.takes("PATCH", CART, move |_| Some(status(400, webhook, "")));
    assert!(why(&shop).contains("can't be asked without doing it"));
    shop.0.fake.takes("PATCH", CART, |_| Some(status(422, "spec.replicas: Invalid", "")));
    assert_eq!(why(&shop), "The cluster wouldn't take it: spec.replicas: Invalid");
    shop.0.fake.takes("PATCH", CART, |_| None);
    assert!(why(&shop).starts_with("Nothing was changed. The trial"));
    // What can't be sent isn't.
    let sent = shop.patches().len();
    let edited = Edited { typed: "kind: [".into(), ..shop.edited() };
    assert!(matches!(shop.tries("shop", edited), Err(Untried::Why(why)) if why.contains("YAML")));
    shop.reviews("{\"allowed\": false}");
    shop.0.hands.go(61);
    assert!(why(&shop).contains("you may not patch deployments.apps"));
    assert_eq!(shop.patches().len(), sent);
}

#[test]
fn a_text_isnt_even_tried_where_nothing_may_be_changed() {
    let shop = Shop::editable();
    let read_only = ContextSettings { writable: Some(false), ..Default::default() };
    let contexts = set(read_only);
    let context = contexts.get("shop").unwrap();
    let before = shop.0.fake.requests().len();
    let tried =
        block_on(shop.0.ways.tries(context, &served("deployments"), &cart(), shop.edited()));
    assert_eq!(tried.unwrap_err(), Untried::Why(READ_ONLY.into()));
    assert_eq!(shop.0.fake.requests().len(), before);
}

fn paused(uid: &str, is_paused: bool) -> Reply {
    let text = format!(
        "{{\"metadata\": {{\"name\": \"cart\", \"namespace\": \"shop\", \"uid\": \"{uid}\"}}, \
         \"spec\": {{\"replicas\": 3, \"paused\": {is_paused}}}}}"
    );
    Reply::json(200, text)
}

#[test]
fn a_rollout_stands_still_and_goes_on() {
    let shop = Shop::new();
    for (is_paused, says) in [(false, "Paused"), (true, "Resumed")] {
        shop.0.fake.says(CART, Some(paused("u-1", is_paused)));
        let asked = shop.asks_to(Wish::Pause).unwrap();
        assert!(!asked.wants_the_name());
        let done = format!("{says} deployment shop/cart's rollout in shop.");
        assert_eq!(shop.change(asked), Outcome::Done(done));
    }
    assert_eq!(shop.sent_changes(), 2);
    // Of another object it is never done.
    let asked = shop.asks_to(Wish::Pause).unwrap();
    let no = |_: &Request| Some(status(422, "metadata.uid: Invalid value", "metadata.uid"));
    shop.0.fake.takes("PATCH", CART, no);
    let Outcome::Not(why) = shop.change(asked) else { panic!("it was done") };
    assert!(why.contains("replaced meanwhile") && why.contains("nothing was resumed"), "{why}");
}

#[test]
fn nobody_knows_whether_it_stands_still_and_how_it_is_is_said() {
    let shop = Shop::new();
    shop.0.fake.says(CART, Some(paused("u-1", false)));
    let asked = shop.asks_to(Wish::Pause).unwrap();
    shop.0.fake.takes("PATCH", CART, |_| Some(Reply::json(500, "{}")));
    shop.0.fake.says(CART, Some(paused("u-1", true)));
    let Outcome::Unknown(why) = shop.change(asked) else { panic!("somebody knows") };
    assert!(why.contains("whether deployment shop/cart was paused"), "{why}");
    assert!(why.contains("It is paused now."), "{why}");
    assert_eq!(shop.sent_changes(), 1);
}

#[test]
fn only_what_can_stand_still_does() {
    let shop = Shop::new();
    let context = shop.0.context("shop");
    let offered = |act: Act| {
        let kinds = ["pods", "deployments", "cronjobs", "nodes", "jobs"];
        kinds.into_iter().filter(move |it| act.is_offered(&served(it))).collect::<Vec<_>>()
    };
    assert_eq!(offered(Act::Pause), ["deployments", "cronjobs"]);
    assert_eq!(offered(Act::Cordon), ["nodes"]);
    assert_eq!(offered(Act::Trigger), ["cronjobs"]);
    let no = Act::Pause.refused(&served("pods"), context);
    assert_eq!(no.as_deref(), Some("A Pod has no pause."));
    let mut flux = served("deployments");
    flux.kind.group = "kustomize.toolkit.fluxcd.io".into();
    assert!(Act::Pause.refused(&flux, context).unwrap().starts_with("Flux isn't told"));
}

const NIGHTLY: &str = "/apis/batch/v1/namespaces/shop/cronjobs/nightly";
const JOBS: &str = "/apis/batch/v1/namespaces/shop/jobs";

impl Shop {
    fn schedules(&self, uid: &str, generation: u64) {
        let text = format!(
            "{{\"metadata\": {{\"name\": \"nightly\", \"namespace\": \"shop\", \"uid\": \"{uid}\", \
             \"generation\": {generation}}}, \"spec\": {{\"suspend\": true, \"jobTemplate\": {{\"spec\": \
             {{\"template\": {{\"spec\": {{\"env\": \"hunter2\"}}}}}}}}}}}}"
        );
        self.0.fake.says(NIGHTLY, Some(Reply::json(200, text)));
    }

    fn triggers(&self) -> Result<Asked, String> {
        let kind = Kind::new("batch", "v1", "cronjobs", true);
        let nightly = Place::new(kind, "CronJob", Some("shop"), "nightly");
        let context = self.0.context("shop");
        block_on(self.0.ways.asks(context, Wish::Trigger, &served("cronjobs"), &nightly))
    }

    fn made(&self) -> Vec<Request> {
        let sent = self.sent().into_iter();
        sent.filter(|it| it.path.starts_with(JOBS)).collect()
    }
}

#[test]
fn a_job_is_made_of_what_was_asked_about() {
    let shop = Shop::new();
    shop.schedules("u-9", 4);
    shop.0.fake.takes("POST", JOBS, |_| Some(Reply::json(201, "{}")));
    let asked = shop.triggers().unwrap();
    let job = asked.makes().unwrap().to_owned();
    assert!(job.starts_with("nightly-manual-"), "{job}");
    assert!(!format!("{asked:?}").contains("hunter2"), "its values are in no log");
    let review = String::from_utf8(shop.sent()[0].body.clone()).unwrap();
    assert!(review.contains("\"jobs\"") && review.contains("\"create\""), "{review}");
    assert!(!review.contains("nightly"), "a role names no Job that isn't there: {review}");
    assert!(shop.made().is_empty(), "nobody has said yes");
    let done = format!("Triggered cronjob shop/nightly in shop: job shop/{job} is made.");
    assert_eq!(shop.change(asked), Outcome::Done(done));
    let made = shop.made();
    assert_eq!(made.len(), 1);
    assert_eq!(made[0].path, format!("{JOBS}?fieldManager=overterm"));
    let body = String::from_utf8(made[0].body.clone()).unwrap();
    assert!(body.contains("\"uid\":\"u-9\"") && body.contains(&job), "{body}");
    assert_eq!(shop.only()[1], (format!("shop POST {JOBS}"), true));
}

#[test]
fn a_schedule_that_changed_since_the_question_makes_no_job() {
    let shop = Shop::new();
    shop.0.fake.takes("POST", JOBS, |_| Some(Reply::json(201, "{}")));
    for (uid, generation, says) in
        [("u-9", 5, "changed meanwhile"), ("u-10", 4, "was replaced meanwhile")]
    {
        shop.schedules("u-9", 4);
        let asked = shop.triggers().unwrap();
        shop.schedules(uid, generation);
        let Outcome::Not(why) = shop.change(asked) else { panic!("it was made") };
        assert!(why.contains(says), "{why}");
    }
    assert!(shop.made().is_empty());
}

#[test]
fn a_job_that_nobody_answered_for_is_looked_for() {
    let shop = Shop::new();
    shop.schedules("u-9", 4);
    shop.0.fake.takes("POST", JOBS, |_| Some(Reply::json(500, "{}")));
    let asked = shop.triggers().unwrap();
    let job = asked.makes().unwrap().to_owned();
    let there = format!(
        "{{\"metadata\": {{\"name\": \"{job}\", \"namespace\": \"shop\", \"uid\": \"j-1\"}}}}"
    );
    shop.0.fake.says(&format!("{JOBS}/{job}"), Some(Reply::json(200, there)));
    let Outcome::Unknown(why) = shop.change(asked) else { panic!("somebody knows") };
    assert!(why.contains(&format!("job shop/{job} is there now.")), "{why}");
    assert_eq!(shop.made().len(), 1, "and it isn't sent again");
}
