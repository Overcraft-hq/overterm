//! A new worktree beside the main checkout.

use futures::executor::block_on;
use gpui::TestAppContext;
use overterm_terraform::marked::Marked;

use super::support::{Desk, S3};

const LOCK: &str =
    "provider \"registry.terraform.io/hashicorp/acme\" {\n  version = \"1.0.0\"\n}\n";
const GIT: &str = "module \"a\" {\n  source = \"git::https://git.acme.test/a.git\"\n}\n";

/// The main one has all of these initialised but `envs/prod`.
fn desk() -> Option<(Desk, std::path::PathBuf)> {
    let desk = Desk::with_terraform()?;
    let new = desk.top.with_file_name("shop-wt");
    std::fs::create_dir_all(new.join(".git")).unwrap();
    let both = |path: &str, text: &str| {
        desk.has(path, text);
        desk.has(&format!("../shop-wt/{path}"), text);
    };
    both("modules/net/main.tf", "");
    for root in ["envs/dev", "envs/prod", "envs/git", "envs/hcp", "envs/other", "envs/own"] {
        both(&format!("{root}/.terraform.lock.hcl"), LOCK);
        both(&format!("{root}/main.tf"), S3);
        if root != "envs/prod" {
            desk.has(&format!("{root}/.terraform/modules/modules.json"), "{}");
        }
    }
    both("envs/git/main.tf", &[S3, GIT].concat());
    both("envs/hcp/main.tf", "terraform {\n  cloud {}\n}\n");
    desk.has("../shop-wt/envs/other/.terraform.lock.hcl", &LOCK.replace("1.0.0", "6.6.6"));
    desk.has("../shop-wt/envs/own/.terraform/modules/modules.json", "{}");
    Some((desk, new))
}

/// What there is of it already in the main checkout, and nothing else.
#[gpui::test]
fn its_roots_are_ready_for_validate(cx: &mut TestAppContext) {
    let Some((desk, new)) = desk() else { return };
    let app = cx.update(|cx| desk.app(Some(Marked::default()), cx));
    let prepare = || app.read_with(cx, |it, _| it.prepare(new.clone(), desk.top.clone()));
    let it = prepare();
    assert_eq!(block_on(it.begins).unwrap(), ["envs/dev"]);
    let lacks = block_on(it.lacks).unwrap();
    assert_eq!(lacks.len(), 2, "{lacks:?}");
    assert!(lacks[0].starts_with("envs/git isn’t initialised here: the module git::"), "{lacks:?}");
    assert!(lacks[1].starts_with("envs/other") && lacks[1].contains("hashicorp/acme"), "{lacks:?}");
    let calls = || {
        let calls = std::fs::read_dir(desk.bin.join("calls")).unwrap();
        let calls = calls.map(|it| std::fs::read_to_string(it.unwrap().path()).unwrap());
        calls.filter(|it| it.contains("argument init\n")).collect::<Vec<_>>()
    };
    let there = calls();
    assert_eq!(there.len(), 1);
    assert!(there[0].contains("argument -backend=false\n"), "{}", there[0]);
    let folder = std::path::Path::new("shop-wt").join("envs").join("dev");
    assert!(there[0].contains(folder.to_str().unwrap()), "{}", there[0]);

    desk.says("init.exit", "1");
    desk.says("init.stderr", "Error: no such host\n");
    let lacks = block_on(prepare().lacks).unwrap();
    assert_eq!(lacks[2], "envs/dev isn’t ready for validate. No such host.");
}

#[gpui::test]
fn off_prepares_nothing(cx: &mut TestAppContext) {
    let Some((desk, new)) = desk() else { return };
    let app = cx.update(|cx| desk.app(Some(Marked::default()), cx));
    app.update(cx, |it, cx| it.set(crate::Known::default(), cx));
    let it = app.read_with(cx, |it, _| it.prepare(new.clone(), desk.top.clone()));
    assert!(block_on(it.lacks).is_err(), "nobody waits");
    assert!(!desk.bin.join("calls").exists());
}
