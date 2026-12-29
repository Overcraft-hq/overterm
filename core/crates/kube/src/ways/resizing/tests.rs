use futures::executor::block_on;
use overterm_kube_fake::api::acme_with_jobs;
use overterm_kube_fake::{Asked as Request, Reply};
use overterm_kube_rows::slots::For;
use serde_json::json;

use super::super::changes::tests::served_by;
use super::*;
use crate::change::{CHANGED_CONTEXT, NOT_RESIZED, Outcome, READ_ONLY, REVIEWS};
use crate::settings::ContextSettings;
use crate::ways::tests::{ALL, World, contexts_set};

const POD: &str = "/api/v1/namespaces/shop/pods/cart-7f9";
const RESIZED: &str = "/api/v1/namespaces/shop/pods/cart-7f9/resize";

fn pod() -> Place {
    Place::new(Kind::pods(), "Pod", Some("shop"), "cart-7f9")
}

struct Shop(World);

impl Shop {
    fn new() -> Self {
        let world = World::new();
        let ask = Ask { path: "/version".into(), accept: "application/json" };
        block_on(world.ways.get(world.context("shop"), For::Page, ask)).unwrap();
        let shop = Self(world);
        shop.reviews(true);
        shop.has("u-1", "7", "100m");
        shop.0.fake.takes("PATCH", RESIZED, |_| Some(Reply::json(200, "{}")));
        shop
    }

    fn reviews(&self, is_allowed: bool) {
        let body = format!("{{\"status\": {{\"allowed\": {is_allowed}}}}}");
        self.0.fake.takes("POST", REVIEWS, move |_| Some(Reply::json(201, body.clone())));
    }

    /// The pod is of a ReplicaSet of `cart`, and asks for so much.
    fn has(&self, uid: &str, version: &str, cpu: &str) {
        let of = |kind: &str, name: &str| {
            json!([{ "apiVersion": "apps/v1", "kind": kind, "name": name, "uid": "u",
                     "controller": true }])
        };
        let pod = json!({
            "metadata": { "name": "cart-7f9", "namespace": "shop", "uid": uid,
                "resourceVersion": version, "ownerReferences": of("ReplicaSet", "cart-7") },
            "spec": { "containers": [{ "name": "app",
                "env": [{ "name": "PASSWORD", "value": "hunter22" }],
                "resources": { "requests": { "cpu": cpu } } }] },
        });
        let set = json!({ "metadata": { "name": "cart-7", "ownerReferences":
            of("Deployment", "cart") } });
        for (path, body) in [(POD, pod), ("/apis/apps/v1/namespaces/shop/replicasets/cart-7", set)]
        {
            self.0.fake.says(path, Some(Reply::json(200, body.to_string())));
        }
    }

    fn sizes(&self) -> Sizes {
        block_on(self.0.ways.sizes(self.0.context("shop"), &pod())).unwrap()
    }

    fn asks_by(&self, sizes: Sizes, cpu: &str) -> Result<Asked, String> {
        let served = served_by(acme_with_jobs().that_resizes(), "pods");
        let mut typed = sizes.typed();
        typed[0][0] = cpu.into();
        let (ways, context) = (&self.0.ways, self.0.context("shop"));
        block_on(ways.asks_to_resize(context, &served, &pod(), sizes, typed))
    }

    fn asks(&self) -> Asked {
        self.asks_by(self.sizes(), "250m").unwrap()
    }

    fn change(&self, asked: Asked) -> Outcome {
        match block_on(self.0.ways.change(vec![asked.person_said_yes()])) {
            Ok(changing) => block_on(changing.goes(|_| true)).remove(0).1,
            Err(why) => Outcome::Not(why),
        }
    }

    fn patches(&self) -> Vec<Request> {
        self.0.fake.requests().into_iter().filter(|it| it.method == "PATCH").collect()
    }
}

