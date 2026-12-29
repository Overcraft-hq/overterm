//! The Disk page in a window of the app, over a home of the test's own.

use gpui::{TestAppContext, VisualTestContext};
use overterm_window::ShowPanel;

use super::open_of;
use crate::editing::Editing;

/// It comes with its key's action and goes with the same, and says that no tab is
/// in a checkout: this app asks no git.
#[gpui::test]
fn it_is_a_page_of_the_window(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(overterm_editor::init);
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("a.txt");
    std::fs::write(&file, "one\n").unwrap();
    let editing = cx.update(Editing::isolated);
    let window = open_of(&editing, file, cx);
    for shown in [Some("disk"), None] {
        let mut inside = VisualTestContext::from_window(window.into(), cx);
        inside.dispatch_action(ShowPanel("disk"));
        inside.run_until_parked();
        let page = |it: &overterm_window::Workspace| it.shown_page().map(|it| it.about().id);
        assert_eq!(window.read_with(cx, |it, _| page(it)).unwrap(), shown);
    }
}

/// Clean on one of Docker's rows is that page's Clean Up.
#[gpui::test]
fn dockers_own_is_cleaned_on_its_page(cx: &mut TestAppContext) {
    use overterm_disk_page::Hands as _;

    cx.executor().allow_parking();
    cx.update(overterm_editor::init);
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("a.txt");
    std::fs::write(&file, "one\n").unwrap();
    let editing = cx.update(Editing::isolated);
    let window = open_of(&editing, file, cx);
    let hands = crate::tasks::Shown(editing);
    window.update(cx, |it, window, cx| hands.clean_docker(it, window, cx)).unwrap();
    cx.run_until_parked();
    let page = window.read_with(cx, |it, _| it.shown_page().map(|it| it.about().id)).unwrap();
    assert_eq!(page, Some("docker"));
}

/// A name in a root's backend counts by the person's pattern, as it does for agents:
/// not only a root that he marked by its path.
#[gpui::test]
fn a_checkout_is_production_by_whatever_mark(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let folder = tempfile::tempdir().unwrap();
    let top = folder.path().canonicalize().unwrap();
    for name in ["prod", "dev"] {
        let root = top.join(name).join("live");
        std::fs::create_dir_all(&root).unwrap();
        let backend = format!("terraform {{\n  backend \"s3\" {{\n    key = \"{name}/a\"\n");
        let rest = "    bucket = \"states\"\n    region = \"eu-1\"\n  }\n}\n";
        std::fs::write(root.join("main.tf"), format!("{backend}{rest}")).unwrap();
        for arguments in [&["init", "--quiet"][..], &["add", "--all"]] {
            let git = std::process::Command::new("git")
                .args(arguments)
                .current_dir(top.join(name))
                .env("GIT_CONFIG_GLOBAL", folder.path().join("none"))
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .status();
            assert!(git.unwrap().success());
        }
    }
    let settings = r#"{ "terraform.productionPattern": "prod" }"#;
    let editing = cx.update(|cx| Editing::isolated_with(Some(settings), cx));
    let may_be = editing.agents.read_with(cx, |it, _| it.may_be_production());
    let answers = || (may_be(&top.join("prod")), may_be(&top.join("dev")));
    let begun = std::time::Instant::now();
    // Until the settings are read, any may be.
    while answers() != (true, false) {
        assert!(begun.elapsed().as_secs() < 20, "{:?}", answers());
        std::thread::sleep(std::time::Duration::from_millis(5));
        cx.run_until_parked();
    }
}
