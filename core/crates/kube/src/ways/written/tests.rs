//! A file against a made-up cluster, by ways that are made up too.

use futures::executor::block_on;
use overterm_kube_fake::api::{acme_with_jobs, resource};
use overterm_kube_fake::{Asked as Request, Reply};
use serde_json::json;

use super::*;
use crate::change::{Outcome, REVIEWS, summed};
use crate::settings::{Class, ContextSettings};
use crate::ways::changes::tests::served;
use crate::ways::tests::{ALL, World, contexts_set};

const CART: &str = "/apis/apps/v1/namespaces/shop/deployments/cart";
const DESK: &str = "/apis/apps/v1/namespaces/shop/deployments/desk";
const TILL: &str = "/api/v1/namespaces/till";

/// One that is there with 3 replicas, one that isn't, and one whose values aren't read.
const FILE: &str = "\
apiVersion: apps/v1
kind: Deployment
metadata: {name: cart, namespace: shop}
spec: {replicas: 5}
---
apiVersion: apps/v1
kind: Deployment
metadata: {name: desk}
spec: {replicas: 1}
---
apiVersion: v1
kind: ConfigMap
metadata: {name: words, namespace: shop}
data: {greeting: s3cret-words}
";

fn live(name: &str, uid: &str, replicas: u32) -> Value {
    json!({
        "apiVersion": "apps/v1", "kind": "Deployment",
        "metadata": {
            "name": name, "namespace": "shop", "uid": uid, "resourceVersion": "41",
        },
        "spec": { "replicas": replicas },
    })
}

struct Shop(World);

impl Shop {
    fn new() -> Self {
        let world = World::new();
        let mut api = acme_with_jobs();
        api.group("").versions[0].resources.push(resource("configmaps", "ConfigMap", &["cm"]));
        world.fake.serves(api);
        let fake = &world.fake;
        fake.takes("POST", REVIEWS, |_| {
            Some(Reply::json(201, "{\"status\": {\"allowed\": true}}"))
        });
        fake.says(CART, Some(Reply::json(200, live("cart", "u-1", 3).to_string())));
        for (path, name) in [(CART, "cart"), (DESK, "desk")] {
            let (uid, many) = if name == "cart" { ("u-1", 5) } else { ("u-2", 1) };
            let then = live(name, uid, many).to_string();
            fake.takes("PATCH", path, move |_| Some(Reply::json(200, then.clone())));
        }
        Self(world)
    }

    fn tries(&self, text: &str) -> Result<Vec<Trial>, String> {
        self.tries_in("shop", text)
    }

    fn tries_in(&self, context: &str, text: &str) -> Result<Vec<Trial>, String> {
        let context = self.0.context(context);
        block_on(self.0.ways.tries_all(context, "shop", text.into()))
    }

    fn patches(&self) -> Vec<Request> {
        self.0.fake.requests().into_iter().filter(|it| it.method == "PATCH").collect()
    }

    fn applies(&self, trials: Vec<Trial>) -> Result<Vec<(Place, Outcome)>, String> {
        let asked = trials.into_iter().filter_map(|it| match it.fate {
            Fate::Tried(it) => Some(it.asked.person_said_yes()),
            _ => None,
        });
        block_on(async { Ok(self.0.ways.change(asked.collect()).await?.goes(|_| true).await) })
    }
}

fn failed(trial: &Trial) -> &str {
    match &trial.fate {
        Fate::Failed(why) => why,
        _ => panic!("it didn't fail"),
    }
}

