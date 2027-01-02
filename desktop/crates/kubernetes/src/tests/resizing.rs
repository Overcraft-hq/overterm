//! A running pod gets another CPU and memory: typed, checked, asked about, sent once.

use overterm_kube_fake::Reply;
use overterm_kube_fake::api::Api;

use super::changing::allows;
use super::detail::speaks;
use super::*;

const RESIZED: &str = "/api/v1/namespaces/shop/pods/cart-7f9/resize";

impl Stage {
    /// On `context`, whose API is `api`, with the pod `shop/cart-7f9` selected.
    fn on_sized(context: &str, api: Api, cx: &mut TestAppContext) -> Self {
        let mut stage = Self::with(options(), cx);
        stage.fake.serves(api);
        speaks(&stage.fake);
        let set = "{\"metadata\": {\"name\": \"cart-7\", \"ownerReferences\": [{\"apiVersion\": \
                   \"apps/v1\", \"kind\": \"Deployment\", \"name\": \"cart\", \"controller\": \
                   true}]}}";
        let path = "/apis/apps/v1/namespaces/shop/replicasets/cart-7";
        stage.fake.says(path, Some(Reply::json(200, set)));
        allows(&stage.fake, true);
        stage.fake.takes("PATCH", RESIZED, |_| Some(Reply::json(200, "{}")));
        stage.toggle();
        stage.until("its contexts are read", |it| it.update(|it, _, _| it.looks.is_some()));
        let context = context.to_owned();
        stage.update(|it, _, cx| {
            it.pick_context(&context, cx);
            it.show_namespaces(Scope::of(["shop"]), cx);
        });
        stage.until("its pods", |it| it.names().first().is_some_and(|it| it == "cart-7f9"));
        stage.keys("down");
        stage
    }

    fn sizes(&mut self) -> Option<(Vec<[String; 4]>, Option<String>)> {
        self.update(|it, _, cx| it.resizes(cx))
    }

    fn opens_sizes(&mut self) {
        self.types("R");
        self.until("the card is there", |it| it.sizes().is_some());
    }
}

#[gpui::test]
fn a_pods_sizes_are_typed_then_asked_about_and_sent_once(cx: &mut TestAppContext) {
    let mut stage = Stage::on_sized("fake-dev", shop().that_resizes(), cx);
    stage.opens_sizes();
    let (typed, why) = stage.sizes().unwrap();
    assert_eq!((typed.len(), why), (2, None));
    assert_eq!(typed[0], ["100m", "", "128Mi", "256Mi"]);
    // What can't be is said before anybody is asked.
    stage.types("1Gi");
    stage.keys("enter");
    let why = stage.sizes().unwrap().1.unwrap();
    assert!(why.starts_with("app's CPU request: CPU is in cores"), "{why}");
    stage.keys("tab shift-tab");
    stage.types("250m");
    assert_eq!(
        stage.sizes().unwrap(),
        (vec![["250m", "", "128Mi", "256Mi"].map(Into::into), Default::default()], None)
    );
    assert!(stage.fake.requests().iter().all(|it| it.method == "GET"));
    stage.keys("enter");
    stage.until("it asks", |it| it.asks().is_some());
    let asks = stage.asks().unwrap();
    assert_eq!(asks.title, "Resize pod shop/cart-7f9 in place?");
    assert_eq!(asks.lines[1], "  app: CPU request 100m → 250m");
    assert!(asks.lines[2].starts_with("No container restarts"), "{:?}", asks.lines);
    assert!(asks.lines[3].starts_with("Deployment cart makes its pods"), "{:?}", asks.lines);
    let patch = "{\"spec\":{\"containers\":[{\"name\":\"app\",\"resources\":{\"requests\":\
                 {\"cpu\":\"250m\"}}}]}}";
    let equals = format!(
        "Equals: kubectl --context fake-dev -n shop patch po cart-7f9 --subresource=resize -p \
         '{patch}'"
    );
    assert_eq!(asks.lines.last().unwrap(), &equals);
    assert!(asks.typed.is_none() && stage.sent().is_empty());
    stage.keys("enter");
    let says = stage.ends();
    assert!(says.starts_with("Resized pod shop/cart-7f9 in place in fake-dev"), "{says}");
    let sent = stage.sent();
    assert_eq!((sent.len(), &*sent[0].path), (1, &*format!("{RESIZED}?fieldManager=overterm")));
}

#[gpui::test]
fn a_resize_on_production_wants_the_name(cx: &mut TestAppContext) {
    let mut stage = Stage::on_sized("fake-prod", shop().that_resizes(), cx);
    stage.opens_sizes();
    stage.types("250m");
    stage.keys("enter");
    stage.until("it asks", |it| it.asks().is_some());
    let asks = stage.asks().unwrap();
    assert_eq!((asks.is_grave, asks.typed.as_deref()), (true, Some("cart-7f9")));
    stage.keys("enter");
    stage.rests();
    assert!(stage.asks().is_some() && stage.sent().is_empty());
    stage.types("cart-7f9");
    stage.keys("enter");
    assert!(stage.ends().starts_with("Resized pod"));
    assert_eq!(stage.sent().len(), 1);
}

#[gpui::test]
fn a_cluster_that_resizes_nothing_in_place_says_so(cx: &mut TestAppContext) {
    let mut stage = Stage::on_sized("fake-dev", shop(), cx);
    stage.types("R");
    let says = stage.says();
    assert!(says.starts_with("This cluster doesn't serve in-place resize"), "{says}");
    assert!(stage.sizes().is_none());
}
