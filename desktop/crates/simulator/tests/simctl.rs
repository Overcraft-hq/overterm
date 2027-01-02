//! `simctl` as Overterm runs it, against a stand-in `xcrun` of the test's
//! own: a script that writes down what it was asked and answers as simctl
//! would. Never the real simctl, never a device.
#![cfg(unix)]

use std::path::PathBuf;
use std::time::Duration;

use overterm_platform::process::warden::Guard;
use overterm_platform::process::{Cancel, Processes};
use overterm_platform::{App, Platform};
use overterm_simulator::list::Device;
use overterm_simulator::setting::{Reading, Setting};
use overterm_simulator::simctl::{self, Failure, Simctl};
use overterm_simulator::tools::{self, Control, Reply, ToolError};
use overterm_simulator::verbs::{Picture, Verb};
use serde_json::{Map, json};

const APP: App = App { id: "overterm.test.simulator", name: "Test", folder: "test-simulator" };

const BOOTED: &str = "11111111-2222-3333-4444-555555555555";
const SHUT: &str = "99999999-8888-7777-6666-555555555555";

const SCRIPT: &str = r#"#!/bin/sh
here=$(dirname "$0")
printf '%s|%s\n' "$*" "$(pwd -P)" >> "$here/asked"
case "$*" in
  "simctl list devices --json") cat "$here/list"; exit 0;;
  "simctl boot $BOOTED") echo 'Unable to boot device in current state: Booted' >&2; exit 149;;
  "simctl boot "*) echo 'An error was encountered processing the command' >&2; echo 'Invalid device' >&2; exit 148;;
  "simctl io "*" screenshot --type "*)
    for last; do :; done
    case "$*" in *"$SHUT"*) echo 'No devices are booted.' >&2; exit 1;; esac
    printf 'BM-pixels' > "$last"; exit 0;;
  "simctl ui "*" appearance") echo dark; exit 0;;
  "simctl launch "*"com.example.gone") echo 'Simulator device failed to launch com.example.gone.' >&2; echo 'more' >&2; exit 4;;
  "simctl erase "*) sleep 5; exit 0;;
  "simctl terminate "*) exit 3;;
  simctl*) exit 0;;
esac
echo "unknown: $*" >&2
exit 64
"#;

const LIST: &str = r#"{"devices": {
  "com.apple.CoreSimulator.SimRuntime.iOS-26-2": [
    {"udid": "11111111-2222-3333-4444-555555555555", "name": "iPhone 17 Pro", "state": "Booted", "isAvailable": true}],
  "com.apple.CoreSimulator.SimRuntime.iOS-18-6": [
    {"udid": "99999999-8888-7777-6666-555555555555", "name": "iPhone 16e", "state": "Shutdown", "isAvailable": true}]
}}"#;

struct World {
    folder: PathBuf,
    scratch: PathBuf,
    simctl: Simctl,
    platform: Platform,
    processes: Processes,
    _temporary: tempfile::TempDir,
}

impl World {
    fn new() -> World {
        use std::os::unix::fs::PermissionsExt;
        let temporary = tempfile::tempdir().unwrap();
        let folder = temporary.path().canonicalize().unwrap();
        let program = folder.join("xcrun");
        let script = SCRIPT.replace("$BOOTED", BOOTED).replace("$SHUT", SHUT);
        std::fs::write(&program, script).unwrap();
        std::fs::set_permissions(&program, PermissionsExt::from_mode(0o755)).unwrap();
        std::fs::write(folder.join("list"), LIST).unwrap();
        let scratch = folder.join("scratch");
        std::fs::create_dir(&scratch).unwrap();
        let platform = Platform::isolated(APP).unwrap();
        let processes = Processes::new(Guard::Nobody).unwrap();
        let simctl = Simctl::at(&processes, &program, platform.environment(), scratch.clone());
        World { folder, scratch, simctl, platform, processes, _temporary: temporary }
    }

    fn asked(&self) -> Vec<String> {
        let asked = std::fs::read_to_string(self.folder.join("asked")).unwrap_or_default();
        asked.lines().map(|it| it.split('|').next().unwrap().to_owned()).collect()
    }

    fn scratch_is_empty(&self) -> bool {
        std::fs::read_dir(&self.scratch).unwrap().next().is_none()
    }
}

