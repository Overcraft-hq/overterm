//! The app's side of an update, against a stand-in for GitHub on 127.0.0.1 —
//! never GitHub. The download and its checks are `overterm-update`'s own tests.

use std::ffi::OsStr;
use std::io::{BufRead as _, BufReader, Write as _};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;

use gpui::{Entity, TestAppContext};
use overterm_platform::openers::{Offered, Opener};
use overterm_settings::value::Value;
use overterm_update::channel::Asset;
use serde_json::json;

use super::*;
use crate::settings::Settings;

/// Answers every request with `status` and `body`, and keeps what was asked.
struct StandIn {
    port: u16,
    asked: Arc<Mutex<Vec<String>>>,
}

impl StandIn {
    fn start(status: u16, body: String) -> StandIn {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let asked = Arc::new(Mutex::new(Vec::new()));
        let log = asked.clone();
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                answer(stream, status, &body, &log);
            }
        });
        StandIn { port, asked }
    }

    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }
}

fn answer(mut stream: TcpStream, status: u16, body: &str, log: &Mutex<Vec<String>>) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() {
        return;
    }
    log.lock().unwrap().push(line.split(' ').nth(1).unwrap_or("").to_owned());
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header).is_err() || header.trim().is_empty() {
            break;
        }
    }
    let head = format!(
        "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body.as_bytes());
}

fn release(version: &str, assets: serde_json::Value) -> serde_json::Value {
    json!({
        "tag_name": format!("preview-v{version}"),
        "prerelease": true,
        "html_url": format!("https://example.invalid/{version}"),
        "assets": assets,
    })
}

fn deb(version: &str) -> serde_json::Value {
    let name = format!("overterm_{version}_amd64.deb");
    json!([{"name": name, "browser_download_url": "https://example.invalid/d", "size": 3}])
}

fn newer() -> String {
    json!([release("9.0.0-preview.1", deb("9.0.0~preview.1"))]).to_string()
}

/// RFC 8032's first test key: any key will do, nothing is downloaded here.
const KEY: &str = "11qYAYKxCrfVS/7TyWQHOg7hcvPapiMlrwIaaPcHURo=";

struct Stage {
    platform: Platform,
    settings: Entity<Settings>,
    updates: Entity<Updates>,
}

fn stage(asks: Asks, kind: Kind, has_key: bool, cx: &mut TestAppContext) -> Stage {
    cx.executor().allow_parking();
    let launch = crate::isolated();
    let platform = launch.platform.clone();
    let key = has_key.then(|| PublicKey::from_base64(KEY)).flatten();
    let installed = Installed {
        kind: Some(kind),
        arch: Some(Arch::X86_64),
        appimage: None,
        copy: Copy { has_key, is_cask: false },
    };
    let (settings, updates) = cx.update(|cx| {
        let settings = Settings::open(&platform, cx);
        let updates =
            Updates::made(&platform, &launch.processes, &settings, asks, key, installed, cx);
        (settings, updates)
    });
    Stage { platform, settings, updates }
}

fn state(stage: &Stage, cx: &mut TestAppContext) -> State {
    stage.updates.read_with(cx, |it, _| it.state().clone())
}

