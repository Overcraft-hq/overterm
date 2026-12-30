//! Swift's `simulatorAgentScenario`, on a Mac, against a stand-in `xcrun` the
//! scenario writes and hands the app (`OVERTERM_XCRUN`): the `sim_` tools an
//! agent's pane is offered — never tap and type while no simulator takes
//! input, which an isolated run's never does —, `sim_devices`, a screenshot
//! that leaves masked by what the Mac's OCR reads on it (or none, and why,
//! where it can't read), the tools gone when Settings turns them off, and the
//! column's Ask Agent opening the window's sheet with the device and its
//! screenshot kept. Never the real simctl, never a device of the person's
//! (docs/scenarios/191-simulator.md).

use std::io::{Read as _, Write as _};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;
use std::time::Duration;

use overterm_platform::Folder;
use serde_json::{Value, json};

use crate::{Drive, Given, Run, Scenario, System, View};

pub fn scenario() -> Scenario {
    Scenario::new(
        "An agent's pane lists, screenshots and launches on the stand-in's simulator; Ask Agent hands it over",
        steps,
    )
    .only(&[System::Mac])
    .given(given)
}

const BOOTED: &str = "11111111-2222-3333-4444-555555555555";
const SHUT: &str = "99999999-8888-7777-6666-555555555555";
const LONG: Duration = Duration::from_secs(20);

/// Three lines drawn by AppKit, a GitHub token on the first (1400×480 px).
const PICTURE: &[u8] = include_bytes!("../../../../simulator-kit/tests/pictures/secrets.png");

const SCRIPT: &str = r#"#!/bin/sh
here="$(dirname "$0")"
printf '%s\n' "$*" >> "$here/asked"
case "$*" in
  "simctl list devices --json") cat "$here/list"; exit 0;;
  "simctl io "*" screenshot --type "*)
    for last; do :; done
    cp "$here/shot.png" "$last"; exit 0;;
  simctl*) exit 0;;
esac
exit 64
"#;

fn list() -> String {
    format!(
        r#"{{"devices": {{"com.apple.CoreSimulator.SimRuntime.iOS-26-2": [
  {{"udid": "{BOOTED}", "name": "iPhone 17 Pro", "state": "Booted", "isAvailable": true}},
  {{"udid": "{SHUT}", "name": "iPhone 16e", "state": "Shutdown", "isAvailable": true}}]}}}}"#
    )
}

/// Where the stand-in writes what it was asked.
struct StandIn(PathBuf);

