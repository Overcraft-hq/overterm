//! The simulator's pure halves against what Swift answers
//! (`Tests/Answers/simulator`, written by `SimulatorAnswerTests`).

use std::cell::RefCell;

use overterm_answers::{load, text};
use overterm_simulator::agent::{self, UrlCheck};
use overterm_simulator::geometry::{self, Point, Rect, Size};
use overterm_simulator::list::{self, Device};
use overterm_simulator::setting::{
    self, ContentSize, PrivacyAction, PrivacyService, Reading, Setting, UiState,
};
use overterm_simulator::tools::{self, Control, Reply, Screen, ToolError};
use overterm_simulator::verbs::{self, Verb};
use overterm_simulator::{mirror, push};
use serde_json::{Map, Value, json};

fn said(device: &Device) -> Value {
    json!({
        "udid": device.udid, "name": device.name, "runtime": device.runtime,
        "isBooted": device.is_booted, "label": device.label(),
    })
}

fn device(value: &Value) -> Device {
    Device {
        udid: text(value, "udid").to_owned(),
        name: text(value, "name").to_owned(),
        runtime: text(value, "runtime").to_owned(),
        is_booted: value["isBooted"].as_bool().unwrap(),
    }
}

fn places(value: f64, count: usize) -> String {
    format!("{value:.count$}")
}

/// Each case's text, garbled 64 times, read without a panic: what is read
/// comes from outside (a program's output, what a person typed).
fn garbled<T>(answers: &overterm_answers::Answers, read: impl Fn(&str) -> T) {
    for case in answers.cases() {
        let Some(text) = case.input.as_str() else { continue };
        for seed in 0..64 {
            read(&overterm_answers::garble(text, seed));
        }
    }
}

fn number(value: &Value) -> f64 {
    value.as_f64().unwrap()
}

#[test]
fn the_list() {
    let answers = load("simulator", "devices");
    answers.check(|input| {
        json!(
            list::devices(input.as_str().unwrap().as_bytes()).iter().map(said).collect::<Vec<_>>()
        )
    });
    garbled(&answers, |it| list::devices(it.as_bytes()));
    load("simulator", "runtime-name")
        .check(|input| json!(list::runtime_name(input.as_str().unwrap())));
    load("simulator", "shown").check(|input| {
        let devices: Vec<Device> =
            input["devices"].as_array().unwrap().iter().map(device).collect();
        json!(
            list::shown(&devices, input["picked"].as_str(), input["booting"].as_str())
                .map(|it| &it.udid)
        )
    });
}

#[test]
fn the_verbs() {
    load("simulator", "verbs").check(|input| {
        let (udid, value) = (text(input, "udid"), text(input, "value").to_owned());
        let verb = match text(input, "verb") {
            "appearance" => return json!({"arguments": verbs::appearance(udid, value == "dark")}),
            "openURL" => Verb::OpenUrl(value),
            "install" => Verb::Install(value),
            "launch" => Verb::Launch(value),
            "terminate" => Verb::Terminate(value),
            other => panic!("{other}"),
        };
        json!({"arguments": verb.arguments(udid), "failure": verb.failure()})
    });
    load("simulator", "openable-url")
        .check(|input| json!(verbs::openable_url(input.as_str().unwrap())));
    load("simulator", "boot-failure")
        .check(|input| json!(mirror::boot_failure(text(input, "name"), text(input, "said"))));
    load("simulator", "open-tip").check(|input| json!(mirror::open_tip(input.as_bool().unwrap())));
}

fn setting_of(input: &Value) -> Setting {
    let bundle = input["bundle"].as_str().map(str::to_owned);
    match text(input, "setting") {
        "appearance" => Setting::Appearance { dark: input["dark"].as_bool().unwrap() },
        "increaseContrast" => Setting::IncreaseContrast(input["on"].as_bool().unwrap()),
        "statusBarOverride" => Setting::StatusBarOverride,
        "statusBarClear" => Setting::StatusBarClear,
        "push" => Setting::Push { file: text(input, "file").to_owned(), bundle },
        "locationClear" => Setting::LocationClear,
        "shutdown" => Setting::Shutdown,
        "erase" => Setting::Erase,
        "contentSize" => Setting::ContentSize(ContentSize::from_raw(text(input, "size")).unwrap()),
        "location" => Setting::Location {
            latitude: number(&input["latitude"]),
            longitude: number(&input["longitude"]),
        },
        "privacy" => Setting::Privacy {
            action: PrivacyAction::from_raw(text(input, "action")).unwrap(),
            service: PrivacyService::from_raw(text(input, "service")).unwrap(),
            bundle,
        },
        other => panic!("{other}"),
    }
}

