//! A saved connection to a pod's database, reached by a forward that is started again.

use std::cell::Cell;

use gpui::TestAppContext;
use overterm_database::connection::{Connection, Kind};
use overterm_database::origin::PodOwner;
use overterm_kube_detail::database;
use overterm_kube_fake::Reply;
use serde_json::json;

use super::forwards::serves;
use super::*;

type Came = Rc<RefCell<Option<Result<Connection, String>>>>;

/// How often the person was asked, and what they say.
#[derive(Clone, Default)]
struct Person(Rc<Cell<usize>>, Rc<Cell<bool>>);

fn saved(context: &str, namespace: &str, pod: &str) -> Connection {
    let origin = database::origin(context, namespace, (PodOwner::Pod, pod), None, 8080);
    Connection {
        origin: Some(origin),
        port: Some(18_080),
        host: "127.0.0.1".into(),
        ..Connection::new("1", "cart", Kind::Postgres)
    }
}

impl Stage {
    fn reaches(&mut self, it: &Connection, by_a_person: bool, person: &Person) -> Came {
        let (clusters, Person(asked, says)) = (self.clusters.clone(), person.clone());
        let agrees: crate::Agrees = Rc::new(move |asks, _| {
            assert!(asks.is_grave && asks.button == "Forward and Connect");
            asked.set(asked.get() + 1);
            Task::ready(says.get())
        });
        let came = Came::default();
        let into = came.clone();
        let reaches =
            self.cx.update(|_, cx| crate::reaches(&clusters, it, by_a_person, agrees, cx)).unwrap();
        self.cx.spawn(async move |_| drop(into.replace(Some(reaches.await)))).detach();
        self.cx.run_until_parked();
        came
    }

    fn comes(&mut self, came: Came) -> Result<u16, String> {
        self.until("it is answered", |_| came.borrow().is_some());
        let it = came.take().unwrap()?;
        assert_eq!(it.host, "127.0.0.1");
        Ok(it.port.unwrap() as u16)
    }
}

/// No page was opened since the app began: the contexts are read for it.
#[gpui::test]
fn a_persons_connect_starts_it_and_an_agents_goes_by_it(cx: &mut TestAppContext) {
    let mut stage = Stage::with(options(), cx);
    serves(&stage.fake);
    let (it, person) = (saved("fake-dev", "shop", "cart-7f9"), Person::default());
    let came = stage.reaches(&it, false, &person);
    let why = stage.comes(came).unwrap_err();
    assert!(why.contains("pod/cart-7f9 in shop · fake-dev") && why.contains("only you"), "{why}");
    assert!(stage.made().is_empty() && stage.all_asked().is_empty(), "nothing was asked");

    // Two at once go by one.
    let (one, two) = (stage.reaches(&it, true, &person), stage.reaches(&it, true, &person));
    let local = stage.comes(one).unwrap();
    assert_eq!(stage.comes(two), Ok(local));
    let made = stage.made();
    assert_eq!(made.len(), 1);
    assert_eq!((made[0].line.local, made[0].line.to.port), (local, 8080));
    let came = stage.reaches(&it, false, &person);
    assert_eq!(stage.comes(came), Ok(local));
    assert_eq!(person.0.get(), 0, "no production, no question");

    // The pod was made anew, which kubectl doesn't say, and no page is there to look.
    let pod = json!({
        "apiVersion": "v1", "kind": "Pod", "metadata": { "name": "cart-7f9", "uid": "u-2" },
        "spec": { "containers": [{ "name": "web" }] }, "status": { "phase": "Running" },
    });
    let path = "/api/v1/namespaces/shop/pods/cart-7f9";
    stage.fake.says(path, Some(Reply::json(200, pod.to_string())));
    let came = stage.reaches(&it, true, &person);
    assert_eq!(stage.comes(came), Ok(local));
    let made = stage.made();
    assert_eq!((made.len(), &*made[1].line.to.uid), (2, "u-2"));

    // It ended, and waits for a page: a connect is as good. Once it stopped, it is started again, at the
    // same place here.
    let failed = Failed { why: "nobody is signed in".into(), is_for_good: true };
    stage.doors.lock().unwrap().no_forward = Some(failed);
    made[1].ends();
    stage.until("it waits", |it| matches!(it.states()[..], [crate::forwards::State::Waits(_)]));
    let came = stage.reaches(&it, true, &person);
    let why = stage.comes(came).unwrap_err();
    assert!(why.ends_with("stopped — nobody is signed in"), "{why}");
    stage.doors.lock().unwrap().no_forward = None;
    let came = stage.reaches(&it, true, &person);
    assert_eq!(stage.comes(came), Ok(local));
    assert_eq!((stage.states().len(), stage.made().len()), (1, 3));
}

#[gpui::test]
fn production_is_asked_before_it_is_connected_to(cx: &mut TestAppContext) {
    let mut stage = Stage::with(options(), cx);
    serves(&stage.fake);
    let (it, person) = (saved("fake-prod", "payments", "till-0"), Person::default());
    let came = stage.reaches(&it, true, &person);
    let why = stage.comes(came).unwrap_err();
    assert!(why.starts_with("Not connected") && why.ends_with("which is production."), "{why}");
    assert!(stage.made().is_empty() && stage.states().is_empty());
    person.1.set(true);
    let came = stage.reaches(&it, true, &person);
    stage.comes(came).unwrap();
    assert_eq!((person.0.get(), stage.made().len()), (2, 1));
}

#[gpui::test]
fn what_cant_be_reached_is_said(cx: &mut TestAppContext) {
    let mut stage = Stage::with(options(), cx);
    serves(&stage.fake);
    let person = Person::default();
    let came = stage.reaches(&saved("gone", "shop", "cart-7f9"), true, &person);
    let why = stage.comes(came).unwrap_err();
    assert!(why.starts_with("gone is no longer in the kubeconfig"), "{why}");
    stage.clusters.update(&mut stage.cx, |it, cx| {
        it.set(Options { is_on: false, ..options() }, cx);
    });
    let came = stage.reaches(&saved("fake-dev", "shop", "cart-7f9"), true, &person);
    assert!(stage.comes(came).unwrap_err().contains("Settings ▸ Kubernetes"));
    // One that was typed has its own address.
    let typed = Connection { origin: None, ..saved("fake-dev", "shop", "cart-7f9") };
    let clusters = stage.clusters.clone();
    let agrees: crate::Agrees = Rc::new(|_, _| unreachable!());
    let none = stage.cx.update(|_, cx| crate::reaches(&clusters, &typed, true, agrees, cx));
    assert!(none.is_none());
}
