//! What a person changes: asked first, sent once, and said.

use std::sync::mpsc;

use overterm_kube::change::Wish;
use overterm_kube_detail::object::Place;
use overterm_kube_fake::{Asked, Reply};
use overterm_resource_list::Lists;
use overterm_window::Confirmation;

use super::*;

const CART: &str = "/apis/apps/v1/namespaces/shop/deployments/cart";
const REVIEWS: &str = "/apis/authorization.k8s.io/v1/selfsubjectaccessreviews";

pub fn object(uid: &str, more: &str) -> Reply {
    let text = format!(
        "{{\"kind\": \"Deployment\", \"apiVersion\": \"apps/v1\", \"metadata\": {{\"name\": \
         \"cart\", \"namespace\": \"shop\", \"uid\": \"{uid}\", \"generation\": 3{more}}}}}"
    );
    Reply::json(200, text)
}

const SCALED: &str = "/apis/apps/v1/namespaces/shop/deployments/cart/scale";

pub fn has(fake: &Fake, uid: &str, version: &str, replicas: u32) {
    let text = format!(
        "{{\"kind\": \"Scale\", \"metadata\": {{\"name\": \"cart\", \"namespace\": \"shop\", \
         \"uid\": \"{uid}\", \"resourceVersion\": \"{version}\"}}, \
         \"spec\": {{\"replicas\": {replicas}}}}}"
    );
    fake.says(SCALED, Some(Reply::json(200, text)));
}

pub fn allows(fake: &Fake, is_allowed: bool) {
    let body = format!("{{\"status\": {{\"allowed\": {is_allowed}, \"reason\": \"ask acme\"}}}}");
    fake.takes("POST", REVIEWS, move |_| Some(Reply::json(201, body.clone())));
}

impl Stage {
    /// On `context`, with the deployment `shop/cart` selected.
    fn on_cart(context: &str, cx: &mut TestAppContext) -> Self {
        Self::on_cart_with(context, options(), cx)
    }

    fn on_cart_with(context: &str, options: Options, cx: &mut TestAppContext) -> Self {
        let mut stage = Self::with(options, cx);
        stage.fake.serves(overterm_kube_fake::api::acme_with_jobs());
        stage.fake.says(CART, Some(object("u-1", "")));
        allows(&stage.fake, true);
        stage.fake.takes("PATCH", CART, |_| Some(Reply::json(200, "{}")));
        has(&stage.fake, "u-1", "41", 3);
        stage.fake.takes("PATCH", SCALED, |_| Some(Reply::json(200, "{}")));
        stage.fake.takes("DELETE", CART, |_| Some(Reply::json(200, "{}")));
        stage.toggle();
        stage.until("its contexts are read", |it| it.update(|it, _, _| it.looks.is_some()));
        let context = context.to_owned();
        stage.update(|it, _, cx| {
            it.pick_context(&context, cx);
            it.show_namespaces(Scope::of(["shop"]), cx);
            it.show_kind("deployments.apps", cx);
        });
        stage.until("it is there", |it| it.names() == ["cart"]);
        stage.keys("down");
        stage
    }

    pub fn asks(&mut self) -> Option<Confirmation> {
        let window = self.window;
        window.update(&mut self.cx, |it, _, cx| it.confirmation(cx).cloned()).unwrap()
    }

    /// The question that a key leads to.
    pub fn question(&mut self, sign: &str) -> Confirmation {
        self.types(sign);
        self.until("it asks", |it| it.asks().is_some());
        self.asks().unwrap()
    }

    /// Everything that wasn't a GET, but for the reviews.
    pub fn sent(&self) -> Vec<Asked> {
        let all = self.fake.requests();
        all.into_iter().filter(|it| it.method != "GET" && it.method != "POST").collect()
    }

    /// Waits until nothing is under way, and gives what is said of it.
    pub fn ends(&mut self) -> String {
        self.until("it is over", |it| it.update(|it, _, _| it.changing.is_none()));
        self.says()
    }