#[test]
fn the_settings() {
    load("simulator", "settings").check(|input| {
        let setting = setting_of(input);
        json!({
            "arguments": setting.arguments(text(input, "udid")), "done": setting.done("iPhone 17 Pro"),
            "failure": setting.failure(), "timeout": setting.timeout().as_secs(),
            "needsBooted": setting.needs_booted(), "changesDevices": setting.changes_devices(),
            "changesUI": setting.changes_ui(),
        })
    });
    load("simulator", "words").check(|input| {
        if let Some(size) = input["contentSize"].as_str() {
            return json!(ContentSize::from_raw(size).unwrap().title());
        }
        if let Some(action) = input["privacyAction"].as_str() {
            let action = PrivacyAction::from_raw(action).unwrap();
            return json!({"title": action.title(), "needsBundle": action.needs_bundle()});
        }
        let reading =
            Reading::ALL.into_iter().find(|it| it.raw() == text(input, "reading")).unwrap();
        json!(reading.arguments("11111111-2222-3333-4444-555555555555"))
    });
    load("simulator", "ui-value").check(|input| json!(setting::value(input.as_str().unwrap())));
    load("simulator", "ui-state").check(|input| {
        let mut state = UiState::default();
        state.set(Reading::Appearance, input["appearance"].as_str());
        state.set(Reading::ContentSize, input["contentSize"].as_str());
        state.set(Reading::IncreaseContrast, input["increaseContrast"].as_str());
        json!({
            "appearance": state.appearance, "contentSize": state.content_size,
            "increaseContrast": state.increase_contrast, "isDark": state.is_dark(),
            "size": state.size().map(ContentSize::raw), "contrast": state.contrast(),
        })
    });
    load("simulator", "first-line")
        .check(|input| json!(setting::first_line(input.as_str().unwrap())));
    load("simulator", "bundle-identifier")
        .check(|input| json!(setting::bundle_identifier(input.as_str().unwrap())));
    let coordinates = load("simulator", "coordinate");
    coordinates.check(|input| {
        json!(setting::coordinate(input.as_str().unwrap()).map(|(latitude, longitude)| json!({
            "latitude": setting::degrees(latitude), "longitude": setting::degrees(longitude),
        })))
    });
    garbled(&coordinates, setting::coordinate);
    load("simulator", "degrees").check(|input| json!(setting::degrees(number(input))));
    let payloads = load("simulator", "push-target");
    garbled(&payloads, |it| push::target_bundle(it.as_bytes()));
    payloads.check(|input| match push::target_bundle(input.as_str().unwrap().as_bytes()) {
        Ok(bundle) => json!({"bundle": bundle}),
        Err(problem) => json!({"problem": problem.said()}),
    });
}

#[test]
fn what_an_agent_hands() {
    load("simulator", "agent-udid").check(|input| json!(agent::is_udid(input.as_str().unwrap())));
    load("simulator", "agent-bundle")
        .check(|input| json!(agent::bundle_id(input.as_str().unwrap())));
    let urls = load("simulator", "agent-url");
    garbled(&urls, agent::url);
    urls.check(|input| match agent::url(input.as_str().unwrap()) {
        UrlCheck::Open(url) => json!({"open": url}),
        UrlCheck::Refused(why) => json!({"refused": why}),
    });
    load("simulator", "agent-ratio").check(|input| {
        let value: Value = serde_json::from_str(input.as_str().unwrap()).unwrap();
        json!(agent::ratio(&value).map(|it| places(it, 6)))
    });
    load("simulator", "strokes").check(|input| match agent::strokes(input.as_str().unwrap()) {
        Ok(strokes) => {
            json!(strokes.iter().map(|it| json!([it.code, it.shift])).collect::<Vec<_>>())
        }
        Err(why) => json!({"refused": why}),
    });
}

fn rect(value: &Value) -> Rect {
    let parts: Vec<f64> = value.as_array().unwrap().iter().map(number).collect();
    Rect { x: parts[0], y: parts[1], width: parts[2], height: parts[3] }
}

#[test]
fn the_geometry() {
    load("simulator", "click-ratio").check(|input| {
        let point = Point { x: number(&input["point"][0]), y: number(&input["point"][1]) };
        let flipped = input["flipped"].as_bool().unwrap();
        json!(
            geometry::ratio(point, rect(&input["picture"]), flipped)
                .map(|it| json!({"x": places(it.x, 6), "y": places(it.y, 6)}))
        )
    });
    load("simulator", "layout").check(|input| {
        let natural = Size { width: number(&input["natural"][0]), height: number(&input["natural"][1]) };
        let laid = geometry::layout(natural, rect(&input["bounds"]), number(&input["thickness"]));
        let said = |it: Rect| json!([places(it.x, 3), places(it.y, 3), places(it.width, 3), places(it.height, 3)]);
        json!(laid.map(|it| json!({"screen": said(it.screen), "body": said(it.body), "radius": places(it.radius, 3)})))
    });
    load("simulator", "legacy-input")
        .check(|input| json!(geometry::suppresses_legacy_input(input.as_str())));
}

