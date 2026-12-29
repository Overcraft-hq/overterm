//! Move Up, Move Down and Move to Folder: a request's place among those
//! beside it — only the files whose seq changes written —, a request moved
//! into another folder going last there, what is open following it.

use gpui::TestAppContext;

use super::Stage;
use crate::manage::Verb;
use crate::tree::Node;

fn seq(stage: &Stage, path: &str) -> Option<i64> {
    overterm_api::bru::BruFile::parse(&stage.file_text(path)).seq()
}

#[gpui::test]
fn a_request_moves_among_its_neighbours_and_into_a_folder(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.shown();
    let list = stage.path("api/users/list.bru");
    let labels = |stage: &mut Stage, node: Node| {
        stage.update(|page, _, _| {
            page.more_verbs(&node).into_iter().map(|it| it.0).collect::<Vec<_>>()
        })
    };
    let verbs = labels(&mut stage, Node::Request(list.clone()));
    assert!(
        verbs.contains(&"Move Down".to_owned()) && !verbs.contains(&"Move Up".to_owned()),
        "{verbs:?}"
    );
    assert!(verbs.contains(&"Move to “Shop”".to_owned()), "{verbs:?}");
    let before = stage.file_text("api/users/create.bru");
    stage.update(|page, window, cx| page.act(Verb::Order(list.clone(), 1), window, cx));
    assert_eq!(
        (seq(&stage, "api/users/create.bru"), seq(&stage, "api/users/list.bru")),
        (Some(1), Some(2))
    );
    assert_eq!(
        stage.file_text("api/users/create.bru"),
        before.replace("seq: 2", "seq: 1"),
        "only its seq written"
    );

    // Into a folder: last there, the open request following it.
    stage.open("api/health.bru");
    stage.until("read again", |it| {
        it.update(|page, _, _| {
            page.collections.first().is_some_and(|c| files_seq(c, "users/list.bru") == Some(2))
        })
    });
    let health = stage.path("api/health.bru");
    let folder = stage.path("api/users");
    let verbs = labels(&mut stage, Node::Request(health.clone()));
    assert!(verbs.contains(&"Move to “Shop / Users”".to_owned()), "{verbs:?}");
    stage.update(|page, window, cx| {
        page.act(Verb::Move(health.clone(), folder.clone()), window, cx)
    });
    assert!(!health.exists());
    assert_eq!(seq(&stage, "api/users/health.bru"), Some(3));
    let open = stage.update(|page, _, cx| {
        page.requests.iter().map(|it| it.read(cx).path.clone()).collect::<Vec<_>>()
    });
    assert_eq!(open, [stage.path("api/users/health.bru")]);
    // A folder never into itself.
    let verbs = labels(&mut stage, Node::Folder(folder));
    assert!(!verbs.iter().any(|it| it.contains("Users”")), "{verbs:?}");
}

fn files_seq(collection: &overterm_api::collection::Collection, relative: &str) -> Option<i64> {
    collection.tree.find(&collection.root.join(relative)).and_then(|it| it.seq)
}