#[test]
fn a_file_is_tried_as_a_whole_and_applied_after_one_yes() {
    let shop = Shop::new();
    let trials = shop.tries(FILE).unwrap();
    let names: Vec<_> = trials.iter().map(|it| (&*it.object, it.changes())).collect();
    let expected = [
        ("deployment shop/cart", true),
        ("deployment shop/desk", true),
        ("configmap shop/words", false),
    ];
    assert_eq!(names, expected);
    let Fate::Tried(cart) = &trials[0].fate else { panic!("{:?}", trials[0]) };
    let lines: Vec<_> = cart.lines.iter().map(|it| it.text.trim()).collect();
    assert!(lines.contains(&"replicas: 3") && lines.contains(&"replicas: 5"), "{lines:?}");
    // Of one that isn't there all is new, and nobody asks who else sets it.
    let Fate::Tried(desk) = &trials[1].fate else { panic!("{:?}", trials[1]) };
    assert!(desk.asked.is_new() && !cart.asked.is_new() && desk.asked.tells().is_empty());
    // What holds values is neither read nor sent.
    let Fate::Left(why) = &trials[2].fate else { panic!("{:?}", trials[2]) };
    assert_eq!(why, crate::change::HOLDS_VALUES);
    let asked = shop.0.fake.requests();
    assert!(asked.iter().all(|it| !it.path.contains("configmaps")));
    assert!(asked.iter().all(|it| !String::from_utf8_lossy(&it.body).contains("s3cret")));
    assert!(!format!("{trials:?}").contains("s3cret"));
    let dry = shop.patches();
    assert!(dry.len() == 2 && dry.iter().all(|it| it.path.contains("dryRun=All")));

    let became = shop.applies(trials).unwrap();
    let said = summed(Act::Apply, &became, "shop");
    assert_eq!(said, ("Applied 2 deployments in shop.".into(), Vec::new()));
    let done: Vec<_> = became.iter().map(|it| it.1.clone()).collect();
    let is = |it: &str| Outcome::Done(it.into());
    assert_eq!(
        done,
        [is("Applied deployment shop/cart to shop."), is("Made deployment shop/desk in shop.")]
    );
    let sent = shop.patches();
    assert_eq!(sent.len(), 4);
    for at in [0, 1] {
        assert_eq!(sent[at].body, sent[at + 2].body, "what was tried and nothing else");
        assert!(!sent[at + 2].path.contains("dryRun") && !sent[at + 2].path.contains("force"));
    }
    let body: Value = serde_json::from_slice(&sent[2].body).unwrap();
    assert_eq!(
        (&body["metadata"]["uid"], &body["metadata"]["resourceVersion"]),
        (&"u-1".into(), &"41".into())
    );
}

#[test]
fn what_the_file_makes_first_is_waited_for() {
    let shop = Shop::new();
    let text = "\
apiVersion: v1
kind: Namespace
metadata: {name: till}
---
apiVersion: apps/v1
kind: Deployment
metadata: {name: web, namespace: till}
---
apiVersion: apiextensions.k8s.io/v1
kind: CustomResourceDefinition
metadata: {name: ovens.acme.io}
spec: {group: acme.io, names: {kind: Oven}}
---
apiVersion: acme.io/v1
kind: Oven
metadata: {name: big, namespace: till}
";
    let made = json!({"apiVersion": "v1", "kind": "Namespace",
        "metadata": {"name": "till", "uid": "u-9"}});
    shop.0.fake.takes("PATCH", TILL, move |_| Some(Reply::json(200, made.to_string())));
    let oven = json!({"metadata": {"name": "ovens.acme.io", "uid": "u-8"}}).to_string();
    let definition = "/apis/apiextensions.k8s.io/v1/customresourcedefinitions/ovens.acme.io";
    shop.0.fake.takes("PATCH", definition, move |_| Some(Reply::json(200, oven.clone())));
    let web = "/apis/apps/v1/namespaces/till/deployments/web";
    let none = "{\"kind\": \"Status\", \"message\": \"namespaces \\\"till\\\" not found\"}";
    shop.0.fake.takes("PATCH", web, move |_| Some(Reply::json(404, none)));
    let trials = shop.tries(text).unwrap();
    assert!(trials[0].changes(), "{:?}", trials[0]);
    let Fate::Waits(why) = &trials[1].fate else { panic!("{:?}", trials[1]) };
    assert!(why.starts_with("Its namespace till is made by this file"), "{why}");
    assert!(trials[2].changes(), "{:?}", trials[2]);
    assert!(matches!(&trials[3].fate, Fate::Waits(why) if why.starts_with("Oven is defined")));
    // Where nothing makes them, both are faults.
    let oven = text.split("---").nth(3).unwrap();
    assert!(failed(&shop.tries(oven).unwrap()[0]).ends_with("serves no Oven at acme.io/v1."));
    let alone = text.split("---").nth(1).unwrap();
    let trials = shop.tries(alone).unwrap();
    assert_eq!(
        failed(&trials[0]),
        "deployment till/web can't be made in shop: namespaces \"till\" not found"
    );
}

