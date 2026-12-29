//! The `sim_` tools as the bridge serves them, against a stand-in `xcrun`
//! that writes down what it was asked: never the real simctl, never a device.
#![cfg(unix)]

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use overterm_bridge::{Feature, Reply, Trial};
use overterm_platform::App;
use overterm_platform::Platform;
use overterm_platform::process::Processes;
use overterm_platform::process::warden::Guard;
use overterm_simulator::simctl::Simctl;
use overterm_simulator::tools;
use overterm_simulator_view::{AgentWishes, NO_PICTURE, agent_feature};
use serde_json::json;

const APP: App =
    App { id: "overterm.test.simulator-view", name: "Test", folder: "test-simulator-view" };
const BOOTED: &str = "11111111-2222-3333-4444-555555555555";

const SCRIPT: &str = r#"#!/bin/sh
here=$(dirname "$0")
printf '%s\n' "$*" >> "$here/asked"
case "$*" in
  "simctl list devices --json") cat "$here/list"; exit 0;;
  simctl*) exit 0;;
esac
exit 64
"#;

const LIST: &str = r#"{"devices": {"com.apple.CoreSimulator.SimRuntime.iOS-26-2": [
  {"udid": "11111111-2222-3333-4444-555555555555", "name": "iPhone 17 Pro", "state": "Booted", "isAvailable": true}]}}"#;

struct World {
    folder: PathBuf,
    _temporary: tempfile::TempDir,
}

impl World {
    fn new() -> (World, Simctl) {
        use std::os::unix::fs::PermissionsExt as _;
        let temporary = tempfile::tempdir().unwrap();
        let folder = temporary.path().canonicalize().unwrap();
        let program = folder.join("xcrun");
        std::fs::write(&program, SCRIPT).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::write(folder.join("list"), LIST).unwrap();
        let scratch = folder.join("scratch");
        std::fs::create_dir(&scratch).unwrap();
        let platform = Platform::isolated(APP).unwrap();
        let processes = Processes::new(Guard::Nobody).unwrap();
        let simctl = Simctl::at(&processes, &program, platform.environment(), scratch);
        (World { folder, _temporary: temporary }, simctl)
    }

    fn asked(&self) -> Vec<String> {
        let text = std::fs::read_to_string(self.folder.join("asked")).unwrap_or_default();
        text.lines().map(str::to_owned).collect()
    }
}

fn feature(simctl: Simctl, on: Arc<AtomicBool>) -> Feature {
    agent_feature(Some(simctl), move || AgentWishes { is_on: on.load(Ordering::Relaxed) })
        .expect("a feature where there is simctl")
}

#[test]
fn there_is_no_feature_without_simctl() {
    assert!(agent_feature(None, || AgentWishes { is_on: true }).is_none());
}

#[test]
fn the_devices_are_listed_and_a_screenshot_never_leaves_unmasked() {
    let (world, simctl) = World::new();
    let trial =
        Trial::new(vec![feature(simctl, Arc::new(AtomicBool::new(true)))], |_| Reply::No).unwrap();
    let listed = trial.call("sim_devices", json!({})).unwrap();
    assert!(listed.contains(&format!("* {BOOTED}  iPhone 17 Pro — iOS 26.2  booted")), "{listed}");
    assert!(listed.contains("sim_tap and sim_type are off"), "{listed}");
    assert_eq!(trial.call("sim_screenshot", json!({})), Err(NO_PICTURE.to_owned()));
    assert!(world.asked().iter().all(|it| !it.contains("screenshot")), "{:?}", world.asked());
}

#[test]
fn an_acting_tool_asks_first_and_runs_only_at_a_yes() {
    let (world, simctl) = World::new();
    let yes = Arc::new(AtomicBool::new(false));
    let answer = yes.clone();
    let reply = move |_: &overterm_bridge::Request| {
        if answer.load(Ordering::Relaxed) { Reply::Yes(String::new()) } else { Reply::No }
    };
    let trial = Trial::new(vec![feature(simctl, Arc::new(AtomicBool::new(true)))], reply).unwrap();
    let opened = format!("simctl openurl {BOOTED} https://example.com/a");
    let refused = trial.call("sim_open_url", json!({"url": "https://example.com/a"}));
    assert!(refused.is_err(), "{refused:?}");
    assert!(!world.asked().contains(&opened), "nothing ran at a no");
    yes.store(true, Ordering::Relaxed);
    let done = trial.call("sim_open_url", json!({"url": "https://example.com/a"}));
    assert_eq!(done, Ok("Opened https://example.com/a on iPhone 17 Pro — iOS 26.2.".to_owned()));
    assert!(world.asked().contains(&opened));
    let file = trial.call("sim_open_url", json!({"url": "file:///etc/passwd"}));
    assert!(file.is_err(), "a file: address is refused before anybody is asked");
}

#[test]
fn launch_asks_nobody_and_tap_is_refused_while_nothing_is_live() {
    let (world, simctl) = World::new();
    let trial =
        Trial::new(vec![feature(simctl, Arc::new(AtomicBool::new(true)))], |_| Reply::No).unwrap();
    let launched = trial.call("sim_launch", json!({"bundle_id": "com.example.shop"}));
    assert_eq!(launched, Ok("Launched com.example.shop on iPhone 17 Pro — iOS 26.2.".to_owned()));
    assert!(world.asked().contains(&format!("simctl launch {BOOTED} com.example.shop")));
    let tapped = trial.call("sim_tap", json!({"x": 0.5, "y": 0.5})).unwrap_err();
    assert!(tapped.contains(tools::LIVE_REFUSAL), "{tapped}");
}

#[test]
fn off_in_settings_no_tool_runs() {
    let (world, simctl) = World::new();
    let trial =
        Trial::new(vec![feature(simctl, Arc::new(AtomicBool::new(false)))], |_| Reply::No).unwrap();
    let said = trial.call("sim_devices", json!({})).unwrap_err();
    assert!(said.contains("simulator"), "{said}");
    assert!(world.asked().is_empty());
}
