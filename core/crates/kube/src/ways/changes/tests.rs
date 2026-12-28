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
use crate::change::{READ_ONLY, REVIEWS};
use crate::settings::{Class, ContextSettings};
use crate::ways::tests::{ALL, World, contexts, contexts_set, until};

const CART: &str = "/apis/apps/v1/namespaces/shop/deployments/cart";

/// What the server says of itself, with nobody between.
fn served(resource: &str) -> Served {
    use overterm_kube_rows::cluster::Cluster;
    use overterm_kube_rows::wire::{Heard, Now, Step};
    let (api, mut cluster) = (overterm_kube_fake::api::acme(), Cluster::new(1));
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
        let world = &self.0;
        let context = world.context("shop");
        block_on(world.ways.asks(context, Act::Restart, &served("deployments"), &cart()))
    }

    fn change(&self, asked: Asked) -> Outcome {
        match block_on(self.0.ways.change(asked.person_said_yes())) {
            Ok(changing) => block_on(changing.goes()),
            Err(why) => Outcome::Not(why),
        }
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
    let asks = block_on(shop.0.ways.asks(context, Act::Restart, &served, &cart()));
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
                let changing = block_on(ways.change(asked.person_said_yes())).unwrap();
                ways.tell(&contexts);
                block_on(changing.goes())
            } else {
                ways.tell(&contexts);
                shop.change(asked)
            };
            assert_eq!(outcome, Outcome::Not(says.into()));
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
    let changing = block_on(ways.change(first.person_said_yes())).unwrap();
    let going = shop.0.pool.spawn_with_handle(changing.goes()).unwrap();
    until("it is sent", || shop.sent_changes() == 1);
    assert!(ways.is_changing());

    // The second waits for its turn. Whoever leaves before that sends nothing.
    let ready = Arc::new(AtomicUsize::new(0));
    let counts = ready.clone();
    let waiting = ways.change(second.person_said_yes());
    let waiting = shop.0.pool.spawn_with_handle(async move {
        let changing = waiting.await;
        counts.fetch_add(1, Ordering::SeqCst);
        changing
    });
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(ready.load(Ordering::SeqCst), 0);
    goes_on.send(()).unwrap();
    assert!(matches!(block_on(going), Outcome::Done(_)));
    let changing = block_on(waiting.unwrap()).unwrap();
    drop(changing);
    assert!(!ways.is_changing());
    assert_eq!(shop.sent_changes(), 1);
    assert!(shop.only().iter().all(|it| it.1), "each is closed: {:?}", shop.only());

    // One that is left while its way opens.
    drop(ways.change(third.person_said_yes()));
    assert_eq!(shop.sent_changes(), 1);
}

#[test]
fn a_context_that_isnt_connected_takes_none() {
    let shop = Shop::new();
    let ways = &shop.0.ways;
    let served = served("deployments");
    let payments = shop.0.context("payments");
    let asks = block_on(ways.asks(payments, Act::Restart, &served, &cart()));
    assert_eq!(asks.unwrap_err(), "payments isn't connected now: nothing was changed.");
    assert!(shop.sent().is_empty());
}

#[test]
fn a_pod_has_no_restart() {
    let shop = Shop::new();
    let refused = Act::Restart.refused(&served("pods"), shop.0.context("shop"));
    assert_eq!(refused.unwrap(), "A Pod has no restart.");
}
