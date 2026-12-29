//! My Access: what is asked for it, and what it says.

use overterm_kube_fake::Reply;
use serde_json::{Value, json};

use super::*;

const RULES: &str = "/apis/authorization.k8s.io/v1/selfsubjectrulesreviews";
const WHO: &str = "/apis/authentication.k8s.io/v1/selfsubjectreviews";
const RBAC: &str = "/apis/rbac.authorization.k8s.io/v1";

impl Stage {
    /// A person who may read all in `shop`, and scale nothing.
    fn may(cx: &mut TestAppContext, options: Options) -> Self {
        let mut stage = Self::with(options, cx);
        let user = json!({ "username": "alice", "groups": ["dev"] });
        let who = json!({ "status": { "userInfo": user } }).to_string();
        stage.fake.takes("POST", WHO, move |_| Some(Reply::json(201, who.clone())));
        stage.fake.takes("POST", RULES, |asked| {
            let asked: Value = serde_json::from_slice(&asked.body).unwrap();
            let verbs = match asked["spec"]["namespace"].as_str() {
                Some("shop") => json!(["get", "list", "watch"]),
                _ => return Some(Reply::json(403, "{\"message\": \"not you\"}")),
            };
            let rules = json!([
                { "verbs": verbs, "apiGroups": ["*"], "resources": ["*"] },
                { "verbs": ["*"], "apiGroups": ["apps"], "resources": ["deployments"] },
            ]);
            let status = json!({ "resourceRules": rules, "incomplete": true });
            Some(Reply::json(201, json!({ "status": status }).to_string()))
        });
        let binding = json!({ "items": [{
            "metadata": { "name": "readers", "namespace": "shop" },
            "roleRef": { "kind": "Role", "name": "reader" },
            "subjects": [{ "kind": "User", "name": "alice" }],
        }] });
        let ok = |it: Value| Some(Reply::json(200, it.to_string()));
        stage.fake.says(&format!("{RBAC}/clusterrolebindings"), ok(json!({ "items": [] })));
        stage.fake.says(&format!("{RBAC}/rolebindings"), ok(binding.clone()));
        stage.fake.says(&format!("{RBAC}/namespaces/shop/rolebindings"), ok(binding));
        stage.toggle();
        stage.until("its pods are there", |it| !it.names().is_empty());
        stage
    }

    fn opens_access(&mut self) {
        self.update(|it, window, cx| it.open_access(window, cx));
        self.until("it is told", |it| it.access(|it| it.is_read));
    }

    fn access<R>(&mut self, of: impl FnOnce(&crate::access::Access) -> R) -> R {
        self.update(|it, _, _| match &it.over {
            Some(Over::Access(it)) => of(it),
            _ => panic!("it isn't open"),
        })
    }
}

fn said(access: &crate::access::Access, kind: &str) -> Vec<String> {
    let (own, whole) = access.rows(kind);
    let (_, cells) = own.into_iter().chain(whole).next().unwrap();
    cells.into_iter().map(|it| it.map_or("?".into(), |it| it.said())).collect()
}

#[gpui::test]
fn what_one_may_do_is_asked_for_the_namespaces_shown(cx: &mut TestAppContext) {
    // A context that is read-only may be asked too: nothing is changed by it.
    let own = ContextSettings { writable: Some(false), ..Default::default() };
    let set = Options { contexts: [("fake-dev".to_owned(), own)].into(), ..options() };
    let mut stage = Stage::may(cx, set);
    stage.update(|it, _, cx| it.show_namespaces(Scope::of(["shop", "tools"]), cx));
    stage.opens_access();
    let (who, cells) = stage.access(|it| (it.who.clone(), said(it, "deployments")));
    assert_eq!(who.as_deref(), Some("alice (dev)"));
    assert_eq!(cells, ["all", "?"], "of tools nothing is known");
    let (pods, nodes) = stage.access(|it| (said(it, "pods"), said(it, "nodes")));
    assert_eq!((pods, nodes), (vec!["read".into(), "?".into()], vec!["read".to_owned()]));
    let notes = stage.access(|it| it.notes());
    assert!(notes[0].contains("for shop isn't whole"), "{notes:?}");
    assert!(notes[1].starts_with("tools: ") && notes[1].contains("not you"), "{notes:?}");
    stage.until("it is drawn", |it| it.cx.debug_bounds("access").is_some());
    let sent = stage.fake.requests();
    let posts: Vec<_> = sent.iter().filter(|it| it.method != "GET").map(|it| &*it.path).collect();
    assert_eq!(posts, [WHO, RULES, RULES]);
    // The holders are read once somebody looks.
    assert_eq!(stage.asked("bindings"), 0);
    stage.keys("tab");
    stage.until("they are read", |it| it.access(|it| it.holders.is_some()));
    let (roles, notes) = stage.access(|it| {
        let (holders, notes) = it.holders.as_ref().unwrap();
        let (roles, _) = holders.named("alice");
        (roles.iter().map(|it| it.0.said()).collect::<Vec<_>>(), notes.clone())
    });
    assert_eq!(roles, ["Role shop/reader"]);
    assert!(notes.len() == 1 && notes[0].starts_with("RoleBindings in tools"), "{notes:?}");
    // Typing filters, and the keys of the page do nothing beneath it.
    stage.types("ali");
    stage.keys("tab");
    stage.keys("tab");
    assert_eq!(stage.asked("/clusterrolebindings"), 1, "once");
    stage.keys("escape");
    assert!(stage.update(|it, _, _| it.over.is_none()));
}

#[gpui::test]
fn of_every_namespace_the_contexts_own_is_asked_about(cx: &mut TestAppContext) {
    let mut stage = Stage::may(cx, options());
    stage.update(|it, _, cx| it.show_namespaces(Scope::all(), cx));
    stage.opens_access();
    let (names, notes) = stage.access(|it| (it.namespaces.clone(), it.notes()));
    assert_eq!(names, ["shop"]);
    assert!(notes[0].starts_with("The page shows every namespace: this is shop"), "{notes:?}");
    stage.update(|it, _, cx| it.refresh_access(cx));
    assert!(!stage.access(|it| it.is_read));
    stage.until("it is told again", |it| it.access(|it| it.is_read));
    stage.update(|it, _, cx| it.show_holders(true, cx));
    stage.until("they are read", |it| it.access(|it| it.holders.is_some()));
    assert_eq!(stage.asked(&format!("{RBAC}/rolebindings?limit=500")), 1);
}
