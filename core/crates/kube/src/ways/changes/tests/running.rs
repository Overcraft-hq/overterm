//! What another program does in a terminal: asked about as it is, and typed only while it is
//! so still.

use overterm_command_line::typed::Shell;
use overterm_kube_detail::helm::{Record, Storage};
use serde_json::json;

use super::steered::{
    SHOP, STORE, application, applications, kustomization, kustomizations, repositories,
};
use super::*;
use crate::tab::{OfRelease, Running, Runs};

const RECORDS: &str = "/api/v1/namespaces/shop/secrets?labelSelector=owner%3Dhelm%2Cname%3Dweb&";
const HOME: &str = "/api/v1/configmaps?fieldSelector=metadata.name%3Dargocd-cm";

fn place(path: &str, served: &Served) -> Place {
    let parts: Vec<&str> = path.split('/').collect();
    Place::new(served.kind.clone(), &served.name, Some(parts[5]), parts[7])
}

fn store() -> Place {
    place(STORE, &applications())
}

fn release(what: OfRelease) -> Runs {
    let record = Record {
        storage: Storage::Secrets,
        namespace: "shop".into(),
        object: "sh.helm.release.v1.web.v3".into(),
        release: "web".into(),
        revision: 3,
        status: "deployed".into(),
        updated: None,
    };
    Runs::Release(record, what)
}

impl Shop {
    fn with_tools() -> Self {
        let shop = Self::steered();
        let tools = ["argocd", "flux", "helm"].map(|it| (it, it.to_owned()));
        shop.0.doors.lock().unwrap().tools = tools.into();
        shop.is_idle(|_| {});
        let home = json!({ "metadata": { "name": "argocd-cm", "namespace": "argocd" } });
        shop.is(HOME, &json!({ "metadata": {}, "items": [home] }));
        shop.keeps(&[(3, "deployed"), (2, "superseded"), (1, "superseded")]);
        shop
    }

    /// The Application, with nothing under way and three entries in its history.
    fn is_idle(&self, more: impl Fn(&mut Value)) {
        let entry = |id: i64| json!({ "id": id, "revision": format!("a{id}").repeat(20) });
        self.is(
            STORE,
            &application(|it| {
                it["spec"] = json!({ "project": "default" });
                it["status"] = json!({ "history": [entry(5), entry(6), entry(7)],
                    "operationState": { "phase": "Succeeded" } });
                more(it);
            }),
        );
    }

    fn keeps(&self, revisions: &[(u32, &str)]) {
        let item = |(revision, status): &(u32, &str)| {
            json!({ "metadata": { "name": format!("sh.helm.release.v1.web.v{revision}"),
                "namespace": "shop", "labels": { "owner": "helm", "name": "web",
                    "version": revision.to_string(), "status": status } } })
        };
        let items: Vec<_> = revisions.iter().map(item).collect();
        self.is(RECORDS, &json!({ "metadata": {}, "items": items }));
    }

    fn to_run(&self, runs: Runs) -> Result<Running, String> {
        let served = [repositories(), kustomizations(), applications()];
        block_on(self.0.ways.asks_to_run(self.0.context("shop"), runs, &served, Vec::new()))
    }

    fn line(&self, running: Running) -> Result<String, String> {
        let command = block_on(self.0.ways.runs(running.person_agreed()))?;
        Ok(command.line(Shell::Posix).unwrap())
    }
}

#[test]
fn an_application_is_synced_by_argocd() {
    let shop = Shop::with_tools();
    let running = shop.to_run(Runs::Sync(store())).unwrap();
    assert_eq!((running.namespace(), running.pinned_to()), ("argocd", "argocd"));
    let question = running.question();
    assert_eq!(question.title, "Sync application argocd/store?");
    // PowerShell's has every word in quotes.
    let last = question.lines.last().unwrap().replace('\'', "");
    assert!(last.contains("argocd app sync store --app-namespace argocd --core"), "{last}");
    // Argo CD says something of it all the time, and that is nothing new.
    shop.is_idle(|it| it["metadata"]["resourceVersion"] = json!("99"));
    let line = shop.line(running).unwrap();
    assert!(line.ends_with("--core --kube-context shop"), "{line}");
    let words = &line[line.find("argocd app").unwrap()..];
    assert!(last.ends_with(words), "{last}");
    assert!(shop.patches().is_empty(), "argocd does it, and nobody else");

    // It deploys something else by now.
    let running = shop.to_run(Runs::Sync(store())).unwrap();
    shop.is_idle(|it| it["spec"]["source"] = json!({ "targetRevision": "other" }));
    assert!(shop.line(running).unwrap_err().contains("nothing was run"));

    shop.is_idle(|it| it["status"]["operationState"]["phase"] = json!("Running"));
    assert!(shop.to_run(Runs::Sync(store())).unwrap_err().contains("An operation is running"));
}

#[test]
fn an_application_goes_back_only_while_nothing_brings_it_forward() {
    let shop = Shop::with_tools();
    let entries = block_on(shop.0.ways.entries(shop.0.context("shop"), &store())).unwrap();
    assert_eq!(entries.iter().map(|it| it.id.unwrap()).collect::<Vec<_>>(), [6, 5]);
    let running = shop.to_run(Runs::RollBack(store(), 6)).unwrap();
    let title = running.question().title;
    assert_eq!(title, "Roll back application argocd/store to history entry 6 (a6a6a6a)?");
    // Auto-sync came on since.
    let on = json!({ "automated": { "prune": true } });
    shop.is_idle(|it| it["spec"]["syncPolicy"] = on.clone());
    assert!(shop.line(running).unwrap_err().starts_with("Auto-sync is on"));
    let context = shop.0.context("shop");
    assert!(block_on(shop.0.ways.entries(context, &store())).is_err());
    shop.is_idle(|_| {});
    assert!(shop.to_run(Runs::RollBack(store(), 7)).is_err(), "it is there now");
    let running = shop.to_run(Runs::RollBack(store(), 5)).unwrap();
    assert!(shop.line(running).unwrap().contains("argocd app rollback store 5 "));
}