/// Until the check or the download is answered.
fn settle(stage: &Stage, cx: &mut TestAppContext) -> State {
    for _ in 0..500 {
        cx.run_until_parked();
        let state = state(stage, cx);
        if !matches!(state, State::Checking | State::Downloading(_)) {
            return state;
        }
        thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("no answer")
}

fn verbs(stage: &Stage, cx: &mut TestAppContext) -> Vec<Verb> {
    let buttons = stage.updates.read_with(cx, |it, _| it.state().buttons(it.copy()));
    buttons.into_iter().map(|it| it.verb).collect()
}

fn said(stage: &Stage, cx: &mut TestAppContext) -> String {
    stage.updates.read_with(cx, |it, _| it.state().said(current(), it.copy()))
}

fn chip(cx: &mut TestAppContext) -> Option<String> {
    cx.update(|cx| overterm_window::notice(cx).map(|it| it.words.to_string()))
}

#[gpui::test]
fn a_newer_release_is_said_and_offered_not_installed(cx: &mut TestAppContext) {
    let list = json!([
        release("9.0.0-preview.1", deb("9.0.0~preview.1")),
        release("0.0.1-preview.1", deb("0.0.1~preview.1")),
    ]);
    let server = StandIn::start(200, list.to_string());
    let stage = stage(Asks::StandIn(server.port), Kind::Deb, true, cx);
    stage.updates.update(cx, |it, cx| it.check(cx));
    let State::Available(offer) = settle(&stage, cx) else { panic!("available") };
    assert_eq!(offer.release.version, "9.0.0-preview.1");
    assert_eq!(server.asked(), ["/repos/Overcraft-hq/overterm/releases?per_page=30"]);
    assert_eq!(verbs(&stage, cx), [Verb::Download, Verb::Page]);
    // Said in the strip, nothing downloaded.
    assert_eq!(chip(cx).as_deref(), Some("Overterm Preview 9.0.0-preview.1"));
    let downloads = stage.platform.folders().path(Folder::Downloads).to_owned();
    assert!(std::fs::read_dir(&downloads).map_or(true, |mut it| it.next().is_none()));
    // When it was asked is kept.
    let last = crate::first::recall(&stage.platform, LAST_CHECK);
    assert!(last.and_then(|it| it.as_u64()).is_some());
}

#[gpui::test]
fn without_a_key_only_the_page(cx: &mut TestAppContext) {
    let server = StandIn::start(200, newer());
    let stage = stage(Asks::StandIn(server.port), Kind::Deb, false, cx);
    stage.updates.update(cx, |it, cx| it.check(cx));
    assert!(matches!(settle(&stage, cx), State::Available(_)));
    assert_eq!(verbs(&stage, cx), [Verb::Page]);
    assert!(said(&stage, cx).contains("can't check"));
    // A download asked anyway is refused before anything is fetched.
    stage.updates.update(cx, |it, cx| it.download(cx));
    let State::Failed(why) = settle(&stage, cx) else { panic!("refused") };
    assert!(why.contains("can't check"), "{why}");
    assert_eq!(server.asked().len(), 1);
}

#[gpui::test]
fn none_newer_no_file_and_a_failure(cx: &mut TestAppContext) {
    let server = StandIn::start(200, json!([release("0.0.0", deb("0.0.0"))]).to_string());
    let same = stage(Asks::StandIn(server.port), Kind::Deb, true, cx);
    same.updates.update(cx, |it, cx| it.check(cx));
    assert_eq!(settle(&same, cx), State::UpToDate);
    assert_eq!(chip(cx), None);

    let server = StandIn::start(200, newer());
    let windows = stage(Asks::StandIn(server.port), Kind::Setup, true, cx);
    windows.updates.update(cx, |it, cx| it.check(cx));
    assert!(matches!(settle(&windows, cx), State::NoFile(_)));
    assert_eq!(verbs(&windows, cx), [Verb::Page]);

    let server = StandIn::start(500, String::new());
    let broken = stage(Asks::StandIn(server.port), Kind::Deb, true, cx);
    broken.updates.update(cx, |it, cx| it.check(cx));
    let State::Failed(why) = settle(&broken, cx) else { panic!("failed") };
    assert_eq!(why, "Updates couldn't be checked: GitHub answered 500.");
    assert_eq!(verbs(&broken, cx), [Verb::Check]);
    assert_eq!(chip(cx), None);
}

#[gpui::test]
fn an_isolated_run_asks_nobody(cx: &mut TestAppContext) {
    let stage = stage(Asks::Nobody, Kind::Deb, true, cx);
    stage.updates.update(cx, |it, cx| it.check_if_due(cx));
    assert_eq!(state(&stage, cx), State::Idle);
    stage.updates.update(cx, |it, cx| it.check(cx));
    assert!(matches!(settle(&stage, cx), State::Failed(_)));
    assert_eq!(Asks::of(&stage.platform), Asks::Nobody);
    let root = tempfile::tempdir().unwrap();
    let handed = [(STAND_IN, OsStr::new("4567"))];
    let platform = Platform::isolated_handed(crate::APP, root.path(), &handed).unwrap();
    assert_eq!(Asks::of(&platform), Asks::StandIn(4567));
}

#[gpui::test]
fn once_a_day_and_only_when_set(cx: &mut TestAppContext) {
    let server = StandIn::start(200, newer());
    let stage = stage(Asks::StandIn(server.port), Kind::Deb, true, cx);
    let off = Some(Value::Bool(false));
    stage.settings.update(cx, |it, cx| it.set(CHECK_DAILY, off, cx));
    cx.run_until_parked();
    assert!(!stage.settings.read_with(cx, |it, _| it.is_on(CHECK_DAILY)));
    stage.updates.update(cx, |it, cx| it.check_if_due(cx));
    assert_eq!(state(&stage, cx), State::Idle);
    stage.settings.update(cx, |it, cx| it.set(CHECK_DAILY, None, cx));
    cx.run_until_parked();
    stage.updates.update(cx, |it, cx| it.check_if_due(cx));
    assert!(matches!(settle(&stage, cx), State::Available(_)));
    // The same day again: not asked.
    stage.updates.update(cx, |it, cx| it.set(State::Idle, cx));
    stage.updates.update(cx, |it, cx| it.check_if_due(cx));
    assert_eq!(state(&stage, cx), State::Idle);
    assert_eq!(server.asked().len(), 1);
}

fn offer(kind: Kind, name: &str) -> Offer {
    let asset =
        Asset { name: name.into(), url: "https://example.invalid/f".into(), size: 1, digest: None };
    let release = Published {
        tag: "preview-v9.0.0-preview.1".into(),
        version: "9.0.0-preview.1".into(),
        page: None,
        assets: vec![asset.clone()],
    };
    Offer { release, asset, kind }
}

fn ready(stage: &Stage, kind: Kind, file: &Path, cx: &mut TestAppContext) {
    let name = file.file_name().unwrap().to_string_lossy().into_owned();
    let ready = State::Ready { offer: offer(kind, &name), plan: install::plan(kind, file) };
    stage.updates.update(cx, |it, cx| it.set(ready, cx));
}

fn press_install(stage: &Stage, cx: &mut TestAppContext) {
    let window = cx.add_empty_window();
    window.update(|window, cx| stage.updates.update(cx, |it, cx| it.install(window, cx)));
}

/// What follows a checked file, each only on the press.
#[gpui::test]
fn each_plan_on_its_press(cx: &mut TestAppContext) {
    let stage = stage(Asks::Nobody, Kind::Setup, true, cx);
    let downloads = stage.platform.folders().make(Folder::Downloads).unwrap();
    let setup = downloads.join("Overterm-9-x64-setup.exe");
    std::fs::write(&setup, b"x").unwrap();
    ready(&stage, Kind::Setup, &setup, cx);
    assert!(stage.updates.read_with(cx, |it, _| it.at_quit().is_none()));
    press_install(&stage, cx);
    let at_quit = stage.updates.read_with(cx, |it, _| it.at_quit().cloned());
    assert_eq!(at_quit, Some(install::plan(Kind::Setup, &setup)));
    assert!(matches!(state(&stage, cx), State::Done { .. }));
    assert!(said(&stage, cx).ends_with("is installed as Overterm Preview quits."));

    // A disk image: opened by what opens it, here the run's own.
    let dmg = downloads.join("Overterm-Preview-9-arm64.dmg");
    std::fs::write(&dmg, b"x").unwrap();
    let id = "com.apple.DiskImageMounter";
    let place = PathBuf::from("/System/DiskImageMounter.app");
    let opener = Opener { id: id.into(), name: "DiskImageMounter".into(), place };
    let offered = Offered { all: vec![opener], default: Some(id.into()) };
    stage.platform.openers().install(offered);
    ready(&stage, Kind::Dmg, &dmg, cx);
    assert!(stage.platform.openers().opened().is_empty());
    press_install(&stage, cx);
    assert_eq!(stage.platform.openers().opened(), [(dmg, id.to_owned())]);
    let said = said(&stage, cx);
    assert!(said.starts_with("Opened Overterm-Preview-9-arm64.dmg: quit"), "{said}");
}

#[cfg(unix)]
#[gpui::test]
fn an_appimage_put_in_place_on_the_press(cx: &mut TestAppContext) {
    let stage = stage(Asks::Nobody, Kind::AppImage, true, cx);
    let apps = stage.platform.folders().make(Folder::Home).unwrap().join("Apps");
    std::fs::create_dir_all(&apps).unwrap();
    let running = apps.join("Overterm.AppImage");
    let new = apps.join("Overterm-9-x86_64.AppImage");
    std::fs::write(&running, b"old").unwrap();
    std::fs::write(&new, b"new").unwrap();
    stage.updates.update(cx, |it, _| it.installed.appimage = Some(running.clone()));
    ready(&stage, Kind::AppImage, &new, cx);
    // Nothing until the press.
    assert_eq!(std::fs::read(&running).unwrap(), b"old");
    press_install(&stage, cx);
    assert_eq!(std::fs::read(&running).unwrap(), b"new");
    assert!(!new.exists());
    assert!(said(&stage, cx).ends_with("quit and open it again to use it."));
}

const NEWS: &str = "# Changelog\n\n## 0.0.0 — 2027-01-02\n\n- The newest\n\n## 0.0.0-preview.2 — 2027-01-01\n\n- Skipped\n\n## 0.0.0-preview.1 — 2026-12-31\n\n- Old\n";

fn launched(stage: &Stage, launch: Launch, cx: &mut TestAppContext) {
    stage.updates.update(cx, |it, cx| {
        it.changelog = NEWS;
        it.note_launch(&launch, cx);
    });
}

#[gpui::test]
fn whats_new_after_an_update_until_put_away(cx: &mut TestAppContext) {
    let stage = stage(Asks::Nobody, Kind::Deb, true, cx);
    launched(&stage, Launch::Fresh, cx);
    assert_eq!(chip(cx), None, "a fresh install: none");
    let from = Some("0.0.0-preview.1".to_owned());
    launched(&stage, Launch::Upgraded { from }, cx);
    assert_eq!(chip(cx).as_deref(), Some("What’s new in 0.0.0"));
    // Every version since, the one skipped too.
    let changes = stage.updates.read_with(cx, |it, _| it.changes());
    let versions: Vec<_> = changes.iter().map(|it| it.version.as_str()).collect();
    assert_eq!(versions, ["0.0.0", "0.0.0-preview.2"]);
    // Neither opened nor put away: there again at the next start.
    launched(&stage, Launch::Same, cx);
    assert_eq!(chip(cx).as_deref(), Some("What’s new in 0.0.0"));
    // An update found takes its place, and gives it back.
    let found = State::Available(offer(Kind::Deb, "overterm_9_amd64.deb"));
    stage.updates.update(cx, |it, cx| it.set(found, cx));
    assert_eq!(chip(cx).as_deref(), Some("Overterm Preview 9.0.0-preview.1"));
    stage.updates.update(cx, |it, cx| it.set(State::UpToDate, cx));
    assert_eq!(chip(cx).as_deref(), Some("What’s new in 0.0.0"));
    // Put away: not again for this version.
    stage.updates.update(cx, |it, cx| it.dismiss_whats_new(cx));
    assert_eq!(chip(cx), None);
    launched(&stage, Launch::Same, cx);
    assert_eq!(chip(cx), None);
    let seen = crate::first::recall(&stage.platform, WHATS_NEW_SEEN_KEY);
    assert_eq!(seen, Some(json!("0.0.0")));
}

#[gpui::test]
fn whats_new_switched_off_or_from_before_the_keys(cx: &mut TestAppContext) {
    let stage = stage(Asks::Nobody, Kind::Deb, true, cx);
    stage.settings.update(cx, |it, cx| it.set(WHATS_NEW, Some(Value::Bool(false)), cx));
    cx.run_until_parked();
    launched(&stage, Launch::Upgraded { from: Some("0.0.0-preview.1".into()) }, cx);
    assert_eq!(chip(cx), None);
    stage.settings.update(cx, |it, cx| it.set(WHATS_NEW, None, cx));
    cx.run_until_parked();
    let other = self::stage(Asks::Nobody, Kind::Deb, true, cx);
    launched(&other, Launch::Upgraded { from: None }, cx);
    assert_eq!(chip(cx).as_deref(), Some("What’s new in 0.0.0"));
    // None remembered: this version's alone.
    let changes = other.updates.read_with(cx, |it, _| it.changes());
    assert_eq!(changes.len(), 1);
}