#[test]
fn one_that_somebody_made_meanwhile_ends_it() {
    let shop = Shop::new();
    let trials = shop.tries(FILE).unwrap();
    shop.0.fake.says(DESK, Some(Reply::json(200, live("desk", "u-7", 9).to_string())));
    let why = shop.applies(trials).unwrap_err();
    assert!(why.starts_with("deployment shop/desk was made meanwhile"), "{why}");
    assert_eq!(shop.patches().len(), 2, "only the trials");
}

#[test]
fn a_new_one_is_made_where_none_of_its_name_is() {
    let shop = Shop::new();
    let served = served("deployments");
    let tries = |context: &str, text: &str| {
        let context = shop.0.context(context);
        block_on(shop.0.ways.tries_new(context, &served, "shop", text.into()))
    };
    let why = |text: &str| match tries("shop", text) {
        Err(Untried::Why(why)) => why,
        other => panic!("{other:?}"),
    };
    let of = |name: &str| {
        format!("# new\napiVersion: apps/v1\nkind: Deployment\nmetadata: {{name: {name}}}\n")
    };
    // One that is there isn't even tried.
    let there = "deployment shop/cart is there already, and isn't touched";
    assert!(why(&of("cart")).starts_with(there));
    let two = format!("{}---\n{}", of("desk"), of("till"));
    assert_eq!(why(&two), "The text has to be one Deployment, and no more than one.");
    let secret = "apiVersion: v1\nkind: Secret\nmetadata: {name: desk}\n";
    assert_eq!(why(secret), "The text is a Secret: only a Deployment is made here.");
    assert!(shop.patches().is_empty());

    let tried = tries("shop", &of("desk")).unwrap();
    assert!(tried.asked.is_new() && !tried.lines.is_empty());
    assert_eq!(shop.patches().len(), 1);
    assert!(shop.patches()[0].path.contains("dryRun=All"));
    // One of its name came between the question and the yes: nothing is sent.
    shop.0.fake.says(DESK, Some(Reply::json(200, live("desk", "u-7", 9).to_string())));
    let changes = shop.0.ways.change(vec![tried.asked.clone().person_said_yes()]);
    let Err(why) = block_on(changes) else { panic!("it is there") };
    assert!(why.starts_with("deployment shop/desk was made meanwhile"), "{why}");
    assert_eq!(shop.patches().len(), 1);

    shop.0.fake.says(DESK, Some(Reply::json(404, "{}")));
    let changes = shop.0.ways.change(vec![tried.asked.person_said_yes()]);
    let became = block_on(block_on(changes).unwrap().goes(|_| true));
    assert_eq!(became[0].1, Outcome::Done("Made deployment shop/desk in shop.".into()));
    let sent = shop.patches();
    assert_eq!((sent.len(), &*sent[1].path), (2, &*format!("{DESK}?fieldManager=overterm")));
}

#[test]
fn nothing_new_is_made_where_nothing_may_change() {
    let shop = Shop::new();
    let set = ContextSettings { writable: Some(false), ..Default::default() };
    let contexts = contexts_set(ALL, &[("shop".to_owned(), set)].into());
    shop.0.ways.tell(&contexts);
    let (locked, served) = (contexts.get("shop").unwrap(), served("deployments"));
    let tries = shop.0.ways.tries_new(locked, &served, "shop", FILE.into());
    assert_eq!(block_on(tries).unwrap_err(), Untried::Why(READ_ONLY.into()));
    assert!(shop.patches().is_empty());
}