#[test]
fn flux_fetches_the_source_first() {
    let shop = Shop::with_tools();
    let runs = || Runs::WithSource(place(SHOP, &kustomizations()));
    let running = shop.to_run(runs()).unwrap();
    let does = &running.question().lines[0];
    assert!(does.contains("(gitrepository flux-system/fleet)"), "{does}");
    let line = "flux reconcile kustomization shop --with-source --context shop -n flux-system";
    assert_eq!(shop.line(running).unwrap(), line);
    // Its source and it: each is reviewed.
    let reviews = shop.0.fake.requests().into_iter().filter(|it| it.path.starts_with(REVIEWS));
    assert_eq!(reviews.count(), 2);

    let running = shop.to_run(runs()).unwrap();
    shop.is(SHOP, &kustomization("6", true));
    assert!(shop.line(running).unwrap_err().contains("is suspended"));
    assert!(shop.to_run(runs()).is_err());
}

#[test]
fn a_release_goes_back_to_one_that_is_kept() {
    let shop = Shop::with_tools();
    let running = shop.to_run(release(OfRelease::RollBack(1))).unwrap();
    let question = running.question();
    assert_eq!(question.title, "Roll back Helm release shop/web to revision 1?");
    assert!(question.lines[0].starts_with("helm makes revision 4 from revision 1's chart"));
    assert!(!running.is_grave());
    let line = shop.line(running).unwrap();
    assert!(line.ends_with("HELM_DRIVER=secret helm rollback web 1 --kube-context shop -n shop"));

    // Somebody upgraded it, or the revision is gone.
    let running = shop.to_run(release(OfRelease::RollBack(1))).unwrap();
    shop.keeps(&[(4, "deployed"), (3, "superseded"), (2, "superseded"), (1, "superseded")]);
    assert!(shop.line(running).unwrap_err().contains("changed since it was asked about"));
    let running = shop.to_run(release(OfRelease::RollBack(1))).unwrap();
    shop.keeps(&[(4, "deployed"), (3, "superseded")]);
    assert!(shop.line(running).unwrap_err().contains("isn't kept any more"));
    assert!(shop.to_run(release(OfRelease::RollBack(4))).is_err(), "it is at that");

    // No record is read for any of it, but its labels.
    let all = shop.0.fake.requests();
    let secrets: Vec<_> = all.iter().filter(|it| it.path.contains("/secrets")).collect();
    assert!(!secrets.is_empty());
    for it in secrets {
        assert!(it.path.starts_with(RECORDS) && it.headers["accept"].contains("PartialObject"));
    }
}

#[test]
fn an_uninstall_says_that_nothing_brings_it_back() {
    let shop = Shop::with_tools();
    shop.keeps(&[(3, "pending-upgrade"), (2, "deployed")]);
    let running = shop.to_run(release(OfRelease::Uninstall)).unwrap();
    assert!(running.is_grave());
    let lines = running.question().lines;
    assert!(lines[0].contains("(2 revisions): it can't be rolled back after"), "{lines:?}");
    assert!(lines[1].contains("another helm may be at it"), "{lines:?}");
    assert!(shop.line(running).unwrap().contains(" helm uninstall web "));
}

#[test]
fn nothing_is_asked_that_couldnt_be_run() {
    let shop = Shop::with_tools();
    shop.0.doors.lock().unwrap().tools.clear();
    let why = shop.to_run(release(OfRelease::Uninstall)).unwrap_err();
    assert!(why.starts_with("helm isn't installed"), "{why}");
    assert!(shop.to_run(Runs::Sync(store())).unwrap_err().starts_with("argocd isn't installed"));

    let shop = Shop::with_tools();
    shop.reviews("{\"allowed\": false}");
    let why = shop.to_run(release(OfRelease::Uninstall)).unwrap_err();
    assert!(why.contains("you may not update secrets in shop"), "{why}");

    let shop = Shop::with_tools();
    let settings = ContextSettings { writable: Some(false), ..Default::default() };
    shop.0.ways.tell(&set(settings));
    let context = set(ContextSettings { writable: Some(false), ..Default::default() });
    let context = context.get("shop").unwrap();
    let runs = release(OfRelease::Uninstall);
    let before = shop.0.fake.requests().len();
    let why = block_on(shop.0.ways.asks_to_run(context, runs, &[], Vec::new())).unwrap_err();
    assert_eq!((&*why, shop.0.fake.requests().len()), (crate::change::READ_ONLY, before));
}

#[test]
fn a_context_that_changed_gets_no_line() {
    let shop = Shop::with_tools();
    let running = shop.to_run(release(OfRelease::Uninstall)).unwrap();
    let settings = ContextSettings { class: Some(Class::Production), ..Default::default() };
    shop.0.ways.tell(&set(settings));
    assert_eq!(shop.line(running).unwrap_err(), crate::change::CHANGED_CONTEXT);
}
