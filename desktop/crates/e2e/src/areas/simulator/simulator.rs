//! Swift's `simulatorScenario` and its pick, boot and settings checks, on a
//! Mac, against a stand-in `xcrun` the scenario writes and hands the app
//! (`OVERTERM_XCRUN`): nothing read while the column is hidden, the booted
//! device shown with its screenshots — an isolated run never opens Xcode's
//! frameworks, so never live —, Home grey without live input, a shut-down
//! device picked and booted by simctl's line, a refused boot said in simctl's
//! words, a setting one simctl line said in the note, Shut Down asked before
//! anything runs. Never the real simctl, never a device of the person's
//! (docs/scenarios/191-simulator.md).

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::{Drive, Given, Run, Scenario, System, View};

pub fn scenario() -> Scenario {
    Scenario::new(
        "The simulator shows the stand-in's booted device, boots another, and runs a setting",
        steps,
    )
    .only(&[System::Mac])
    .given(given)
}

const BOOTED: &str = "11111111-2222-3333-4444-555555555555";
const SHUT: &str = "99999999-8888-7777-6666-555555555555";
const REFUSES: &str = "77777777-6666-5555-4444-333333333333";

/// simctl as the stand-in answers it: what it was asked written down, the list
/// changed once the shut-down device is booted.
const SCRIPT: &str = r#"#!/bin/sh
here="$(dirname "$0")"
printf '%s\n' "$*" >> "$here/asked"
case "$*" in
  "simctl list devices --json")
    if [ -f "$here/booted" ]; then cat "$here/list-after"; else cat "$here/list"; fi; exit 0;;
  "simctl boot $SHUT") touch "$here/booted"; exit 0;;
  "simctl boot $REFUSES") echo 'Unable to boot the iOS 18.6 runtime: it is not installed' >&2; exit 148;;
  "simctl io "*" screenshot --type png "*)
    for last; do :; done
    cp "$here/shot.png" "$last"; exit 0;;
  "simctl io "*" screenshot --type "*)
    for last; do :; done
    cp "$here/shot.bmp" "$last"; exit 0;;
  "simctl launch "*"com.example.gone") echo 'Simulator device failed to launch com.example.gone.' >&2; echo 'more' >&2; exit 4;;
  simctl*) exit 0;;
esac
exit 64
"#;

fn list(shut_state: &str) -> String {
    format!(
        r#"{{"devices": {{
  "com.apple.CoreSimulator.SimRuntime.iOS-26-2": [
    {{"udid": "{BOOTED}", "name": "iPhone 17 Pro", "state": "Booted", "isAvailable": true}},
    {{"udid": "{SHUT}", "name": "iPhone 16e", "state": "{shut_state}", "isAvailable": true}}],
  "com.apple.CoreSimulator.SimRuntime.iOS-18-6": [
    {{"udid": "{REFUSES}", "name": "iPhone SE", "state": "Shutdown", "isAvailable": true}}]
}}}}"#
    )
}

/// A picture of 4 by 8 pixels, as `simctl io screenshot --type bmp` writes one.
fn bmp() -> Vec<u8> {
    let (width, height) = (4u32, 8u32);
    let pixels = width * height * 3;
    let mut bytes = b"BM".to_vec();
    bytes.extend((54 + pixels).to_le_bytes());
    bytes.extend([0u8; 4]);
    bytes.extend(54u32.to_le_bytes());
    bytes.extend(40u32.to_le_bytes());
    bytes.extend(width.to_le_bytes());
    bytes.extend(height.to_le_bytes());
    bytes.extend(1u16.to_le_bytes());
    bytes.extend(24u16.to_le_bytes());
    bytes.extend([0u8; 24]);
    bytes.extend(std::iter::repeat_n(0x80u8, pixels as usize));
    bytes
}

/// Three lines drawn by AppKit, a GitHub token on the first (1400×480 px).
const PICTURE: &[u8] = include_bytes!("../../../../simulator-kit/tests/pictures/secrets.png");