fn cancel() -> Cancel {
    Cancel::new()
}

#[test]
fn the_list_is_read_from_what_simctl_prints() {
    let world = World::new();
    let devices = world.simctl.devices(&cancel());
    let udids: Vec<&str> = devices.iter().map(|it| it.udid.as_str()).collect();
    assert_eq!(udids, [BOOTED, SHUT]);
    assert_eq!(world.asked(), ["simctl list devices --json"]);
    let lines = std::fs::read_to_string(world.folder.join("asked")).unwrap();
    let scratch = world.scratch.to_string_lossy().into_owned();
    assert!(
        lines.trim_end().ends_with(&format!("|{scratch}")),
        "run in the scratch folder: {lines}"
    );
}

#[test]
fn a_boot_of_one_already_up_is_no_failure() {
    let world = World::new();
    assert_eq!(world.simctl.boot(BOOTED, &cancel()), Ok(()));
    assert_eq!(
        world.simctl.boot("00000000-0000-0000-0000-000000000000", &cancel()),
        Err(Failure::Refused(
            "An error was encountered processing the command\nInvalid device".to_owned()
        ))
    );
}

#[test]
fn a_screenshot_is_read_and_its_file_deleted() {
    let world = World::new();
    assert_eq!(
        world.simctl.screenshot(BOOTED, Picture::Bmp, &cancel()),
        Some(b"BM-pixels".to_vec())
    );
    assert_eq!(
        world.simctl.screenshot(BOOTED, Picture::Png, &cancel()),
        Some(b"BM-pixels".to_vec())
    );
    assert_eq!(world.simctl.screenshot(SHUT, Picture::Png, &cancel()), None, "shut down: none");
    assert!(world.scratch_is_empty(), "nothing left behind");
    let asked = world.asked();
    assert!(
        asked[0].starts_with(&format!("simctl io {BOOTED} screenshot --type bmp ")),
        "{asked:?}"
    );
    assert!(asked[1].contains("--type png"), "{asked:?}");
}

#[test]
fn verbs_settings_and_readings_are_one_line_each() {
    let world = World::new();
    let simctl = &world.simctl;
    assert_eq!(simctl.perform(&Verb::Launch("com.example.shop".into()), BOOTED, &cancel()), Ok(()));
    assert_eq!(
        simctl.perform(&Verb::Terminate("com.example.shop".into()), BOOTED, &cancel()),
        Err(Failure::Refused("simctl exited with 3".to_owned())),
        "a refusal with no words says how it ended"
    );
    assert_eq!(simctl.set_appearance(BOOTED, true, &cancel()), Ok(()));
    assert_eq!(simctl.apply(&Setting::StatusBarClear, BOOTED, &cancel()), Ok(()));
    assert_eq!(simctl.read(Reading::Appearance, BOOTED, &cancel()).as_deref(), Some("dark\n"));
    assert_eq!(
        world.asked(),
        [
            format!("simctl launch {BOOTED} com.example.shop"),
            format!("simctl terminate {BOOTED} com.example.shop"),
            format!("simctl ui {BOOTED} appearance dark"),
            format!("simctl status_bar {BOOTED} clear"),
            format!("simctl ui {BOOTED} appearance"),
        ]
    );
}

#[test]
fn a_run_past_its_time_is_stopped_and_said() {
    let world = World::new();
    let arguments: Vec<String> =
        ["simctl", "erase", SHUT].iter().map(|it| (*it).to_owned()).collect();
    let ended = world.simctl.run(&arguments, Duration::from_millis(300), &[0], &cancel());
    assert_eq!(ended, Err(Failure::TimedOut(Duration::from_millis(300))));
    let stopped = Cancel::new();
    stopped.cancel();
    assert_eq!(
        world.simctl.run(&arguments, Duration::from_secs(10), &[0], &stopped),
        Err(Failure::Cancelled)
    );
}

