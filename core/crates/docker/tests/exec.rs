//! A container's files through the engine — listed by `exec`, asked about,
//! read and written through tar archives, and what changed — against the
//! fake engine on its own socket (TCP on Windows), never the person's.

use futures::executor::block_on;
use overterm_docker::endpoint::Endpoint;
use overterm_docker::engine::Engine;
use overterm_docker::exec::Change;
use overterm_docker::fake::{FakeContainer, FakeEngine};
use overterm_docker::files::Kind;
use overterm_docker::tar;
use overterm_net::Net;

struct Fake {
    engine: FakeEngine,
    _folder: Option<tempfile::TempDir>,
}

#[cfg(unix)]
fn fake(containers: Vec<FakeContainer>) -> Fake {
    let folder = tempfile::tempdir().expect("a folder");
    let engine = FakeEngine::unix(&folder.path().join("docker.sock"), containers).expect("a fake");
    Fake { engine, _folder: Some(folder) }
}

#[cfg(not(unix))]
fn fake(containers: Vec<FakeContainer>) -> Fake {
    let engine = FakeEngine::tcp(containers).expect("a fake");
    Fake { engine, _folder: None }
}

fn engine(fake: &Fake) -> Engine {
    let host = fake.engine.host();
    let endpoint =
        Endpoint { address: Endpoint::address_of(&host), context: None, source: "test".into() };
    Engine::new(&Net::new().expect("a network"), endpoint)
}

fn web() -> FakeContainer {
    let mut web = FakeContainer::new("w1", "web", "nginx")
        .file("/etc/nginx/nginx.conf", "worker_processes 1;\n")
        .file("/etc/hosts", "127.0.0.1 localhost\n");
    web.changes = vec![("/etc/nginx".into(), 0), ("/tmp/cache".into(), 1)];
    web
}

#[test]
fn a_folder_is_listed_through_exec() {
    let fake = fake(vec![web()]);
    let engine = engine(&fake);
    let entries = block_on(engine.list_folder("w1", "/etc")).unwrap();
    let names: Vec<(&str, Kind, Option<i64>)> =
        entries.iter().map(|it| (it.name.as_str(), it.kind, it.size)).collect();
    assert_eq!(names, [("nginx", Kind::Folder, None), ("hosts", Kind::File, Some(20))]);
    let gone = block_on(engine.list_folder("w1", "/nope")).unwrap_err();
    assert_eq!(gone.message, "No such folder: /nope");
    let requests = fake.engine.requests();
    assert!(
        requests.iter().any(|it| it.method == "POST" && it.path.ends_with("/containers/w1/exec"))
    );
}

#[test]
fn an_image_without_a_shell_is_said_plainly() {
    let mut bare = FakeContainer::new("b1", "bare", "distroless");
    bare.has_shell = false;
    let fake = fake(vec![bare]);
    let error = block_on(engine(&fake).list_folder("b1", "/")).unwrap_err();
    assert_eq!(error.message, "This image has no shell: its folders can't be listed.");
}

#[test]
fn a_file_is_asked_about_read_and_written() {
    let fake = fake(vec![web()]);
    let engine = engine(&fake);
    let stat = block_on(engine.path_stat("w1", "/etc/nginx")).unwrap();
    assert!(stat.is_directory() && stat.name == "nginx");
    let stat = block_on(engine.path_stat("w1", "/etc/hosts")).unwrap();
    assert!(!stat.is_directory() && stat.size == 20);
    let missing = block_on(engine.path_stat("w1", "/etc/missing")).unwrap_err();
    assert_eq!((missing.status, missing.message.as_str()), (404, "/etc/missing isn't there."));
    let entry = block_on(engine.read_entry("w1", "/etc/nginx/nginx.conf")).unwrap();
    assert_eq!(entry.data, b"worker_processes 1;\n");
    let archive = tar::archive("index.html", b"<h1>hi</h1>", 0o644, 0, 0, 0).unwrap();
    block_on(engine.put_archive("w1", "/etc/nginx", archive)).unwrap();
    let names: Vec<String> = block_on(engine.list_folder("w1", "/etc/nginx"))
        .unwrap()
        .into_iter()
        .map(|it| it.name)
        .collect();
    assert_eq!(names, ["index.html", "nginx.conf"]);
    // A read-only engine refuses the write before sending it.
    engine.set_write_refusal(Some("Read-only.".into()));
    let archive = tar::archive("x", b"x", 0o644, 0, 0, 0).unwrap();
    let refused = block_on(engine.put_archive("w1", "/etc", archive)).unwrap_err();
    assert_eq!(refused.message, "Read-only.");
    assert!(block_on(engine.list_folder("w1", "/etc")).is_ok(), "a listing is a read");
}

#[test]
fn what_changed_since_it_started() {
    let fake = fake(vec![web(), FakeContainer::new("c1", "calm", "alpine")]);
    let engine = engine(&fake);
    let changes = block_on(engine.changes("w1")).unwrap();
    let marks: Vec<(&str, &str)> = changes.iter().map(|it| (it.path.as_str(), it.mark())).collect();
    assert_eq!(marks, [("/etc/nginx", "C"), ("/tmp/cache", "A")]);
    assert_eq!(block_on(engine.changes("c1")).unwrap(), Vec::<Change>::new());
}

#[test]
fn a_copy_in_takes_folders_whole_and_leaves_what_cant_go() {
    let here = tempfile::tempdir().unwrap();
    let site = here.path().join("site");
    std::fs::create_dir_all(site.join("css")).unwrap();
    std::fs::write(site.join("index.html"), "<h1>hi</h1>").unwrap();
    std::fs::write(site.join("css/main.css"), "body{}").unwrap();
    std::fs::write(site.join(".DS_Store"), "x").unwrap();
    std::fs::write(here.path().join("notes.txt"), "n").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink("../../etc/passwd", site.join("escape")).unwrap();
    let picked = [site.clone(), here.path().join("notes.txt")];
    let plan = overterm_docker::copy_in::plan(&picked).unwrap();
    let names: Vec<&str> = plan.items.iter().map(|it| it.item.name.as_str()).collect();
    assert_eq!(names, ["site/", "site/css/", "site/css/main.css", "site/index.html", "notes.txt"]);
    assert_eq!(plan.tops, ["site", "notes.txt"]);
    #[cfg(unix)]
    assert_eq!(plan.skipped, ["site/escape"]);
    let archive = overterm_docker::copy_in::archive(&plan).unwrap();
    let read: Vec<(String, Vec<u8>)> =
        tar::entries(&archive).into_iter().map(|it| (it.header.name, it.data)).collect();
    assert!(read.contains(&("site/index.html".into(), b"<h1>hi</h1>".to_vec())), "{read:?}");
    // Into the fake: the folder there, with what it holds.
    let fake = fake(vec![web()]);
    let engine = engine(&fake);
    block_on(engine.put_archive("w1", "/", archive)).unwrap();
    let css = block_on(engine.list_folder("w1", "/site/css")).unwrap();
    assert_eq!(css.iter().map(|it| it.name.as_str()).collect::<Vec<_>>(), ["main.css"]);
    let twice = overterm_docker::copy_in::plan(&[site.clone(), site]).unwrap_err();
    assert_eq!(twice, "Two of the items are named “site”: copy them one at a time.");
}