/// A `simctl` that runs nothing: devices listed, every line written down.
struct FakeControl {
    devices: Vec<Device>,
    refusal: Option<String>,
    ran: RefCell<Vec<Vec<String>>>,
}

impl Control for FakeControl {
    fn devices(&self) -> Vec<Device> {
        self.devices.clone()
    }

    fn run(&self, arguments: &[String]) -> Option<String> {
        self.ran.borrow_mut().push(arguments.to_vec());
        self.refusal.clone()
    }
}

/// A pane that takes input, or doesn't: what it was sent.
struct FakeScreen {
    shown: Option<Device>,
    takes_input: bool,
    taps: RefCell<Vec<Point>>,
    typed: RefCell<Vec<agent::Stroke>>,
}

impl Screen for FakeScreen {
    fn shown(&self) -> Option<Device> {
        self.shown.clone()
    }

    fn takes_input(&self) -> bool {
        self.takes_input
    }

    fn tap(&self, at: Point) -> bool {
        self.takes_input && {
            self.taps.borrow_mut().push(at);
            true
        }
    }

    fn type_keys(&self, strokes: &[agent::Stroke]) -> bool {
        self.takes_input && {
            self.typed.borrow_mut().extend_from_slice(strokes);
            true
        }
    }
}

fn devices(list: &str) -> Vec<Device> {
    let make = |udid: &str, name: &str, runtime: &str, is_booted| Device {
        udid: udid.to_owned(),
        name: name.to_owned(),
        runtime: runtime.to_owned(),
        is_booted,
    };
    let booted = make("11111111-2222-3333-4444-555555555555", "iPhone 17 Pro", "iOS 26.2", true);
    let other = make("AAAAAAAA-BBBB-CCCC-DDDD-EEEEEEEEEEEE", "iPad Air", "iOS 26.2", true);
    let shut = make("99999999-8888-7777-6666-555555555555", "iPhone 16e", "iOS 18.6", false);
    match list {
        "three" => vec![booted, other, shut],
        "shut" => vec![shut],
        "none" => vec![],
        other => panic!("{other}"),
    }
}

#[test]
fn the_calls() {
    load("simulator", "calls").check(|input| {
        let listed = devices(text(input, "devices"));
        let shown = input["shown"].as_str().and_then(|udid| listed.iter().find(|it| it.udid == udid)).cloned();
        let control = FakeControl {
            devices: listed,
            refusal: input["refusal"].as_str().map(str::to_owned),
            ran: RefCell::default(),
        };
        let screen = FakeScreen {
            shown,
            takes_input: input["takesInput"].as_bool().unwrap(),
            taps: RefCell::default(),
            typed: RefCell::default(),
        };
        let arguments = input["arguments"].as_object().cloned().unwrap_or_else(Map::new);
        let (kind, said) = match tools::call(text(input, "tool"), &arguments, &control, Some(&screen)) {
            Ok(Reply::Text(text)) => ("text", text),
            Ok(Reply::Screenshot(device)) => ("screenshot", device.udid),
            Err(ToolError::Arguments(text)) => ("arguments", text),
            Err(ToolError::Result(text)) => ("result", text),
        };
        json!({
            "kind": kind, "text": said, "ran": control.ran.take(),
            "taps": screen.taps.take().iter().map(|it| [places(it.x, 6), places(it.y, 6)]).collect::<Vec<_>>(),
            "typed": screen.typed.take().iter().map(|it| json!([it.code, it.shift])).collect::<Vec<_>>(),
        })
    });
    load("simulator", "said").check(|input| match input.as_str().unwrap() {
        "instructions" => json!(tools::INSTRUCTIONS),
        "noneBooted" => json!(tools::NONE_BOOTED),
        "liveRefusal" => json!(tools::LIVE_REFUSAL),
        "refusedSchemes" => json!(agent::REFUSED_SCHEMES),
        other => panic!("{other}"),
    });
}

/// The tools, against what Swift's bridge lists.
#[test]
fn every_tool_is_the_one_that_swift_has() {
    let ours: Vec<_> = tools::definitions().iter().map(|it| it.described()).collect();
    let swift = load("bridge", "tools");
    let theirs: Vec<_> = swift
        .cases()
        .iter()
        .map(|it| &it.answer)
        .filter(|it| it["name"].as_str().is_some_and(|name| name.starts_with("sim_")))
        .collect();
    assert_eq!(theirs.len(), 8);
    for tool in &theirs {
        let own = ours.iter().find(|own| own["name"] == tool["name"]);
        assert_eq!(own, Some(*tool));
    }
    assert_eq!(ours.len(), theirs.len(), "and no other");
    let live: Vec<_> = tools::definitions()
        .into_iter()
        .filter(|it| it.only_while_live)
        .map(|it| it.name)
        .collect();
    assert_eq!(live, ["sim_tap", "sim_type"]);
}