#[test]
fn a_pod_is_resized_once_at_the_version_it_was_read_at_last() {
    let shop = Shop::new();
    let asked = shop.asks();
    assert!(shop.patches().is_empty(), "nobody has said yes");
    assert_eq!(asked.tells()[0], "  app: CPU request 100m → 250m");
    assert!(asked.tells().iter().any(|it| it.starts_with("Deployment cart makes")), "{asked:?}");
    assert!(!format!("{asked:?}").contains("hunter22"));
    assert_eq!(
        asked.as_patch(),
        "{\"spec\":{\"containers\":[{\"name\":\"app\",\"resources\":{\"requests\":{\"cpu\":\
         \"250m\"}}}]}}"
    );
    // The kubelet has said something of it since.
    shop.has("u-1", "9", "100m");
    let Outcome::Done(says) = shop.change(asked) else { panic!("it is done") };
    assert!(says.starts_with("Resized pod shop/cart-7f9 in place in shop"), "{says}");
    let sent = shop.patches();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].path, format!("{RESIZED}?fieldManager=overterm"));
    let body: serde_json::Value = serde_json::from_slice(&sent[0].body).unwrap();
    assert_eq!(body["metadata"], json!({ "uid": "u-1", "resourceVersion": "9" }));
    let reviews = shop.0.fake.requests().into_iter().find(|it| it.method == "POST").unwrap();
    assert!(String::from_utf8_lossy(&reviews.body).contains("\"subresource\":\"resize\""));
}

#[test]
fn a_pod_that_isnt_what_was_shown_or_asked_about_stays() {
    let shop = Shop::new();
    let shown = shop.sizes();
    shop.has("u-1", "8", "200m");
    let why = shop.asks_by(shown, "250m").unwrap_err();
    assert!(why.contains("has other values by now than were shown"), "{why}");
    shop.has("u-1", "8", "100m");
    for (uid, cpu, why) in
        [("u-1", "200m", "have other values by now"), ("u-2", "100m", "replaced")]
    {
        shop.has("u-1", "8", "100m");
        let asked = shop.asks();
        shop.has(uid, "9", cpu);
        let Outcome::Not(says) = shop.change(asked) else { panic!("it was another") };
        assert!(says.contains(why), "{says}");
    }
    assert!(shop.patches().is_empty());
}

#[test]
fn nothing_is_asked_where_it_cant_be() {
    let shop = Shop::new();
    let (context, sizes) = (shop.0.context("shop"), shop.sizes());
    let mut typed = sizes.typed();
    typed[0][0] = "1".into();
    let old = served_by(acme_with_jobs(), "pods");
    let asks = shop.0.ways.asks_to_resize(context, &old, &pod(), sizes.clone(), typed.clone());
    assert_eq!(block_on(asks).unwrap_err(), NOT_RESIZED);
    shop.reviews(false);
    let why = shop.asks_by(sizes.clone(), "1").unwrap_err();
    assert!(why.contains("you may not patch pods/resize in shop"), "{why}");

    let shop = Shop::new();
    let set = |of: ContextSettings| contexts_set(ALL, &[("shop".to_owned(), of)].into());
    let asked = shop.asks();
    let locked = set(ContextSettings { writable: Some(false), ..Default::default() });
    shop.0.ways.tell(&locked);
    assert_eq!(shop.change(asked), Outcome::Not(CHANGED_CONTEXT.into()));
    let served = served_by(acme_with_jobs().that_resizes(), "pods");
    let locked = locked.get("shop").unwrap();
    let asks = shop.0.ways.asks_to_resize(locked, &served, &pod(), sizes, typed);
    assert_eq!(block_on(asks).unwrap_err(), READ_ONLY);
    assert!(shop.patches().is_empty());
}

#[test]
fn an_answer_that_is_lost_is_looked_for_and_nothing_sent_again() {
    for (cpu, says) in [("100m", "So far it is as it was."), ("250m", "has the new values now.")] {
        let shop = Shop::new();
        shop.0.fake.takes("PATCH", RESIZED, |_| None);
        let changing = shop.0.ways.change(vec![shop.asks().person_said_yes()]);
        let changing = block_on(changing).unwrap();
        shop.has("u-1", "10", cpu);
        let became = block_on(changing.goes(|_| true)).remove(0).1;
        let Outcome::Unknown(why) = became else { panic!("nobody knows") };
        assert!(why.contains("was resized") && why.contains(says), "{why}");
        assert_eq!(shop.patches().len(), 1);
    }
}