impl StandIn {
    fn asked(&self) -> Vec<String> {
        std::fs::read_to_string(self.0.join("asked"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }
}

fn given(given: &mut Given) -> Result<(), String> {
    let folder = given.root().join("xcrun-stand-in");
    let made = |error: std::io::Error| format!("the stand-in: {error}");
    std::fs::create_dir_all(&folder).map_err(made)?;
    let program = folder.join("xcrun");
    std::fs::write(&program, SCRIPT).map_err(made)?;
    executable(&program).map_err(made)?;
    std::fs::write(folder.join("list"), list()).map_err(made)?;
    std::fs::write(folder.join("shot.png"), PICTURE).map_err(made)?;
    given.hand("OVERTERM_XCRUN", program.into_os_string())?;
    given.keep(StandIn(folder));
    Ok(())
}

#[cfg(unix)]
fn executable(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
}

#[cfg(not(unix))]
fn executable(_: &Path) -> std::io::Result<()> {
    Ok(())
}

fn text(view: &View, id: &str) -> String {
    view.find(id).map(|it| it.text.clone()).unwrap_or_default()
}

fn steps(run: &mut Run<'_>) {
    let Some(stand_in) = run.fake::<StandIn>() else {
        return run.check("its stand-in is there", false, String::new);
    };
    let home = run.drive().platform().folders().path(Folder::Home).to_owned();
    run.drive().type_text("env >making; mv making made\r");
    let made = home.join("made");
    let is_there = run.eventually(LONG, |_| made.exists());
    let agent = Agent::of(&std::fs::read_to_string(&made).unwrap_or_default());
    run.check("a tab to ask from", is_there && agent.is_some(), String::new);
    let Some(agent) = agent else { return };

    let offered = agent.tools();
    let sims = ["sim_devices", "sim_screenshot", "sim_open_url", "sim_launch", "sim_terminate", "sim_appearance"];
    let all = sims.iter().all(|name| offered.iter().any(|it| it == name));
    run.check("agents are offered the simulator's tools", all, || offered.join(" "));
    let no_input = !offered.iter().any(|it| it == "sim_tap" || it == "sim_type");
    run.check("…but not tap and type while no simulator takes input", no_input, || {
        offered.join(" ")
    });

    let listed = answer(run, agent.calls("sim_devices", json!({})));
    let marked = listed.contains(&format!("* {BOOTED}  iPhone 17 Pro — iOS 26.2  booted"))
        && listed.contains("iPhone 16e");
    run.check("sim_devices lists the Mac's simulators, the booted one marked", marked, || {
        listed.clone()
    });

    let shot = agent.calls_whole("sim_screenshot", json!({}));
    let shot = if run.eventually(Duration::from_secs(90), |_| shot.is_finished()) {
        shot.join().unwrap_or_default()
    } else {
        Value::Null
    };
    let parts = shot["result"]["content"].as_array().cloned().unwrap_or_default();
    let said: String = parts.iter().filter_map(|it| it["text"].as_str()).collect();
    let image = parts.iter().find(|it| it["type"] == "image");
    let picture = image.and_then(|it| it["data"].as_str()).map(decoded).unwrap_or_default();
    match image {
        Some(_) => {
            let masked = said.starts_with("iPhone 17 Pro — iOS 26.2, 1400×480 px. 1 region hidden · read by OCR")
                && !picture.is_empty()
                && picture != PICTURE;
            run.check("sim_screenshot is a picture of the booted device, its token boxed", masked, || {
                said.clone()
            });
        }
        None => {
            let why = said.starts_with("No screenshot left Overterm");
            run.check("where this Mac's OCR can't read, sim_screenshot gives no picture and says why", why, || {
                said.clone()
            });
        }
    }

    let launched = answer(run, agent.calls("sim_launch", json!({"bundle_id": "com.example.shop"})));
    let ran = stand_in.asked().contains(&format!("simctl launch {BOOTED} com.example.shop"));
    run.check("sim_launch is simctl's line on the booted device", ran && launched.starts_with("Launched"), || {
        format!("{launched}\n{}", stand_in.asked().join("\n"))
    });

    // The window's simulator, and its Ask Agent.
    let view = run.view();
    let icon = view.find("icon.simulator").is_some();
    run.check("the window has a simulator", icon, || view.to_string());
    let _ = run.drive().press("icon.simulator");
    let shown = run.eventually(LONG, |drive: &mut dyn Drive| {
        drive.view().find("simulator.askAgent").is_some()
    });
    let view = run.view();
    run.check("the simulator's toolbar has Ask Agent, a device being booted", shown, || {
        view.to_string()
    });
    let _ = run.drive().press("simulator.askAgent");
    let opened = run.eventually(Duration::from_secs(90), |drive: &mut dyn Drive| {
        drive.view().find("sheet").is_some()
    });
    let view = run.view();
    run.check("Ask Agent opens the sheet", opened, || view.to_string());
    let asked = text(&view, "simulator.asked");
    let names = asked.contains("Simulator: iPhone 17 Pro") && asked.contains("OS: iOS 26.2");
    run.check("it names the device and its OS", names, || asked.clone());
    let kept = asked.lines().find_map(|it| it.strip_prefix("Screenshot: ")).map(PathBuf::from);
    let shot = kept.as_ref().is_some_and(|it| it.is_file()) || asked.contains("No screenshot: ");
    run.check("…with its screenshot kept, or why not", shot, || asked.clone());
    let _ = run.drive().key("escape");

    let asked = stand_in.asked();
    let theirs = asked.iter().all(|it| {
        it == "simctl list devices --json"
            || it.starts_with(&format!("simctl io {BOOTED} screenshot --type "))
            || it == &format!("simctl launch {BOOTED} com.example.shop")
            // The Device menu's readings of the device shown.
            || (it.starts_with(&format!("simctl ui {BOOTED} ")) && it.split(' ').count() == 4)
    });
    run.check("no simctl ran but the stand-in's reads and the agent's one launch", theirs, || {
        asked.join("\n")
    });

    // Off in Settings: the tools go.
    let folder = run.drive().platform().folders().path(Folder::Settings).to_owned();
    let _ = std::fs::create_dir_all(&folder);
    let _ = std::fs::write(
        folder.join("settings.json"),
        json!({"browser.simulatorAgentAccess": false}).to_string(),
    );
    // A security setting changed in the file waits for the person's Keep.
    let held = run.eventually(LONG, |drive: &mut dyn Drive| {
        text(&drive.view(), "question").contains("Security settings")
    });
    if held {
        let view = run.view();
        let keep = view.find("question").and_then(|it| it.children.iter().find(|it| it.text == "Keep"));
        if let Some(keep) = keep.map(|it| it.id.clone()) {
            let _ = run.drive().press(&keep);
        }
    }
    let gone = run.eventually(LONG, |_| !agent.tools().iter().any(|it| it.starts_with("sim_")));
    run.check("off in Settings, no sim_ tool is listed", gone, || agent.tools().join(" "));
}

fn decoded(data: &str) -> Vec<u8> {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.decode(data).unwrap_or_default()
}

/// What a tool said, the app let run meanwhile.
fn answer(run: &mut Run<'_>, call: JoinHandle<String>) -> String {
    if run.eventually(LONG, |_| call.is_finished()) {
        call.join().unwrap_or_default()
    } else {
        "no answer".into()
    }
}

/// An agent as the bridge knows it: by its pane's address and key.
#[derive(Clone)]
struct Agent {
    address: String,
    key: String,
}

impl Agent {
    fn of(environment: &str) -> Option<Self> {
        let named = |name: &str| {
            let mut lines = environment.lines();
            lines.find_map(|it| it.strip_prefix(name)?.strip_prefix('=')).map(str::to_owned)
        };
        Some(Self { address: named("OVERTERM_MCP_URL")?, key: named("OVERTERM_MCP_TOKEN")? })
    }

    fn asks(&self, method: &str, params: &Value) -> Option<Value> {
        let (host, path) = self.address.strip_prefix("http://")?.split_once('/')?;
        let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
        let body = body.to_string();
        let mut stream = TcpStream::connect(host).ok()?;
        stream.set_read_timeout(Some(Duration::from_secs(120))).ok()?;
        let (key, length) = (&self.key, body.len());
        write!(
            stream,
            "POST /{path} HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {key}\r\nContent-Length: {length}\r\n\r\n{body}"
        )
        .ok()?;
        let mut back = String::new();
        let _ = stream.read_to_string(&mut back);
        serde_json::from_str(back.split_once("\r\n\r\n")?.1).ok()
    }

    fn tools(&self) -> Vec<String> {
        let said = self.asks("tools/list", &json!({})).unwrap_or_default();
        let tools = said["result"]["tools"].as_array().cloned().unwrap_or_default();
        tools.iter().filter_map(|it| it["name"].as_str().map(str::to_owned)).collect()
    }

    /// The whole answer, on a thread of its own.
    fn calls_whole(&self, tool: &'static str, arguments: Value) -> JoinHandle<Value> {
        let agent = self.clone();
        std::thread::spawn(move || {
            let params = json!({"name": tool, "arguments": arguments});
            agent.asks("tools/call", &params).unwrap_or_default()
        })
    }

    /// Its text, on a thread of its own.
    fn calls(&self, tool: &'static str, arguments: Value) -> JoinHandle<String> {
        let agent = self.clone();
        std::thread::spawn(move || {
            let params = json!({"name": tool, "arguments": arguments});
            let said = agent.asks("tools/call", &params).unwrap_or_default();
            let parts = said["result"]["content"].as_array().cloned().unwrap_or_default();
            parts.iter().filter_map(|it| it["text"].as_str()).collect()
        })
    }
}