#[test]
fn after_one_that_is_refused_none_is_sent() {
    let shop = Shop::new();
    let trials = shop.tries(FILE).unwrap();
    let no = "{\"kind\": \"Status\", \"message\": \"the object has been modified\"}";
    shop.0.fake.takes("PATCH", CART, move |_| Some(Reply::json(409, no)));
    let (line, others) = summed(Act::Apply, &shop.applies(trials).unwrap(), "shop");
    assert_eq!(line, "Applied 0 of 2 deployments in shop.");
    assert!(others[0].contains("changed meanwhile, and nothing was done"), "{others:?}");
    assert_eq!(others[1], "Not applied: shop/desk. The one before it was refused.");
    assert_eq!(shop.patches().len(), 3);
}

#[test]
fn nothing_is_tried_that_may_not_be() {
    let shop = Shop::new();
    // Who may not make one is told so of that one alone.
    shop.0.fake.takes("POST", REVIEWS, |asked| {
        let is_made = String::from_utf8_lossy(&asked.body).contains("\"create\"");
        Some(Reply::json(201, format!("{{\"status\": {{\"allowed\": {}}}}}", !is_made)))
    });
    let trials = shop.tries(FILE).unwrap();
    assert!(matches!(trials[0].fate, Fate::Tried(_)));
    assert!(failed(&trials[1]).contains("you may not create deployments.apps in shop"));
    assert_eq!(shop.patches().len(), 1);

    assert!(shop.tries("kind: [").unwrap_err().contains("YAML"));
    let asked = shop.0.fake.requests().len();
    let read_only = ContextSettings { writable: Some(false), ..Default::default() };
    let contexts = contexts_set(ALL, &[("shop".to_owned(), read_only)].into());
    let context = contexts.get("shop").unwrap();
    let tried = block_on(shop.0.ways.tries_all(context, "shop", FILE.into()));
    assert_eq!(tried.unwrap_err(), READ_ONLY);
    assert_eq!(shop.0.fake.requests().len(), asked);
}

#[test]
fn on_production_nothing_is_taken_over() {
    let shop = Shop::new();
    let conflict = json!({"kind": "Status", "reason": "Conflict", "message": "conflict",
        "details": {"causes": [{"reason": "FieldManagerConflict",
            "message": "conflict with \"helm\" using apps/v1", "field": ".spec.replicas"}]}});
    let then = live("cart", "u-1", 5).to_string();
    shop.0.fake.takes("PATCH", CART, move |asked| {
        let is_forced = asked.path.contains("force=true");
        Some(if is_forced {
            Reply::json(200, then.clone())
        } else {
            Reply::json(409, conflict.to_string())
        })
    });
    let trials = shop.tries(FILE).unwrap();
    let Fate::Tried(cart) = &trials[0].fate else { panic!("{:?}", trials[0]) };
    assert_eq!(cart.asked.change(), Change::Apply { forced: true });
    assert!(cart.asked.tells().join("\n").contains(".spec.replicas (helm)"));

    let production = ContextSettings { class: Some(Class::Production), ..Default::default() };
    let contexts = contexts_set(ALL, &[("shop".to_owned(), production)].into());
    shop.0.ways.tell(&contexts);
    let before = shop.patches().len();
    let context = contexts.get("shop").unwrap();
    let trials = block_on(shop.0.ways.tries_all(context, "shop", FILE.into())).unwrap();
    assert!(failed(&trials[0]).contains("never taken over on production"));
    let Fate::Tried(desk) = &trials[1].fate else { panic!("{:?}", trials[1]) };
    assert!(desk.asked.wants_the_name());
    assert!(shop.patches()[before..].iter().all(|it| !it.path.contains("force")));
}
