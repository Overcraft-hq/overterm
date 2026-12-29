//! What a cluster says of a manifest's fields: read once, only when somebody asks.

use overterm_kube_detail::docs::Named;
use overterm_kube_fake::{Reply, docs as made_up};

use super::*;
use crate::docs::{self, Wants};
use crate::explain::What;
use futures::FutureExt as _;
use gpui::AppContext as _;

const INDEX: &str = "/openapi/v3";

pub fn says_all(stage: &Stage) {
    stage.fake.says(INDEX, Some(Reply::json(200, made_up::index().to_string())));
    stage.fake.says(made_up::APPS, Some(Reply::json(200, made_up::apps().to_string())));
}

impl Stage {
    fn explained(&mut self) -> String {
        self.until("it is said", |it| {
            it.update(|it, _, _| {
                let edit = it.edit.as_ref().unwrap();
                !matches!(edit.explained.as_ref().map(|it| &it.what), None | Some(What::Reads))
            })
        });
        self.update(|it, _, _| match &it.edit.as_ref().unwrap().explained.as_ref().unwrap().what {
            What::Is(doc) => format!("{} {}", doc.title(), doc.field.of),
            What::Not(why) => why.clone(),
            What::Reads => unreachable!(),
        })
    }

    fn caret_at(&mut self, word: &str) {
        let at = self.text().find(word).unwrap() + 1;
        let caret = at..at;
        let pane = self.pane();
        self.cx
            .update(|_, cx| pane.update(cx, |it, cx| it.select(std::slice::from_ref(&caret), cx)));
        self.cx.run_until_parked();
    }

    fn unknown(&mut self) -> Vec<String> {
        let pane = self.pane();
        self.cx.read_entity(&pane, |it, _| it.problems().map(|it| it.1.to_owned()).collect())
    }
}

#[gpui::test]
fn a_field_is_explained_when_somebody_presses(cx: &mut TestAppContext) {
    let mut stage = Stage::editing("fake-dev", options(), cx);
    says_all(&stage);
    stage.passes(5);
    assert_eq!(stage.asked(INDEX), 0, "opening a text reads nothing");

    stage.caret_at("replicas");
    stage.press("explain");
    assert_eq!(stage.explained(), "Deployment.spec.replicas integer");
    assert_eq!((stage.asked(made_up::APPS), stage.asked(INDEX)), (1, 2));
    stage.press("explain as kubectl");
    let copied = stage.window.read_with(&stage.cx, |it, cx| it.copied(cx)).unwrap().unwrap();
    let line = "kubectl --context fake-dev explain deployments.spec.replicas --api-version=apps/v1";
    assert_eq!(copied, line);

    // What holds it, and from there into another of its fields.
    stage.press("explain up");
    assert_eq!(stage.explained(), "Deployment.spec DeploymentSpec");
    stage.press("field replicas");
    assert_eq!(stage.explained(), "Deployment.spec.replicas integer");
    stage.caret_at("env");
    stage.press("explain");
    assert_eq!(stage.explained(), "Deployment.spec.template.spec.containers.env []Object");
    // All of it from the one document.
    assert_eq!(stage.asked(INDEX), 2);
    stage.press("explain no more");
    assert!(stage.update(|it, _, _| it.edit.as_ref().unwrap().explained.is_none()));
}

#[gpui::test]
fn a_field_that_the_cluster_doesnt_know_is_marked_once_its_document_is_read(
    cx: &mut TestAppContext,
) {
    let mut stage = Stage::editing("fake-dev", options(), cx);
    says_all(&stage);
    stage.replaces("replicas: 3", "replica: 3");
    assert!(stage.unknown().is_empty() && stage.asked(INDEX) == 0);
    stage.press("explain");
    stage.explained();
    let mark = "Unknown field “replica”: Deployment.spec has none in fake-dev's API.";
    stage.until("it is marked", |it| it.unknown() == [mark]);
    stage.replaces("replica: 3", "replicas: 3");
    stage.until("it isn't any more", |it| it.unknown().is_empty());
}

#[gpui::test]
fn a_field_is_offered_as_it_is_typed(cx: &mut TestAppContext) {
    let mut stage = Stage::editing("fake-dev", options(), cx);
    says_all(&stage);
    stage.replaces("  replicas: 3\n", "  \n  replicas: 3\n");
    let at = stage.text().find("spec:\n  \n").unwrap() + "spec:\n  ".len();
    let caret = at..at;
    let pane = stage.pane();
    stage.cx.update(|_, cx| pane.update(cx, |it, cx| it.select(std::slice::from_ref(&caret), cx)));
    stage.types("rev");
    stage.until("its document is read", |it| it.asked(made_up::APPS) == 1);
    stage.passes(1);
    stage.keys("tab");
    let text = stage.text();
    assert!(text.contains("spec:\n  revisionHistoryLimit: \n"), "{text}");
}

#[gpui::test]
fn what_failed_is_said_and_isnt_asked_again_and_again(cx: &mut TestAppContext) {
    let mut stage = Stage::editing("fake-dev", options(), cx);
    stage.fake.says(INDEX, Some(Reply::json(404, "{}")));
    let kind = Named::new("apps/v1", "Deployment").unwrap();
    let read = |stage: &mut Stage, kind: &Named, wants| {
        let reading = stage.update(|it, _, cx| {
            let context = it.looks.as_ref().unwrap().context.clone();
            docs::read(&it.clusters.clone(), &context, kind, wants, cx).unwrap()
        });
        let mut over = None;
        stage.until("it is over", |_| {
            over = reading.clone().now_or_never();
            over.is_some()
        });
        over.unwrap().map(|_| ()).map_err(|it| it.to_string())
    };
    let why = "The cluster serves no OpenAPI v3; Kubernetes 1.27 and later do.";
    assert_eq!(read(&mut stage, &kind, Wants::Types), Err(why.into()));
    assert_eq!(read(&mut stage, &kind, Wants::Nobody), Err(why.into()));
    assert_eq!(stage.asked(INDEX), 1);
    stage.press("explain");
    assert_eq!(stage.explained(), why);
    assert_eq!(stage.asked(INDEX), 2, "a press asks again");

    says_all(&stage);
    stage.passes(61);
    assert_eq!(read(&mut stage, &kind, Wants::Types), Ok(()));
    // Another group's version isn't there; an index that leads elsewhere isn't followed.
    let elsewhere = Named::new("elsewhere/v1", "Any").unwrap();
    let why = "fake-dev serves no elsewhere/v1.";
    assert_eq!(read(&mut stage, &elsewhere, Wants::Presses), Err(why.into()));
    assert!(!stage.all_asked().iter().any(|it| it.contains("secrets")));
    assert_eq!(stage.update(|it, _, cx| it.clusters.read(cx).docs.read(cx).count()), 1);
}