/// The camera's pictures this run kept: its simctl folder's `screenshots`.
fn kept(run: &mut Run<'_>) -> Vec<PathBuf> {
    let temporary = run.drive().platform().folders().path(overterm_platform::Folder::Temporary).to_owned();
    let folders = std::fs::read_dir(temporary).into_iter().flatten().flatten();
    let shots = folders.filter(|it| it.file_name().to_string_lossy().starts_with("simulator-"));
    shots
        .flat_map(|it| std::fs::read_dir(it.path().join("screenshots")).into_iter().flatten().flatten())
        .map(|it| it.path())
        .collect()
}

/// Where the stand-in writes what it was asked.
struct StandIn(PathBuf);

/// The checkout the tab goes to.
fn shop(stand_in: &StandIn) -> PathBuf {
    stand_in.0.parent().map(|it| it.join("work").join("shop")).unwrap_or_default()
}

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
    let script = SCRIPT.replace("$SHUT", SHUT).replace("$REFUSES", REFUSES);
    let program = folder.join("xcrun");
    std::fs::write(&program, script).map_err(made)?;
    executable(&program).map_err(made)?;
    std::fs::write(folder.join("list"), list("Shutdown")).map_err(made)?;
    std::fs::write(folder.join("list-after"), list("Booted")).map_err(made)?;
    std::fs::write(folder.join("shot.bmp"), bmp()).map_err(made)?;
    std::fs::write(folder.join("shot.png"), PICTURE).map_err(made)?;
    // A checkout with two payloads, and a dependency's that Push never offers.
    let shop = given.root().join("work").join("shop");
    for (file, payload) in [
        ("push/order.apns", r#"{"aps": {"alert": "Shipped"}, "Simulator Target Bundle": "com.example.shop"}"#),
        ("push/bare.apns", r#"{"aps": {"alert": "Hi"}}"#),
        ("node_modules/kit/x.apns", r#"{"aps": {}}"#),
    ] {
        let path = shop.join(file);
        std::fs::create_dir_all(path.parent().unwrap_or(&shop)).map_err(made)?;
        std::fs::write(path, payload).map_err(made)?;
    }
    std::fs::create_dir_all(shop.join(".git")).map_err(made)?;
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
    let view = run.view();
    let icon = view.find("icon.simulator").is_some();
    run.check("the window has the phone", icon, || view.to_string());
    // The tab goes to the checkout first, typed in its terminal.
    let checkout = shop(stand_in);
    run.drive().type_text(&format!("cd '{}'\r", checkout.display()));
    let moved = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        drive.view().all("pane").iter().any(|it| it.text.ends_with("shop"))
    });
    let view = run.view();
    run.check("the tab is in the checkout", moved, || view.to_string());
    run.drive().settle(Duration::from_millis(300));
    let early = stand_in.asked();
    run.check("nothing is read while the column is hidden", early.is_empty(), || early.join("\n"));

    let _ = run.drive().press("icon.simulator");
    let listed = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        text(&drive.view(), "simulator.device").starts_with("iPhone 17 Pro")
    });
    let view = run.view();
    run.check("the phone shows the simulator at the right, on the booted device", listed, || {
        view.to_string()
    });
    let rows = view.nodes().into_iter().filter(|it| it.id.starts_with("simulator.device.")).count();
    run.check("the picker lists the stand-in's three devices", rows == 3, || view.to_string());
    let screen = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        text(&drive.view(), "simulator.screen") == "screenshots"
    });
    let view = run.view();
    run.check("its screen arrives, as screenshots: an isolated run never opens Xcode's", screen, || {
        view.to_string()
    });
    let status = text(&view, "simulator.status");
    run.check("the screen says it takes no taps", status.contains("no taps"), || status.clone());
    let home = view.find("simulator.home").is_some_and(|it| it.is("disabled"));
    run.check("Home is grey without live input", home, || view.to_string());

    let camera = view.find("simulator.camera").is_some();
    run.check("the simulator's camera is there while its screen shows", camera, || view.to_string());
    let _ = run.drive().press("simulator.camera");
    let masked = run.eventually(Duration::from_secs(90), |drive: &mut dyn Drive| {
        text(&drive.view(), "simulator.shot").contains("1 region hidden · read by OCR")
            || text(&drive.view(), "simulator.note").starts_with("No screenshot was taken")
    });
    let view = run.view();
    let shot = text(&view, "simulator.shot");
    if shot.is_empty() {
        let note = text(&view, "simulator.note");
        let why = masked && note.contains("couldn't be read to mask it");
        run.check("where this Mac's OCR can't read, no picture is kept and why is said", why, || note.clone());
    } else {
        let named = shot.starts_with("iPhone 17 Pro ") && shot.contains(".png · ");
        run.check("the picture is kept masked, its token boxed by what OCR read, and says so", masked && named, || shot.clone());
        let files = kept(run);
        let boxed = files.iter().any(|it| std::fs::read(it).is_ok_and(|it| !it.is_empty() && it != PICTURE));
        run.check("…as a PNG in this run's own folder", boxed, || format!("{files:?}"));
        let _ = run.drive().press("simulator.cameraUnmasked");
        let plain = run.eventually(Duration::from_secs(30), |drive: &mut dyn Drive| {
            text(&drive.view(), "simulator.shot").ends_with("· Not masked")
        });
        let view = run.view();
        run.check("⌥-click: the screen as it shows, nothing boxed", plain, || view.to_string());
        let files = kept(run);
        let whole = files.iter().any(|it| std::fs::read(it).is_ok_and(|it| it == PICTURE));
        run.check("…kept beside the first", whole && files.len() == 2, || format!("{files:?}"));
    }

    let _ = run.drive().press(&format!("simulator.device.{SHUT}"));
    let booted = run.eventually(Duration::from_secs(10), |_| {
        stand_in.asked().iter().any(|it| it == &format!("simctl boot {SHUT}"))
    });
    run.check("a shut-down device picked is booted, by simctl's line", booted, || {
        stand_in.asked().join("\n")
    });
    let shown = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        let view = drive.view();
        text(&view, "simulator.device").starts_with("iPhone 16e")
            && text(&view, "simulator.screen") == "screenshots"
    });
    let view = run.view();
    run.check("…and shown once it is up, kept over the other booted one", shown, || {
        view.to_string()
    });

    let _ = run.drive().press(&format!("simulator.device.{REFUSES}"));
    let refused = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        text(&drive.view(), "simulator.note").contains("Couldn't boot iPhone SE: Unable to boot")
    });
    let view = run.view();
    run.check("a boot simctl refuses is said, in its words", refused, || view.to_string());
    let gone = view.find("simulator.booting").is_none();
    run.check("…and the column no longer says it is booting", gone, || view.to_string());

    let _ = run.drive().press(&format!("simulator.device.{SHUT}"));
    let _ = run.drive().press("simulator.setting.dark");
    let dark = format!("simctl ui {SHUT} appearance dark");
    let ran = run.eventually(Duration::from_secs(10), |_| stand_in.asked().contains(&dark));
    run.check("a setting is one simctl line on the device shown", ran, || {
        stand_in.asked().join("\n")
    });
    let said = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        text(&drive.view(), "simulator.note") == "iPhone 16e: dark appearance"
    });
    let view = run.view();
    run.check("…and what it did is said in the note line", said, || view.to_string());

    let _ = run.drive().press("simulator.ask.open-url");
    run.drive().type_text("not an address");
    let _ = run.drive().key("enter");
    let view = run.view();
    let why = text(&view, "simulator.asking.why");
    run.check("Open URL… says why a typed line isn't an address", !why.is_empty(), || view.to_string());
    let _ = run.drive().key("cmd-a");
    run.drive().type_text("localhost:3000");
    let _ = run.drive().key("enter");
    let opened = format!("simctl openurl {SHUT} http://localhost:3000");
    let ran = run.eventually(Duration::from_secs(10), |_| stand_in.asked().contains(&opened));
    run.check("…and an address typed bare opens as http, one simctl line", ran, || {
        stand_in.asked().join("\n")
    });
    let said = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        text(&drive.view(), "simulator.note") == "iPhone 16e: opened http://localhost:3000"
    });
    let view = run.view();
    run.check("…said in the note line", said, || view.to_string());

    let _ = run.drive().press("simulator.ask.launch");
    run.drive().type_text("com.example.shop");
    let _ = run.drive().key("enter");
    let launched = format!("simctl launch {SHUT} com.example.shop");
    let ran = run.eventually(Duration::from_secs(10), |_| stand_in.asked().contains(&launched));
    run.check("Launch App… is simctl's line on the device", ran, || stand_in.asked().join("\n"));
    let _ = run.drive().press("simulator.ask.terminate");
    let _ = run.drive().key("enter");
    let terminated = format!("simctl terminate {SHUT} com.example.shop");
    let ran = run.eventually(Duration::from_secs(10), |_| stand_in.asked().contains(&terminated));
    run.check("Terminate names the app launched last", ran, || stand_in.asked().join("\n"));
    let _ = run.drive().press("simulator.ask.launch");
    run.drive().type_text("com.example.gone");
    let _ = run.drive().key("enter");
    let refused = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        text(&drive.view(), "simulator.note")
            == "Couldn't launch com.example.gone: Simulator device failed to launch com.example.gone."
    });
    let view = run.view();
    run.check("a refusal is said in the note line, simctl's first line", refused, || {
        view.to_string()
    });

    let found = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        let view = drive.view();
        text(&view, "simulator.push.0") == "bare.apns" && text(&view, "simulator.push.1") == "order.apns"
    });
    let view = run.view();
    run.check("Push… finds the checkout's .apns files, not its dependencies'", found, || {
        view.to_string()
    });
    let pushes = |stand_in: &StandIn| stand_in.asked().into_iter().filter(|it| it.starts_with("simctl push")).count();
    let _ = run.drive().press("simulator.push.0");
    let view = run.view();
    let asks = text(&view, "simulator.asking") == "For which app?" && pushes(stand_in) == 0;
    run.check("a payload naming no app asks for the bundle identifier, and nothing is pushed", asks, || {
        view.to_string()
    });
    run.drive().type_text("com.example.shop");
    let _ = run.drive().key("enter");
    let bare = format!("simctl push {SHUT} com.example.shop {}", checkout.join("push/bare.apns").display());
    let named = format!("simctl push {SHUT} {}", checkout.join("push/order.apns").display());
    let ran = run.eventually(Duration::from_secs(10), |_| stand_in.asked().contains(&bare));
    run.check("…then one simctl line with the app named", ran, || stand_in.asked().join("\n"));
    let _ = run.drive().press("simulator.push.1");
    let ran = run.eventually(Duration::from_secs(10), |_| stand_in.asked().contains(&named));
    run.check("a payload naming its app is pushed without it on the line", ran, || {
        stand_in.asked().join("\n")
    });

    let _ = run.drive().press("simulator.setting.shutdown");
    run.drive().settle(Duration::from_millis(500));
    let asked = stand_in.asked();
    let quiet = !asked.iter().any(|it| it.contains("shutdown"));
    run.check("Shut Down is asked first: nothing runs before the answer", quiet, || {
        asked.join("\n")
    });

    let _ = run.drive().press("icon.simulator");
    run.drive().settle(Duration::from_millis(300));
    let before = stand_in.asked().len();
    run.drive().settle(Duration::from_secs(6));
    let after = stand_in.asked().len();
    run.check("the phone again shuts the column, and the reading with it", before == after, || {
        format!("{before} lines, then {after}")
    });
}
