//! A rollout that is followed to its end.

use overterm_agents::attention::Mark;
use overterm_kube_detail::object::Place;
use overterm_kube_fake::Reply;
use overterm_kube_rows::kind::Kind;
use serde_json::json;

use super::*;

const WEB: &str = "/apis/apps/v1/namespaces/shop/deployments/web";

fn web() -> Place {
    let kind = Kind::new("apps", "v1", "deployments", true);
    Place::new(kind, "Deployment", Some("shop"), "web")
}

fn rolled(updated: u32) -> Option<Reply> {
    let object = json!({
        "kind": "Deployment", "metadata": { "name": "web", "namespace": "shop", "uid": "u-1" },
        "spec": { "replicas": 2 },
        "status": { "replicas": 2, "updatedReplicas": updated, "availableReplicas": 2 },
    });
    Some(Reply::json(200, object.to_string()))
}

impl Stage {
    fn follows(&mut self) {
        self.toggle();
        self.until("its pods are there", |it| !it.names().is_empty());
        self.fake.says(WEB, rolled(1));
        self.update(|it, _, cx| it.toggle_follow(&web(), cx));
        assert!(self.says().starts_with("Its rollout is followed"), "{}", self.says());
    }

    fn is_followed(&mut self) -> bool {
        self.update(|it, _, cx| it.is_followed(&web(), cx))
    }

    /// What the tab says, and how it is marked.
    fn marked(&mut self) -> Option<(Mark, String)> {
        let window = self.window;
        let read = window.read_with(&self.cx, |it, _| {
            let attention = it.attention(it.tabs().selected_id()?)?;
            Some((attention.mark(), attention.words()?.to_owned()))
        });
        read.unwrap()
    }
}

#[gpui::test]
fn a_rollout_is_followed_to_its_end(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.follows();
    stage.until("it is read again", |it| it.asked(WEB) >= 3);
    assert!(stage.is_followed() && stage.marked().is_none());
    // It goes on while the page is put away.
    stage.toggle();
    let asked = stage.asked(WEB);
    stage.until("it is still read", |it| it.asked(WEB) >= asked + 2);
    // Whoever looks at the tab itself is told nothing: its mark is for who doesn't.
    stage.toggle();
    stage.fake.says(WEB, rolled(2));
    stage.until("it is over", |it| it.marked().is_some());
    let (mark, words) = stage.marked().unwrap();
    assert_eq!((mark, &*words), (Mark::Done, "deploy/web rolled out — fake-dev · shop"));
    assert!(!stage.is_followed());
    let asked = stage.asked(WEB);
    stage.cx.executor().advance_clock(Duration::from_secs(30));
    stage.cx.run_until_parked();
    assert_eq!(stage.asked(WEB), asked, "nobody asks after that");
    assert!(stage.fake.requests().iter().all(|it| it.method == "GET"));
}

#[gpui::test]
fn one_that_goes_or_cant_be_read_is_said(cx: &mut TestAppContext) {
    for (code, says) in [(404, "was deleted while"), (403, "isn't followed any more: not you")] {
        let mut stage = Stage::new(cx);
        stage.follows();
        let status = json!({ "kind": "Status", "message": "not you" }).to_string();
        stage.fake.says(WEB, Some(Reply::json(code, status)));
        stage.until("it is over", |it| it.marked().is_some());
        let (mark, words) = stage.marked().unwrap();
        assert!(mark == Mark::Failed && words.contains(says), "{words}");
    }
}

#[gpui::test]
fn it_is_stopped_and_only_some_are_followed(cx: &mut TestAppContext) {
    let mut stage = Stage::with(Options { follows: 1, ..options() }, cx);
    stage.follows();
    let other = Place { name: "till".into(), ..web() };
    stage.update(|it, _, cx| it.toggle_follow(&other, cx));
    assert!(stage.says().starts_with("1 rollout is followed"), "{}", stage.says());
    stage.update(|it, _, cx| it.toggle_follow(&web(), cx));
    assert!(!stage.is_followed());
    let pod = Place::new(Kind::pods(), "Pod", Some("shop"), "cart-7f9");
    stage.update(|it, _, cx| it.toggle_follow(&pod, cx));
    assert!(stage.says().starts_with("Only a Deployment"), "{}", stage.says());
    // With Kubernetes off nothing goes on.
    stage.update(|it, _, cx| it.toggle_follow(&web(), cx));
    let off = Options { is_on: false, ..options() };
    stage.clusters.update(&mut stage.cx, |it, cx| it.set(off, cx));
    assert!(!stage.clusters.read_with(&stage.cx, |it, _| it.is_following()));
}