    /// Time goes on, and nothing comes.
    pub fn rests(&mut self) {
        for _ in 0..20 {
            self.cx.executor().advance_clock(Duration::from_millis(100));
            self.cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

#[gpui::test]
fn a_restart_is_asked_and_sent_once(cx: &mut TestAppContext) {
    let mut stage = Stage::on_cart("fake-dev", cx);
    let asks = stage.question("r");
    assert_eq!(asks.title, "Restart deployment shop/cart's rollout?");
    assert_eq!(asks.scope.unwrap(), "fake-dev · namespace shop");
    assert!(!asks.is_grave && asks.typed.is_none() && asks.note.is_none());
    assert_eq!(asks.button, "Restart");
    let last = asks.lines.last().unwrap();
    assert_eq!(last, "Equals: kubectl --context fake-dev -n shop rollout restart deploy/cart");
    assert!(stage.sent().is_empty(), "nobody has said yes");
    stage.keys("enter");
    assert_eq!(stage.ends(), "Restarted deployment shop/cart's rollout in fake-dev.");
    let sent = stage.sent();
    assert_eq!(sent.len(), 1);
    let whole = format!("{CART}?fieldManager=overterm");
    assert_eq!((stage.asked(REVIEWS), stage.asked(&whole)), (1, 1));
    assert_eq!(sent[0].path, whole);
    assert!(String::from_utf8_lossy(&sent[0].body).contains("\"uid\":\"u-1\""));
    let doors = stage.doors.lock().unwrap();
    assert_eq!(doors.only, [format!("fake-dev POST {REVIEWS}"), format!("fake-dev PATCH {CART}")]);
    assert_eq!(doors.opened, ["fake-dev"]);
}

#[gpui::test]
fn what_a_change_rolls_out_is_followed(cx: &mut TestAppContext) {
    let options = Options { follows_writes: true, ..options() };
    let mut stage = Stage::on_cart_with("fake-dev", options, cx);
    stage.question("r");
    stage.keys("enter");
    let says = stage.ends();
    assert!(says.contains("in fake-dev. Its rollout is followed"), "{says}");
    assert!(stage.clusters.read_with(&stage.cx, |it, _| it.is_following()));
}

#[gpui::test]
fn who_declines_changes_nothing(cx: &mut TestAppContext) {
    let mut stage = Stage::on_cart("fake-dev", cx);
    stage.question("r");
    stage.keys("escape");
    assert_eq!((stage.asks(), stage.says()), (None, "Nothing was changed.".to_owned()));
    stage.rests();
    assert!(stage.sent().is_empty());
    assert_eq!(stage.doors.lock().unwrap().only.len(), 1, "the review's");
}

#[gpui::test]
fn who_may_not_is_told_so(cx: &mut TestAppContext) {
    let mut stage = Stage::on_cart("fake-dev", cx);
    allows(&stage.fake, false);
    stage.types("r");
    let no =
        "The cluster's access review says you may not patch deployments.apps in shop: ask acme";
    assert_eq!(stage.ends(), no);
    assert_eq!(stage.asks(), None);
    // The verb is greyed from then on, with that as the reason.
    let why = stage.update(|it, _, cx| {
        let id = it.listing.chosen.iter().next().unwrap().clone();
        let place = it.place_of_row(&id).unwrap();
        it.why_not(overterm_kube::change::Act::Restart, &[place], cx)
    });
    assert_eq!(why.as_deref(), Some(no));

    // A server that thinks otherwise than its review.
    stage.cx.executor().advance_clock(Duration::from_secs(61));
    allows(&stage.fake, true);
    let refusal = "{\"kind\": \"Status\", \"message\": \"no such role\"}";
    stage.fake.takes("PATCH", CART, move |_| Some(Reply::json(403, refusal)));
    stage.question("r");
    stage.keys("enter");
    let says = "fake-dev refused it — you may not restart deployment shop/cart: no such role";
    assert_eq!((stage.ends(), stage.sent().len()), (says.to_owned(), 1));
}

#[gpui::test]
fn a_review_that_fails_is_said_in_the_question(cx: &mut TestAppContext) {
    let mut stage = Stage::on_cart("fake-dev", cx);
    stage.fake.takes("POST", REVIEWS, |_| None);
    let asks = stage.question("r");
    let is_said = |it: &gpui::SharedString| it.contains("couldn't be reviewed");
    assert!(asks.lines.iter().any(is_said), "{:?}", asks.lines);
}

#[gpui::test]
fn one_that_was_replaced_meanwhile_is_left_alone(cx: &mut TestAppContext) {
    let mut stage = Stage::on_cart("fake-dev", cx);
    stage.question("r");
    // As the server does: a uid can't be changed.
    stage.fake.takes("PATCH", CART, |asked| {
        let is_it = String::from_utf8_lossy(&asked.body).contains("u-2");
        let no = "{\"kind\": \"Status\", \"message\": \"metadata.uid: Invalid value\"}";
        Some(if is_it { object("u-2", "") } else { Reply::json(422, no) })
    });
    stage.keys("enter");
    let says = stage.ends();
    assert!(says.contains("was replaced meanwhile") && says.contains("look again"), "{says}");
    assert_eq!(stage.sent().len(), 1);
}

#[gpui::test]
fn a_context_that_is_read_only_is_asked_nothing(cx: &mut TestAppContext) {
    let mut set = options();
    let read_only = ContextSettings { writable: Some(false), ..Default::default() };
    set.contexts.insert("fake-dev".into(), read_only);
    let mut stage = Stage::on_cart_with("fake-dev", set, cx);
    stage.types("r");
    stage.rests();
    assert_eq!(stage.says(), overterm_kube::change::READ_ONLY);
    assert_eq!(stage.asks(), None);
    assert!(stage.fake.requests().iter().all(|it| it.method == "GET"));
    assert!(stage.doors.lock().unwrap().only.is_empty());
}

#[gpui::test]
fn a_context_that_changed_while_the_question_stood_gets_nothing(cx: &mut TestAppContext) {
    let mut stage = Stage::on_cart("fake-dev", cx);
    let file = stage.clusters.read_with(&stage.cx, |it, _| {
        it.platform().folders().path(Folder::Home).join(".kube").join("config")
    });
    let elsewhere =
        CONFIG.replacen("cluster: shop, user: nobody", "cluster: other, user: nobody", 1);
    let gone = CONFIG.replacen("name: fake-dev", "name: gone", 1);
    for (text, says) in [
        (elsewhere, "The context changed while it was asked"),
        (gone, "The context is gone: nothing was changed."),
    ] {
        std::fs::write(&file, CONFIG).unwrap();
        stage.until("it is as it was", |it| {
            it.update(|it, _, _| {
                it.looks
                    .as_ref()
                    .is_some_and(|it| it.context.name == "fake-dev" && it.context.cluster == "shop")
                    && it.view.len() == 1
            })
        });
        stage.keys("down");
        stage.question("r");
        // Nobody has looked at the file since: it is read before anything is sent.
        std::fs::write(&file, text).unwrap();
        stage.keys("enter");
        let said = stage.ends();
        assert!(said.starts_with(says), "{said}");
        // The page has stopped, and says why; this is said over it.
        let window = stage.window;
        let corner = window.read_with(&stage.cx, |it, _| it.corner_words()).unwrap();
        assert_eq!(corner.unwrap(), said);
        assert!(stage.sent().is_empty());
    }
}

/// The page goes on by itself when all is as it was; a question doesn't.
#[gpui::test]
fn a_context_that_was_away_for_a_moment_ends_the_question(cx: &mut TestAppContext) {
    let mut stage = Stage::on_cart("fake-dev", cx);
    let file = stage.clusters.read_with(&stage.cx, |it, _| {
        it.platform().folders().path(Folder::Home).join(".kube").join("config")
    });
    stage.question("r");
    std::fs::write(&file, CONFIG.replacen("name: fake-dev", "name: gone", 1)).unwrap();
    stage.until("it stops", |it| it.update(|it, _, _| it.looks.is_none()));
    std::fs::write(&file, CONFIG).unwrap();
    stage.until("it goes on", |it| it.update(|it, _, _| it.looks.is_some()));
    stage.keys("enter");
    assert_eq!(stage.ends(), overterm_kube::change::CHANGED_CONTEXT);
    stage.rests();
    assert!(stage.sent().is_empty());
}

#[gpui::test]
fn an_answer_that_is_lost_is_said_to_be(cx: &mut TestAppContext) {
    let mut stage = Stage::on_cart("fake-dev", cx);
    stage.question("r");
    stage.fake.takes("PATCH", CART, |_| None);
    stage.keys("enter");
    let says = stage.ends();
    assert!(
        says.starts_with("It isn't known whether deployment shop/cart was restarted"),
        "{says}"
    );
    assert!(says.contains("So far it is as it was. It isn't sent again."), "{says}");
    stage.rests();
    assert_eq!(stage.sent().len(), 1);
}

#[gpui::test]
fn a_page_that_is_closed_sends_nothing_more(cx: &mut TestAppContext) {
    // While it is checked: nobody is asked over another thing.
    let mut stage = Stage::on_cart("fake-dev", cx);
    stage.fake.holds(true);
    stage.types("r");
    stage.toggle();
    stage.fake.holds(false);
    stage.ends();
    assert_eq!(stage.asks(), None);
    stage.toggle();

    // The window goes while the question stands.
    stage.until("it is there again", |it| it.names() == ["cart"]);
    stage.question("r");
    let window = stage.window;
    window.update(&mut stage.cx, |_, window, _| window.remove_window()).unwrap();
    for _ in 0..20 {
        stage.cx.executor().advance_clock(Duration::from_millis(100));
        stage.cx.run_until_parked();
    }
    assert!(stage.sent().is_empty());
}

#[gpui::test]
fn what_was_sent_goes_on_without_the_page(cx: &mut TestAppContext) {
    let mut stage = Stage::on_cart("fake-dev", cx);
    let (goes_on, waits) = mpsc::channel::<()>();
    let (tells, told) = mpsc::channel::<()>();
    let waits = Mutex::new((waits, tells));
    stage.fake.takes("PATCH", CART, move |_| {
        let waits = waits.lock().unwrap();
        let _ = waits.0.recv();
        let _ = waits.1.send(());
        Some(Reply::json(200, "{}"))
    });
    stage.question("r");
    stage.keys("enter");
    stage.until("it is sent", |it| it.sent().len() == 1);
    // Another key meanwhile begins nothing.
    stage.types("r");
    assert_eq!(stage.says(), "One change at a time: the one before isn't over.");
    // The page goes from the screen: what became of it is said over the window.
    stage.toggle();
    goes_on.send(()).unwrap();
    told.recv_timeout(Duration::from_secs(20)).unwrap();
    assert_eq!(stage.ends(), "Restarted deployment shop/cart's rollout in fake-dev.");
    assert_eq!(stage.sent().len(), 1);
}

#[gpui::test]
fn production_is_said_in_red_and_so_is_a_mark_that_is_none(cx: &mut TestAppContext) {
    let mut set = options();
    let unclear = ContextSettings { is_class_unclear: true, ..Default::default() };
    set.contexts.insert("fake-dev".into(), unclear);
    let mut stage = Stage::on_cart_with("fake-dev", set, cx);
    let asks = stage.question("r");
    assert!(asks.is_grave && asks.typed.is_none());
    assert_eq!(asks.scope.unwrap(), "PRODUCTION · fake-dev · namespace shop");
    assert!(asks.note.unwrap().contains("taken for production"));
    stage.keys("escape");

    let mut stage = Stage::on_cart("fake-prod", cx);
    let managed = ", \"annotations\": {\"argocd.argoproj.io/tracking-id\": \
                   \"shop:apps/Deployment:shop/cart\"}";
    stage.fake.says(CART, Some(object("u-1", managed)));
    let asks = stage.question("r");
    assert!(asks.is_grave && asks.typed.is_none() && asks.note.is_none());
    assert_eq!(asks.scope.unwrap(), "PRODUCTION · fake-prod · namespace shop");
    assert!(asks.lines[1].starts_with("Argo CD deploys it and may undo this"), "{:?}", asks.lines);
}

#[gpui::test]
fn it_is_done_to_one_object_that_has_it(cx: &mut TestAppContext) {
    let mut stage = Stage::on_cart("fake-dev", cx);
    stage.fake.list(DEPLOYMENTS, |it| it.put("shop", "till", "Running"));
    stage.until("another", |it| it.names().len() == 2);
    stage.keys("shift-down");
    stage.types("p");
    assert_eq!(stage.says(), "Several are selected: pause is for one at a time.");
    stage.update(|it, _, cx| it.show_kind("pods", cx));
    stage.until("its pods", |it| it.names().len() == 2);
    stage.types("r");
    assert_eq!(stage.says(), "Nothing is selected.");
    stage.keys("down");
    stage.types("r");
    assert_eq!(stage.says(), "A Pod has no restart.");
    assert!(stage.doors.lock().unwrap().only.is_empty());
}

#[gpui::test]
fn the_details_button_asks_too(cx: &mut TestAppContext) {
    let mut stage = Stage::on_cart("fake-dev", cx);
    stage.keys("enter");
    stage.until("it is open", |it| it.update(|it, _, _| it.opened_detail().is_some()));
    stage.press("verb Restart…");
    stage.until("it asks", |it| it.asks().is_some());
    stage.keys("escape");
}

#[gpui::test]
fn one_more_and_one_fewer_are_asked_about(cx: &mut TestAppContext) {
    let mut stage = Stage::on_cart("fake-prod", cx);
    let asks = stage.question("+");
    assert_eq!(asks.title, "Scale deployment shop/cart from 3 to 4 replicas?");
    assert!(asks.is_grave && asks.typed.is_none() && !asks.is_destructive);
    let last = asks.lines.last().unwrap();
    assert_eq!(last, "Equals: kubectl --context fake-prod -n shop scale deploy/cart --replicas=4");
    stage.keys("escape");
    assert!(stage.sent().is_empty(), "declined");
    let asks = stage.question("-");
    assert_eq!(asks.title, "Scale deployment shop/cart from 3 to 2 replicas?");
    stage.keys("enter");
    assert_eq!(stage.ends(), "Scaled deployment shop/cart from 3 to 2 in fake-prod.");
    let sent = stage.sent();
    assert_eq!((sent.len(), &*sent[0].path), (1, &*format!("{SCALED}?fieldManager=overterm")));
}

#[gpui::test]
fn a_number_is_typed_over_the_one_it_has(cx: &mut TestAppContext) {
    let mut stage = Stage::on_cart("fake-dev", cx);
    let opens = |stage: &mut Stage| {
        stage.types("=");
        stage.until("the sheet is there", |it| {
            it.update(|it, _, _| matches!(&it.over, Some(Over::Scale { has: 3, .. })))
        });
    };
    let sets = |stage: &mut Stage, text: &str| {
        stage.update(|it, _, cx| {
            let Some(Over::Scale { field, .. }) = &it.over else { panic!("no sheet") };
            assert!(!field.read(cx).text().is_empty());
            field.clone().update(cx, |it, cx| it.set_text(text, cx));
        });
        stage.keys("enter");
    };
    opens(&mut stage);
    for none in ["", "-1", "+2", "three", "10001", "1.5", "99999999999999"] {
        sets(&mut stage, "7");
        // It went on to the question: back to the sheet for the next.
        stage.until("it asks", |it| it.asks().is_some());
        stage.keys("escape");
        opens(&mut stage);
        sets(&mut stage, none);
        let why = stage.update(|it, _, _| match &it.over {
            Some(Over::Scale { why, .. }) => why.clone(),
            _ => panic!("{none:?} was taken"),
        });
        assert_eq!(why.as_deref(), Some(overterm_kube::change::NO_NUMBER), "{none:?}");
        stage.keys("escape");
        opens(&mut stage);
    }
    sets(&mut stage, "3");
    assert_eq!(stage.ends(), "deployment shop/cart has 3 replicas already.");
    // What is typed takes the place of what was there.
    opens(&mut stage);
    stage.types("5");
    stage.keys("enter");
    stage.until("it asks", |it| it.asks().is_some());
    let title = stage.asks().unwrap().title;
    assert_eq!(title, "Scale deployment shop/cart from 3 to 5 replicas?");
    stage.keys("escape");
    assert!(stage.sent().is_empty());
}

#[gpui::test]
fn to_none_on_production_wants_the_name(cx: &mut TestAppContext) {
    let mut stage = Stage::on_cart("fake-prod", cx);
    has(&stage.fake, "u-1", "41", 1);
    let asks = stage.question("-");
    assert_eq!(asks.title, "Scale deployment shop/cart from 1 to 0 replicas?");
    assert_eq!(asks.lines[0], "Every one of its pods stops.");
    assert!(asks.is_destructive);
    assert_eq!(asks.typed.unwrap(), "cart");
    // Not by Return alone, nor by another name.
    stage.keys("enter");
    stage.types("car");
    stage.keys("enter");
    stage.rests();
    assert!(stage.asks().is_some() && stage.sent().is_empty());
    stage.types("t");
    stage.keys("enter");
    assert_eq!(stage.ends(), "Scaled deployment shop/cart from 1 to 0 in fake-prod.");
    assert_eq!(stage.sent().len(), 1);

    // Elsewhere it is asked, and a press says yes.
    let mut stage = Stage::on_cart("fake-dev", cx);
    has(&stage.fake, "u-1", "41", 1);
    let asks = stage.question("-");
    assert!(asks.typed.is_none() && asks.is_destructive);
}

#[gpui::test]
fn a_scale_that_isnt_what_was_asked_isnt_done(cx: &mut TestAppContext) {
    let mut stage = Stage::on_cart("fake-dev", cx);
    // Another object of that name, and another number.
    for (uid, many, says) in
        [("u-2", 3, "was replaced meanwhile"), ("u-1", 5, "has 5 replicas by now")]
    {
        has(&stage.fake, "u-1", "41", 3);
        stage.question("+");
        has(&stage.fake, uid, "50", many);
        stage.keys("enter");
        let said = stage.ends();
        assert!(said.contains(says), "{said}");
    }
    assert!(stage.sent().is_empty());
    // The answer is lost.
    has(&stage.fake, "u-1", "41", 3);
    stage.fake.takes("PATCH", SCALED, |_| None);
    stage.question("+");
    stage.keys("enter");
    let said = stage.ends();
    assert!(
        said.contains("It isn't known whether") && said.contains("have 3 replicas now"),
        "{said}"
    );
    // The context isn't what it was.
    stage.question("+");
    let mut set = options();
    let read_only = ContextSettings { writable: Some(false), ..Default::default() };
    set.contexts.insert("fake-dev".into(), read_only);
    stage.clusters.update(&mut stage.cx, |it, cx| it.set(set, cx));
    stage.keys("enter");
    let said = stage.ends();
    assert!(said.starts_with("The context changed while it was asked"), "{said}");
    // And read-only, it isn't asked.
    for sign in ["+", "-", "="] {
        stage.types(sign);
        assert_eq!(stage.says(), overterm_kube::change::READ_ONLY);
    }
    // Nor of who may not.
    stage.clusters.update(&mut stage.cx, |it, cx| it.set(options(), cx));
    stage.cx.run_until_parked();
    stage.cx.executor().advance_clock(Duration::from_secs(61));
    allows(&stage.fake, false);
    stage.types("+");
    let no = "The cluster's access review says you may not patch deployments.apps/scale in shop: \
              ask acme";
    assert_eq!((stage.ends(), stage.asks(), stage.sent().len()), (no.to_owned(), None, 1));
}

#[gpui::test]
fn a_scale_of_a_page_that_is_gone_isnt_sent(cx: &mut TestAppContext) {
    let mut stage = Stage::on_cart("fake-dev", cx);
    stage.question("+");
    let window = stage.window;
    window.update(&mut stage.cx, |_, window, _| window.remove_window()).unwrap();
    for _ in 0..20 {
        stage.cx.executor().advance_clock(Duration::from_millis(100));
        stage.cx.run_until_parked();
    }
    assert!(stage.sent().is_empty());
}

#[gpui::test]
fn a_delete_wants_the_name_on_production(cx: &mut TestAppContext) {
    let mut stage = Stage::on_cart("fake-prod", cx);
    stage.keys("backspace");
    stage.until("it asks", |it| it.asks().is_some());
    let asks = stage.asks().unwrap();
    assert_eq!(asks.title, "Delete deployment shop/cart?");
    assert!(asks.is_grave && asks.is_destructive);
    assert_eq!(asks.typed.unwrap(), "cart");
    let last = asks.lines.last().unwrap();
    assert_eq!(last, "Equals: kubectl --context fake-prod -n shop delete deploy cart");
    stage.keys("enter");
    stage.rests();
    assert!(stage.asks().is_some() && stage.sent().is_empty());
    stage.types("cart");
    stage.keys("enter");
    assert_eq!(stage.ends(), "Deleted deployment shop/cart in fake-prod.");
    let sent = stage.sent();
    assert_eq!((sent.len(), &*sent[0].method, &*sent[0].path), (1, "DELETE", CART));
}

/// Return says no: only a press says yes to what is gone for good.
#[gpui::test]
fn a_delete_elsewhere_is_a_question(cx: &mut TestAppContext) {
    let mut stage = Stage::on_cart("fake-dev", cx);
    stage.keys("backspace");
    stage.until("it asks", |it| it.asks().is_some());
    let asks = stage.asks().unwrap();
    assert!(!asks.is_grave && asks.is_destructive && asks.typed.is_none());
    stage.keys("enter");
    assert_eq!((stage.asks(), stage.says()), (None, "Nothing was changed.".to_owned()));
    stage.rests();
    assert!(stage.sent().is_empty());
}

#[gpui::test]
fn a_delete_that_cant_be_is_said_and_never_sent_twice(cx: &mut TestAppContext) {
    let mut stage = Stage::on_cart("fake-prod", cx);
    let deletes = |stage: &mut Stage| {
        stage.keys("backspace");
        stage.until("it asks", |it| it.asks().is_some());
        stage.types("cart");
        stage.keys("enter");
        stage.ends()
    };
    let no = "{\"kind\": \"Status\", \"message\": \"Precondition failed: UID in precondition: u-1, \
              UID in object meta: u-2\"}";
    stage.fake.takes("DELETE", CART, move |_| Some(Reply::json(409, no)));
    let says = deletes(&mut stage);
    assert!(
        says.contains("was replaced meanwhile") && says.contains("nothing was deleted"),
        "{says}"
    );
    let no = "{\"kind\": \"Status\", \"message\": \"no such role\"}";
    stage.fake.takes("DELETE", CART, move |_| Some(Reply::json(403, no)));
    assert!(deletes(&mut stage).starts_with("fake-prod refused it — you may not delete"));
    stage.fake.takes("DELETE", CART, |_| None);
    let says = deletes(&mut stage);
    assert!(says.starts_with("It isn't known whether deployment shop/cart was deleted"), "{says}");
    stage.rests();
    assert_eq!(stage.sent().len(), 3);

    // The context isn't what it was, and then it may not be changed at all.
    stage.keys("backspace");
    stage.until("it asks", |it| it.asks().is_some());
    let mut set = options();
    set.contexts.get_mut("fake-prod").unwrap().writable = Some(false);
    stage.clusters.update(&mut stage.cx, |it, cx| it.set(set, cx));
    stage.types("cart");
    stage.keys("enter");
    let says = stage.ends();
    assert!(says.starts_with("The context changed while it was asked"), "{says}");
    stage.keys("backspace");
    assert_eq!(stage.says(), overterm_kube::change::READ_ONLY);

    // The review's no.
    stage.clusters.update(&mut stage.cx, |it, cx| it.set(options(), cx));
    stage.cx.run_until_parked();
    stage.cx.executor().advance_clock(Duration::from_secs(61));
    allows(&stage.fake, false);
    stage.keys("backspace");
    let no =
        "The cluster's access review says you may not delete deployments.apps in shop: ask acme";
    assert_eq!((stage.ends(), stage.asks()), (no.to_owned(), None));

    // The page goes while it is asked.
    stage.cx.executor().advance_clock(Duration::from_secs(61));
    allows(&stage.fake, true);
    stage.keys("backspace");
    stage.until("it asks", |it| it.asks().is_some());
    let window = stage.window;
    window.update(&mut stage.cx, |_, window, _| window.remove_window()).unwrap();
    for _ in 0..20 {
        stage.cx.executor().advance_clock(Duration::from_millis(100));
        stage.cx.run_until_parked();
    }
    assert_eq!(stage.sent().len(), 3);
}

#[gpui::test]
fn what_takes_others_with_it_isnt_deleted_yet(cx: &mut TestAppContext) {
    let mut stage = Stage::shown(cx);
    stage.update(|it, _, cx| it.show_kind("namespaces", cx));
    stage.until("they are listed", |it| it.names().len() == 3);
    stage.keys("down");
    stage.keys("backspace");
    assert_eq!(stage.says(), overterm_kube::change::NOT_COUNTED);
    assert!(stage.doors.lock().unwrap().only.is_empty());
}

fn pod(namespace: &str, name: &str) -> String {
    format!("/api/v1/namespaces/{namespace}/pods/{name}")
}

/// What `kind` says of one that has a uid of its own.
pub fn is_there(fake: &Fake, path: &str, namespace: &str, name: &str, more: &str) {
    let text = format!(
        "{{\"metadata\": {{\"name\": \"{name}\", \"namespace\": \"{namespace}\", \
         \"uid\": \"u-{name}\"{more}}}}}"
    );
    fake.says(path, Some(Reply::json(200, text)));
    fake.takes("DELETE", path, |_| Some(Reply::json(200, "{}")));
}

impl Stage {
    /// On `context`, with every pod there is selected: `many` of `shop`, and one of
    /// `payments`.
    pub fn on_pods(context: &str, many: usize, cx: &mut TestAppContext) -> Self {
        let mut stage = Self::on_cart(context, cx);
        for at in 2..many {
            let name = format!("p{at}");
            stage.fake.list(PODS, |it| it.put("shop", &name, "Running"));
            is_there(&stage.fake, &pod("shop", &name), "shop", &name, "");
        }
        for (namespace, name) in
            [("shop", "cart-7f9"), ("shop", "desk-2b1"), ("payments", "till-0")]
        {
            is_there(&stage.fake, &pod(namespace, name), namespace, name, "");
        }
        stage.update(|it, _, cx| {
            it.show_namespaces(Scope::all(), cx);
            it.show_kind("pods", cx);
        });
        stage.until("all are listed", |it| it.names().len() == many + 1);
        stage.keys("down");
        for _ in 0..many {
            stage.keys("shift-down");
        }
        stage
    }

    fn deletes(&mut self) -> Confirmation {
        self.keys("backspace");
        self.until("it asks", |it| it.asks().is_some());
        self.asks().unwrap()
    }
}

#[gpui::test]
fn several_are_deleted_after_one_question_that_names_each(cx: &mut TestAppContext) {
    let mut stage = Stage::on_pods("fake-dev", 2, cx);
    let argos = ", \"annotations\": {\"argocd.argoproj.io/tracking-id\": \
                 \"shop:/Pod:shop/desk-2b1\"}";
    is_there(&stage.fake, &pod("shop", "desk-2b1"), "shop", "desk-2b1", argos);
    let asks = stage.deletes();
    assert_eq!((&*asks.title, &*asks.button), ("Delete 3 pods?", "Delete 3"));
    assert_eq!(asks.scope.unwrap(), "fake-dev · 2 namespaces");
    assert!(!asks.is_grave && asks.is_destructive && asks.typed.is_none());
    let mut names = asks.lines[1..4].to_vec();
    names.sort();
    assert_eq!(names, ["  payments/till-0", "  shop/cart-7f9", "  shop/desk-2b1"]);
    assert!(asks.lines[4].starts_with("Argo CD deploys 1 of them"), "{:?}", asks.lines);
    let equals = "Equals one kubectl for each namespace: \
                  kubectl --context fake-dev -n payments delete po till-0 …";
    assert_eq!(asks.lines[5], equals);
    // Return says no.
    stage.keys("enter");
    assert_eq!((stage.asks(), stage.sent().len()), (None, 0));
    stage.deletes();
    stage.press("say yes");
    assert_eq!(stage.ends(), "Deleted 3 pods in fake-dev.");
    let sent = stage.sent();
    assert_eq!(sent.len(), 3);
    for asked in sent {
        let name = asked.path.rsplit('/').next().unwrap();
        let uid = format!("\"preconditions\":{{\"uid\":\"u-{name}\"}}");
        assert!(String::from_utf8_lossy(&asked.body).contains(&uid), "{name}");
    }
    let doors = stage.doors.lock().unwrap();
    // The reviews hold for a minute, so the second question needed no others.
    assert_eq!(doors.only.len(), 2, "{:?}", doors.only);
}

#[gpui::test]
fn several_on_production_want_their_number(cx: &mut TestAppContext) {
    let mut stage = Stage::on_pods("fake-prod", 2, cx);
    // One goes by itself before anybody has asked.
    stage.fake.says(&pod("shop", "cart-7f9"), None);
    let asks = stage.deletes();
    assert_eq!((&*asks.title, asks.typed.as_deref()), ("Delete 2 pods?", Some("2")));
    assert!(asks.is_grave);
    let gone = "Not there any more, and left out: shop/cart-7f9.";
    assert!(asks.lines.iter().any(|it| *it == gone), "{:?}", asks.lines);
    stage.types("3");
    stage.keys("enter");
    stage.rests();
    assert!(stage.asks().is_some() && stage.sent().is_empty());
    stage.keys("backspace");
    stage.types("2");
    stage.keys("enter");
    assert_eq!(stage.ends(), "Deleted 2 pods in fake-prod.");
    assert_eq!(stage.sent().len(), 2);
}

#[gpui::test]
fn those_that_werent_deleted_are_said_with_why(cx: &mut TestAppContext) {
    let no = "{\"kind\": \"Status\", \"message\": \"no such role\"}";
    let refuses = |stage: &Stage, name: &str| {
        stage.fake.takes("DELETE", &pod("shop", name), move |_| Some(Reply::json(403, no)));
    };
    let mut stage = Stage::on_pods("fake-dev", 7, cx);
    refuses(&stage, "p2");
    stage.deletes();
    stage.press("say yes");
    let says = stage.ends();
    let why = "fake-dev refused it — you may not delete pod shop/p2: no such role";
    assert_eq!(says, format!("Deleted 7 of 8 pods in fake-dev.\n{why}"));
    assert_eq!(stage.sent().len(), 8, "the others went");
    assert!(stage.update(|it, _, _| it.over.is_none()));

    // More of them than a line has room for.
    ["p3", "p4", "p5"].iter().for_each(|it| refuses(&stage, it));
    stage.deletes();
    stage.press("say yes");
    let says = stage.ends();
    assert!(says.starts_with("Deleted 4 of 8 pods in fake-dev.\n"), "{says}");
    assert!(says.ends_with("\n…and 1 more."), "{says}");
    let left = |stage: &mut Stage| {
        stage.update(|it, _, _| match &it.over {
            Some(Over::Left { lines, .. }) => lines.len(),
            _ => 0,
        })
    };
    assert_eq!(left(&mut stage), 4);
    // Who types on hasn't read it.
    stage.keys("down");
    assert_eq!(left(&mut stage), 4);
    stage.keys("escape");
    assert_eq!(left(&mut stage), 0);
}

/// On `context`, with the deployments `shop/cart` and `shop/till` selected.
fn on_two(context: &str, cx: &mut TestAppContext) -> Stage {
    let mut stage = Stage::on_cart(context, cx);
    stage.fake.list(DEPLOYMENTS, |it| it.put("shop", "till", "Running"));
    is_there(&stage.fake, TILL, "shop", "till", "");
    stage.fake.takes("PATCH", TILL, |_| Some(Reply::json(200, "{}")));
    stage.until("another", |it| it.names().len() == 2);
    stage.keys("shift-down");
    stage
}

const TILL: &str = "/apis/apps/v1/namespaces/shop/deployments/till";

#[gpui::test]
fn several_are_restarted_after_one_question_that_names_each(cx: &mut TestAppContext) {
    let mut stage = on_two("fake-dev", cx);
    let asks = stage.question("r");
    let title = "Restart the rollouts of 2 deployments?";
    assert_eq!((&*asks.title, &*asks.button), (title, "Restart 2"));
    assert!(!asks.is_grave && !asks.is_destructive && asks.typed.is_none());
    assert_eq!(asks.lines[1..3], ["  shop/cart", "  shop/till"]);
    let equals =
        "Equals: kubectl --context fake-dev -n shop rollout restart deploy/cart deploy/till";
    assert_eq!(asks.lines.last().unwrap(), equals);
    stage.keys("escape");
    assert!(stage.sent().is_empty());
    let no = "{\"kind\": \"Status\", \"message\": \"no such role\"}";
    stage.fake.takes("PATCH", TILL, move |_| Some(Reply::json(403, no)));
    stage.question("r");
    stage.keys("enter");
    let why = "fake-dev refused it — you may not restart deployment shop/till: no such role";
    assert_eq!(stage.ends(), format!("Restarted 1 of 2 deployments in fake-dev.\n{why}"));
    let sent = stage.sent();
    assert_eq!(sent.len(), 2);
    for (sent, uid) in sent.iter().zip(["u-1", "u-till"]) {
        assert!(String::from_utf8_lossy(&sent.body).contains(&format!("\"uid\":\"{uid}\"")));
    }
}

/// One alone asks for no name there; their number shows that all of them were meant.
#[gpui::test]
fn several_restarted_on_production_want_their_number(cx: &mut TestAppContext) {
    let mut stage = on_two("fake-prod", cx);
    let asks = stage.question("r");
    assert_eq!((asks.is_grave, asks.typed.as_deref()), (true, Some("2")));
    stage.types("1");
    stage.keys("enter");
    stage.rests();
    assert!(stage.asks().is_some() && stage.sent().is_empty());
    stage.keys("backspace");
    stage.types("2");
    stage.keys("enter");
    assert_eq!(stage.ends(), "Restarted 2 deployments in fake-prod.");
    assert_eq!(stage.sent().len(), 2);
}

/// The one under way is heard of by nobody; those behind it stay.
#[gpui::test]
fn of_several_no_more_go_once_the_page_is_closed(cx: &mut TestAppContext) {
    let mut stage = Stage::on_pods("fake-dev", 2, cx);
    let (goes_on, waits) = mpsc::channel::<()>();
    let waits = Arc::new(Mutex::new(waits));
    for (namespace, name) in [("shop", "cart-7f9"), ("shop", "desk-2b1"), ("payments", "till-0")] {
        let waits = waits.clone();
        stage.fake.takes("DELETE", &pod(namespace, name), move |_| {
            let _ = waits.lock().unwrap().recv();
            Some(Reply::json(200, "{}"))
        });
    }
    stage.deletes();
    stage.press("say yes");
    stage.until("the first is sent", |it| it.sent().len() == 1);
    // A page that goes takes what it waits for with it.
    let waits = stage.update(|it, _, _| it.changing.take());
    drop(waits);
    stage.cx.run_until_parked();
    drop(goes_on);
    stage.rests();
    assert_eq!(stage.sent().len(), 1);
}

/// A row's menu is for that row, whatever is open beside the list.
#[gpui::test]
fn a_rows_menu_is_for_what_is_selected(cx: &mut TestAppContext) {
    let mut stage = Stage::on_pods("fake-dev", 2, cx);
    let opened = stage.update(|it, _, cx| {
        let id = it.row(0, |row, _| row.id().to_owned()).unwrap();
        let place = it.place_of_row(&id).unwrap();
        it.open_place(place.clone(), crate::detail::From::List, cx);
        place.name
    });
    let last = |stage: &mut Stage| {
        // Delete is the last of them.
        stage.update(|it, window, cx| {
            let chosen = overterm_resource_list::chosen_names(it);
            let entries = Lists::menu(it, &chosen, cx);
            Lists::open_menu(it, entries, gpui::point(px(40.0), px(40.0)), window, cx);
        });
        stage.keys("up enter");
        stage.until("it asks", |it| it.asks().is_some());
        let title = stage.asks().unwrap().title;
        stage.keys("escape");
        title
    };
    assert_eq!(last(&mut stage), "Delete 3 pods?");
    let other = stage.update(|it, _, _| {
        let id = it.row(1, |row, _| row.id().to_owned()).unwrap();
        it.listing.chosen.one(id.clone());
        id
    });
    assert_ne!(other.as_ref().name, opened);
    let title = last(&mut stage);
    assert_eq!(title, format!("Delete pod {other}?", other = other.as_ref()));
}

fn held(kind: &str, name: &str, namespace: &str, spec: &str) -> Reply {
    let text = format!(
        "{{\"kind\": \"{kind}\", \"metadata\": {{\"name\": \"{name}\"{namespace}, \"uid\": \"u-9\"}}, \
         \"spec\": {spec}}}"
    );
    Reply::json(200, text)
}

#[gpui::test]
fn a_rollout_is_paused_and_resumed_by_one_key(cx: &mut TestAppContext) {
    let mut stage = Stage::on_cart("fake-prod", cx);
    let shop = ", \"namespace\": \"shop\"";
    stage.fake.says(CART, Some(held("Deployment", "cart", shop, "{}")));
    let asks = stage.question("p");
    assert_eq!(asks.title, "Pause deployment shop/cart's rollout?");
    assert!(asks.is_grave && asks.typed.is_none(), "asked on production, and nothing typed");
    let last = asks.lines.last().unwrap();
    assert_eq!(last, "Equals: kubectl --context fake-prod -n shop rollout pause deploy/cart");
    stage.keys("enter");
    assert_eq!(stage.ends(), "Paused deployment shop/cart's rollout in fake-prod.");
    stage.fake.says(CART, Some(held("Deployment", "cart", shop, "{\"paused\": true}")));
    let asks = stage.question("p");
    assert_eq!((asks.button.as_ref(), stage.sent().len()), ("Resume", 1));
    stage.keys("escape");
    // A Deployment is no node.
    stage.types("u");
    assert_eq!(stage.says(), "A Deployment has no cordon.");
}

impl Stage {
    /// Somebody wants it of the one object of `kind`, by its row's menu.
    fn wants_one(&mut self, kind: &str, title: &str, name: &str, wish: Wish) -> Confirmation {
        let page = self.page();
        let (kind, title, name) = (kind.to_owned(), title.to_owned(), name.to_owned());
        let ask = |_: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>| {
            window.defer(cx, move |window, cx| {
                page.update(cx, |it, cx| {
                    let kinds = it.looks.as_ref().unwrap().discovery.as_ref().unwrap().kinds();
                    let kind = kinds.iter().find(|it| it.kind.to_string() == kind).unwrap();
                    let namespace = kind.kind.namespaced.then_some("shop");
                    let place = Place::new(kind.kind.clone(), &title, namespace, &name);
                    it.wants_of(wish, vec![place], window, cx);
                });
            });
        };
        let window = self.window;
        window.update(&mut self.cx, ask).unwrap();
        self.until("it asks", |it| it.asks().is_some());
        self.asks().unwrap()
    }
}

#[gpui::test]
fn a_node_and_a_schedule_are_held_as_kubectl_does(cx: &mut TestAppContext) {
    let mut stage = Stage::on_cart("fake-dev", cx);
    let nightly = "/apis/batch/v1/namespaces/shop/cronjobs/nightly";
    let node = "/api/v1/nodes/one";
    let shop = ", \"namespace\": \"shop\"";
    stage.fake.says(nightly, Some(held("CronJob", "nightly", shop, "{\"suspend\": true}")));
    stage.fake.says(node, Some(held("Node", "one", "", "{}")));
    for path in [nightly, node] {
        stage.fake.takes("PATCH", path, |_| Some(Reply::json(200, "{}")));
    }
    let asks = stage.wants_one("cronjobs.batch", "CronJob", "nightly", Wish::Pause);
    let line = "Equals: kubectl --context fake-dev -n shop patch cj nightly --type=merge -p \
                '{\"spec\":{\"suspend\":false}}'";
    assert_eq!(asks.lines.last().unwrap(), line);
    stage.keys("enter");
    assert_eq!(stage.ends(), "Resumed cronjob shop/nightly's schedule in fake-dev.");
    let asks = stage.wants_one("nodes", "Node", "one", Wish::Cordon);
    assert_eq!(asks.lines.last().unwrap(), "Equals: kubectl --context fake-dev cordon one");
    stage.keys("enter");
    let says = "Cordoned node one in fake-dev: no new pod is scheduled on it.";
    assert_eq!(stage.ends(), says);
}

#[gpui::test]
fn a_schedule_is_triggered(cx: &mut TestAppContext) {
    let mut stage = Stage::on_cart("fake-dev", cx);
    let shop = ", \"namespace\": \"shop\"";
    let spec = "{\"jobTemplate\": {\"spec\": {}}}";
    let nightly = "/apis/batch/v1/namespaces/shop/cronjobs/nightly";
    stage.fake.says(nightly, Some(held("CronJob", "nightly", shop, spec)));
    let jobs = "/apis/batch/v1/namespaces/shop/jobs";
    stage.fake.takes("POST", jobs, |_| Some(Reply::json(201, "{}")));
    let asks = stage.wants_one("cronjobs.batch", "CronJob", "nightly", Wish::Trigger);
    assert_eq!(asks.title, "Trigger cronjob shop/nightly now?");
    let last = asks.lines.last().unwrap();
    let begins = "Equals: kubectl --context fake-dev -n shop create job nightly-manual-";
    assert!(last.starts_with(begins) && last.ends_with(" --from=cronjob/nightly"), "{last}");
    stage.keys("enter");
    let says = stage.ends();
    assert!(says.starts_with("Triggered cronjob shop/nightly in fake-dev: job shop/"), "{says}");
    assert_eq!(stage.asked(&format!("{jobs}?fieldManager=overterm")), 1);
}

const NAMESPACES: &str = "/api/v1/namespaces";

#[gpui::test]
fn a_namespace_is_made_by_its_name(cx: &mut TestAppContext) {
    let mut stage = Stage::on_cart("fake-dev", cx);
    stage.fake.says("/api/v1/namespaces/team-a", Some(Reply::json(404, "{}")));
    stage.fake.takes("POST", NAMESPACES, |_| Some(Reply::json(201, "{}")));
    let why = |stage: &mut Stage| {
        stage.update(|it, _, _| match &it.over {
            Some(Over::Asks { why, .. }) => why.clone(),
            _ => None,
        })
    };
    stage.types("N");
    stage.types("Team A");
    stage.keys("enter");
    assert!(why(&mut stage).unwrap().starts_with("A namespace is named"));
    stage.keys("escape");
    stage.types("N");
    stage.types("team-a");
    stage.keys("enter");
    stage.until("it asks", |it| it.asks().is_some());
    let asks = stage.asks().unwrap();
    assert_eq!((&*asks.title, &*asks.button), ("Create namespace team-a?", "Create"));
    let line = "Equals: kubectl --context fake-dev create namespace team-a";
    assert_eq!(asks.lines.last().unwrap(), line);
    assert!(asks.typed.is_none() && !asks.is_destructive);
    assert_eq!(stage.asked("/api/v1/namespaces?fieldManager"), 0);
    stage.keys("enter");
    assert_eq!(stage.ends(), "Made namespace team-a in fake-dev.");
    assert_eq!(stage.asked("/api/v1/namespaces?fieldManager=overterm"), 1);
}

#[gpui::test]
fn a_namespace_that_is_there_isnt_made_again(cx: &mut TestAppContext) {
    let mut stage = Stage::on_cart("fake-dev", cx);
    let there = held("Namespace", "team-a", "", "{}");
    stage.fake.says("/api/v1/namespaces/team-a", Some(there));
    stage.types("N");
    stage.types("team-a");
    stage.keys("enter");
    let says = "namespace team-a is there already: nothing to create.";
    stage.until("it is said", |it| it.says() == says);
    // One that came between the question and the yes.
    stage.fake.says("/api/v1/namespaces/team-a", Some(Reply::json(404, "{}")));
    stage.fake.takes("POST", NAMESPACES, |_| Some(Reply::json(409, "{}")));
    stage.types("N");
    stage.types("team-a");
    stage.keys("enter");
    stage.until("it asks", |it| it.asks().is_some());
    stage.keys("enter");
    assert_eq!(stage.ends(), "namespace team-a is there already in fake-dev: nothing was made.");
}