#[test]
fn the_tools_reach_the_device_through_it() {
    let world = World::new();
    let call = |name: &str, arguments: serde_json::Value| {
        let arguments: Map<_, _> = arguments.as_object().unwrap().clone();
        tools::call(name, &arguments, &world.simctl, None)
    };
    assert_eq!(
        call("sim_launch", json!({"bundle_id": "com.example.gone"})),
        Err(ToolError::Result(
            "Couldn't launch com.example.gone: Simulator device failed to launch com.example.gone."
                .to_owned()
        ))
    );
    assert_eq!(
        call("sim_open_url", json!({"url": "localhost:3000"})),
        Ok(Reply::Text("Opened http://localhost:3000 on iPhone 17 Pro — iOS 26.2.".to_owned()))
    );
    assert!(
        matches!(call("sim_screenshot", json!({})), Ok(Reply::Screenshot(Device { udid, .. })) if udid == BOOTED)
    );
    assert_eq!(
        Control::run(
            &world.simctl,
            &["simctl".into(), "ui".into(), BOOTED.into(), "appearance".into(), "light".into()]
        ),
        None
    );
}

#[test]
fn an_isolated_run_finds_no_simctl() {
    let world = World::new();
    assert!(Simctl::find(&world.processes, &world.platform, world.scratch.clone()).is_none());
}

#[test]
fn an_isolated_run_finds_only_the_stand_in_it_was_handed() {
    let world = World::new();
    let root = world.folder.join("run");
    std::fs::create_dir(&root).unwrap();
    let program = world.folder.join("xcrun");
    let handed = [(simctl::STAND_IN, program.as_os_str())];
    let platform = Platform::isolated_handed(APP, &root, &handed).unwrap();
    let found = Simctl::find(&world.processes, &platform, world.scratch.clone());
    if cfg!(target_os = "macos") {
        let devices = found.expect("the stand-in").devices(&Cancel::new());
        assert_eq!(devices.iter().map(|it| it.udid.as_str()).collect::<Vec<_>>(), [BOOTED, SHUT]);
    } else {
        assert!(found.is_none(), "no simctl off the Mac");
    }
    let relative = [(simctl::STAND_IN, std::ffi::OsStr::new("xcrun"))];
    let platform = Platform::isolated_handed(APP, &root, &relative).unwrap();
    assert!(Simctl::find(&world.processes, &platform, world.scratch.clone()).is_none());
}

#[test]
fn the_developer_folder_is_one_that_is_there() {
    use std::os::unix::fs::PermissionsExt;
    let world = World::new();
    let select = |prints: &str| {
        let program = world.folder.join("xcode-select");
        std::fs::write(&program, format!("#!/bin/sh\necho '{prints}'\n")).unwrap();
        std::fs::set_permissions(&program, PermissionsExt::from_mode(0o755)).unwrap();
        simctl::developer_directory(
            &world.processes,
            &program,
            world.platform.environment(),
            &cancel(),
        )
    };
    let here = world.folder.to_string_lossy().into_owned();
    assert_eq!(select(&here), Some(world.folder.clone()));
    assert_eq!(select("/nonexistent/Xcode.app/Contents/Developer"), None);
    assert_eq!(select("relative/path"), None);
}

#[test]
fn an_apps_identifier_is_read_from_its_info_plist() {
    use std::os::unix::fs::PermissionsExt;
    let world = World::new();
    let program = world.folder.join("plutil");
    // The stand-in prints what `-extract … raw` prints: the value, or an
    // error for a key that isn't there.
    let script = "#!/bin/sh\nprintf '%s\\n' \"$*\" >> \"$(dirname \"$0\")/asked\"\ncase \"$6\" in\n  */Shop.app/Info.plist) echo com.example.shop;;\n  */Odd.app/Info.plist) echo '--all';;\n  *) echo 'No value at that key path' >&2; exit 1;;\nesac\n";
    std::fs::write(&program, script).unwrap();
    std::fs::set_permissions(&program, PermissionsExt::from_mode(0o755)).unwrap();
    let read = |app: &str| {
        let app = world.folder.join(app);
        simctl::bundle_identifier(
            &world.processes,
            &program,
            world.platform.environment(),
            &app,
            &cancel(),
        )
    };
    assert_eq!(read("Shop.app").as_deref(), Some("com.example.shop"));
    assert_eq!(read("Odd.app"), None, "never one that reads as an option");
    assert_eq!(read("Bare.app"), None);
    let shop = world.folder.join("Shop.app/Info.plist").to_string_lossy().into_owned();
    assert_eq!(world.asked()[0], format!("-extract CFBundleIdentifier raw -o - {shop}"));
}
