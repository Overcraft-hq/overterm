//! The agents' `sim_` tools (Swift's `SimulatorMCP`): how the bridge lists
//! them — held to Swift's (`Tests/Answers/bridge/tools.jsonl`) — and their
//! calls, over a `simctl` and a pane the desktop hands in ([`Control`],
//! [`Screen`]).
//!
//! Reads — the devices, a screenshot — and `simctl`'s own verbs on a booted
//! device; taps and keys only while the pane's window shows the simulator
//! live. Agents never boot, erase or install: a booted device or nothing.
//! Whom the bridge asks first is in the tool's [`Does`]: `sim_launch` and
//! `sim_appearance` change only what the simulator shows, and are among the
//! bridge's `UNASKED`.

use serde_json::{Map, Value, json};

use crate::agent::{self, Stroke, UrlCheck};
use crate::geometry::Point;
use crate::list::Device;
use crate::verbs::{self, Verb};

/// What a tool does, as the bridge's annotations say it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Does {
    /// Reads only, within the app and this computer.
    Reads,
    /// Changes only what the simulator shows, and asks nobody (the bridge's
    /// `UNASKED`).
    Shows,
    /// Takes away what may not come back: an app's state, ended.
    Destroys,
    /// Acts on the device's apps, which may reach anywhere.
    ActsOutside,
}

impl Does {
    /// `readOnlyHint`, `destructiveHint`, `openWorldHint`.
    pub fn hints(self) -> (bool, bool, bool) {
        match self {
            Does::Reads => (true, false, false),
            Does::Shows => (false, false, false),
            Does::Destroys => (false, true, false),
            Does::ActsOutside => (false, true, true),
        }
    }
}

/// One tool.
#[derive(Clone, Debug, PartialEq)]
pub struct Definition {
    pub name: &'static str,
    pub description: &'static str,
    pub schema: Value,
    pub does: Does,
    /// Listed only while a window's simulator takes taps and keys.
    pub only_while_live: bool,
}

impl Definition {
    /// As `tools/list` gives it.
    pub fn described(&self) -> Value {
        let (read_only, destructive, open_world) = self.does.hints();
        json!({
            "name": self.name, "description": self.description, "inputSchema": self.schema,
            "annotations": {
                "readOnlyHint": read_only, "destructiveHint": destructive, "openWorldHint": open_world,
            },
        })
    }
}

const DEVICE: &str = "A booted simulator's UDID from sim_devices. Optional: the one the column shows, else the first booted.";
const BUNDLE: &str = "Reverse-DNS, like com.example.shop.";

/// Every simulator tool, in the order Swift lists them.
pub fn definitions() -> Vec<Definition> {
    let device = json!({"description": DEVICE, "type": "string"});
    let bundle = json!({"description": BUNDLE, "type": "string"});
    let tool = |name, description, schema, does, only_while_live| Definition {
        name,
        description,
        schema,
        does,
        only_while_live,
    };
    vec![
        tool(
            "sim_devices",
            "This Mac's iOS simulators: UDID, name, OS and whether booted; * marks the one the tools act on by default.",
            json!({"properties": {}, "required": [], "type": "object"}),
            Does::Reads,
            false,
        ),
        tool(
            "sim_screenshot",
            "A booted simulator's screen as a PNG at its own resolution. Text that looks secret (token shapes, the tab's secret env values) is boxed out, read by OCR — it may miss some; the reply says how many regions and the picture's size.",
            json!({"properties": {"device": device}, "required": [], "type": "object"}),
            Does::Reads,
            false,
        ),
        tool(
            "sim_open_url",
            "Open an address on a booted simulator: https://… in its Safari, or an app's own scheme (a deep link, myapp://orders/1). Never file:, javascript: or data:.",
            json!({"properties": {"device": device, "url": {"description": "The address, with its scheme; localhost:3000 opens as http.", "type": "string"}}, "required": ["url"], "type": "object"}),
            Does::ActsOutside,
            false,
        ),
        tool(
            "sim_launch",
            "Launch an app installed on a booted simulator, by its bundle identifier.",
            json!({"properties": {"bundle_id": bundle, "device": device}, "required": ["bundle_id"], "type": "object"}),
            Does::Shows,
            false,
        ),
        tool(
            "sim_terminate",
            "Terminate a running app on a booted simulator, by its bundle identifier.",
            json!({"properties": {"bundle_id": bundle, "device": device}, "required": ["bundle_id"], "type": "object"}),
            Does::Destroys,
            false,
        ),
        tool(
            "sim_appearance",
            "Switch a booted simulator to light or dark appearance.",
            json!({"properties": {"appearance": {"enum": ["light", "dark"], "type": "string"}, "device": device}, "required": ["appearance"], "type": "object"}),
            Does::Shows,
            false,
        ),
        tool(
            "sim_tap",
            "Tap the simulator the column shows, at a place given as fractions of its screen from the top left (x 0…1 across, y 0…1 down: a screenshot's pixel divided by its width or height). Take sim_screenshot after to see what it did.",
            json!({"properties": {
                "x": {"description": "Across, 0 the left edge, 1 the right.", "maximum": 1, "minimum": 0, "type": "number"},
                "y": {"description": "Down, 0 the top edge, 1 the bottom.", "maximum": 1, "minimum": 0, "type": "number"},
            }, "required": ["x", "y"], "type": "object"}),
            Does::ActsOutside,
            true,
        ),
        tool(
            "sim_type",
            "Type into the simulator the column shows, as its hardware keyboard (US layout): ASCII letters, digits, punctuation, spaces, tabs and newlines — tap a field first. At most 500 characters.",
            json!({"properties": {"text": {"description": "What to type; \\n presses Return.", "type": "string"}}, "required": ["text"], "type": "object"}),
            Does::ActsOutside,
            true,
        ),
    ]
}

/// What the agent is told of the tools once.
pub const INSTRUCTIONS: &str = "The iOS simulator beside your terminal in Overterm (the person sees it): sim_devices lists this Mac's simulators, sim_screenshot shows a booted one's screen (secrets boxed out), sim_open_url opens an address or a deep link on it, sim_launch and sim_terminate an app by its bundle identifier, sim_appearance switches light or dark. sim_open_url, sim_terminate, sim_tap and sim_type ask the person in Overterm first unless they allowed that tool for your session or always; a denied call says so — don't call it again for the same thing. sim_tap and sim_type are there only while the simulator shows in the column and takes taps from Overterm. Tools act on the device the column shows, else the first booted; give device (a UDID from sim_devices) for another. Nothing boots a simulator for you: ask the person to.";

/// The tools are off: the setting that turns them on.
pub const UNAVAILABLE: &str =
    "The iOS simulator isn't available to agents — Settings ▸ Browser ▸ Simulator.";

pub const NONE_BOOTED: &str = "No simulator is booted. Agents don't boot one: ask the person to pick a device in the simulator beside the terminal (the phone in the title bar).";

pub const LIVE_REFUSAL: &str = "Taps and keys reach the simulator only while it shows beside your terminal and takes taps from Overterm (Xcode 27's simulators take them only in Simulator.app). sim_open_url and sim_launch still work.";

/// What the tools reach the device by: `simctl`, or a test's stand-in.
pub trait Control {
    /// Every available device, in the list's order.
    fn devices(&self) -> Vec<Device>;
    /// Runs one `simctl` line; what it said when it refused, else none.
    fn run(&self, arguments: &[String]) -> Option<String>;
}

/// A window's simulator pane, as the tools see it.
pub trait Screen {
    /// The device on screen in the column — none while the column shows
    /// something else.
    fn shown(&self) -> Option<Device>;
    /// Whether taps and keys from Overterm reach it now.
    fn takes_input(&self) -> bool;
    /// A tap at a ratio of the screen; false when it couldn't be sent.
    fn tap(&self, at: Point) -> bool;
    /// The keys typed, in order; false when they couldn't be sent.
    fn type_keys(&self, strokes: &[Stroke]) -> bool;
}

/// Whether some window's simulator takes taps now: the tools that tap and
/// type are listed only then.
pub fn input_live<'a>(screens: impl IntoIterator<Item = &'a dyn Screen>) -> bool {
    screens.into_iter().any(is_live)
}

fn is_live(screen: &dyn Screen) -> bool {
    screen.takes_input() && screen.shown().is_some_and(|it| it.is_booted)
}

/// A call that didn't do what it was asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToolError {
    /// The call was malformed: a protocol error.
    Arguments(String),
    /// The tool's own answer, an error result: refused, not found, failed.
    Result(String),
}

/// What a call answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    Text(String),
    /// `sim_screenshot` of this device: the desktop takes it, masks it and
    /// answers, asking first on a production tab.
    Screenshot(Device),
}

/// Answers one call of `name` with `arguments`, `screen` the calling pane's
/// window's simulator. It may block: `simctl` runs on this thread.
pub fn call(
    name: &str,
    arguments: &Map<String, Value>,
    control: &dyn Control,
    screen: Option<&dyn Screen>,
) -> Result<Reply, ToolError> {
    let text = |key: &str| arguments.get(key).and_then(Value::as_str).unwrap_or("");
    match name {
        "sim_devices" => Ok(Reply::Text(devices_text(&control.devices(), screen))),
        "sim_screenshot" => Ok(Reply::Screenshot(target(arguments, control, screen)?)),
        "sim_open_url" => {
            let url = match agent::url(text("url")) {
                UrlCheck::Open(url) => url,
                UrlCheck::Refused(why) => return Err(ToolError::Arguments(why)),
            };
            let device = target(arguments, control, screen)?;
            let done = format!("Opened {url} on {}.", device.label());
            perform(control, Verb::OpenUrl(url), &device, done)
        }
        "sim_launch" | "sim_terminate" => {
            let Some(bundle) = agent::bundle_id(text("bundle_id")) else {
                return Err(ToolError::Arguments(format!(
                    "{name} needs “bundle_id”, a bundle identifier like com.example.shop."
                )));
            };
            let device = target(arguments, control, screen)?;
            if name == "sim_launch" {
                let done = format!("Launched {bundle} on {}.", device.label());
                perform(control, Verb::Launch(bundle), &device, done)
            } else {
                let done = format!("Terminated {bundle} on {}.", device.label());
                perform(control, Verb::Terminate(bundle), &device, done)
            }
        }
        "sim_appearance" => {
            let appearance = arguments.get("appearance").and_then(Value::as_str);
            let Some(appearance) = appearance.filter(|it| matches!(*it, "light" | "dark")) else {
                return Err(ToolError::Arguments(
                    "sim_appearance needs “appearance”: light or dark.".to_owned(),
                ));
            };
            let device = target(arguments, control, screen)?;
            if let Some(refusal) =
                control.run(&verbs::appearance(&device.udid, appearance == "dark"))
            {
                return Err(ToolError::Result(format!("simctl refused: {}", first_line(&refusal))));
            }
            Ok(Reply::Text(format!("{} is in {appearance} appearance.", device.label())))
        }
        "sim_tap" => {
            let ratio = |key| arguments.get(key).and_then(agent::ratio);
            let (Some(x), Some(y)) = (ratio("x"), ratio("y")) else {
                return Err(ToolError::Arguments(
                    "sim_tap needs “x” and “y”, each a fraction of the screen from 0 to 1."
                        .to_owned(),
                ));
            };
            let (screen, device) = live(screen)?;
            if !screen.tap(Point { x, y }) {
                return Err(ToolError::Result(LIVE_REFUSAL.to_owned()));
            }
            Ok(Reply::Text(format!(
                "Tapped {} at x {x:.3}, y {y:.3}. Take sim_screenshot to see what it did.",
                device.label()
            )))
        }
        "sim_type" => {
            let strokes = agent::strokes(text("text")).map_err(ToolError::Arguments)?;
            let (screen, device) = live(screen)?;
            if !screen.type_keys(&strokes) {
                return Err(ToolError::Result(LIVE_REFUSAL.to_owned()));
            }
            Ok(Reply::Text(format!("Typed {} characters into {}.", strokes.len(), device.label())))
        }
        _ => Err(ToolError::Arguments(format!("Unknown tool: {name}."))),
    }
}

/// The device a call acts on: the one named (a UDID among those listed,
/// booted), else the one the column shows, else the first booted.
pub fn target(
    arguments: &Map<String, Value>,
    control: &dyn Control,
    screen: Option<&dyn Screen>,
) -> Result<Device, ToolError> {
    let devices = control.devices();
    if let Some(given) = arguments.get("device") {
        let Some(udid) = given.as_str().filter(|it| agent::is_udid(it)) else {
            return Err(ToolError::Arguments(
                "“device” is a simulator's UDID, as sim_devices lists it.".to_owned(),
            ));
        };
        let Some(device) = devices.iter().find(|it| it.udid.eq_ignore_ascii_case(udid)) else {
            return Err(ToolError::Result(format!(
                "No simulator {udid} on this Mac: sim_devices lists them."
            )));
        };
        if !device.is_booted {
            return Err(ToolError::Result(format!(
                "{} isn't booted. Agents don't boot one: ask the person to pick it in the simulator beside the terminal.",
                device.label()
            )));
        }
        return Ok(device.clone());
    }
    default_device(&devices, screen)
        .cloned()
        .ok_or_else(|| ToolError::Result(NONE_BOOTED.to_owned()))
}

/// The one the column shows when it is booted, else the first booted.
pub fn default_device<'a>(
    devices: &'a [Device],
    screen: Option<&dyn Screen>,
) -> Option<&'a Device> {
    let shown = screen.and_then(|it| it.shown());
    if let Some(shown) = shown
        && let Some(device) = devices.iter().find(|it| it.udid == shown.udid && it.is_booted)
    {
        return Some(device);
    }
    devices.iter().find(|it| it.is_booted)
}

fn live(screen: Option<&dyn Screen>) -> Result<(&dyn Screen, Device), ToolError> {
    let screen = screen.filter(|it| it.takes_input());
    let shown = screen.and_then(|it| it.shown()).filter(|it| it.is_booted);
    match (screen, shown) {
        (Some(screen), Some(device)) => Ok((screen, device)),
        _ => Err(ToolError::Result(LIVE_REFUSAL.to_owned())),
    }
}

fn perform(
    control: &dyn Control,
    verb: Verb,
    device: &Device,
    done: String,
) -> Result<Reply, ToolError> {
    match control.run(&verb.arguments(&device.udid)) {
        Some(refusal) => {
            Err(ToolError::Result(format!("{}: {}", verb.failure(), first_line(&refusal))))
        }
        None => Ok(Reply::Text(done)),
    }
}

/// `sim_devices`' answer: a line a device, `*` the one the tools act on.
pub fn devices_text(devices: &[Device], screen: Option<&dyn Screen>) -> String {
    if devices.is_empty() {
        return "No simulators on this Mac (Xcode's simulator runtimes aren't installed, or simctl didn't answer).".to_owned();
    }
    let chosen = default_device(devices, screen).map(|it| it.udid.clone());
    let mut lines: Vec<String> = devices
        .iter()
        .map(|device| {
            format!(
                "{} {}  {} — {}  {}",
                if Some(&device.udid) == chosen.as_ref() { "*" } else { " " },
                device.udid,
                device.name,
                device.runtime,
                if device.is_booted { "booted" } else { "shut down" }
            )
        })
        .collect();
    if chosen.is_none() {
        lines.push(NONE_BOOTED.to_owned());
    }
    match screen.filter(|it| is_live(*it)) {
        Some(screen) => lines.push(format!(
            "The column shows {} live: sim_tap and sim_type reach it.",
            screen.shown().map(|it| it.label()).unwrap_or_else(|| "it".to_owned())
        )),
        None => lines.push(
            "No simulator takes taps from Overterm in your window now: sim_tap and sim_type are off."
                .to_owned(),
        ),
    }
    lines.join("\n")
}

/// The first line of what `simctl` said, for an agent.
fn first_line(text: &str) -> String {
    let line = crate::text::lines(text).next().unwrap_or(text);
    crate::text::shortened(line, 300)
}

/// What the column's Ask Agent says of a screenshot it took for the brief.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BriefShot {
    /// Kept at this path; the caption where it was masked.
    Kept { path: String, masked: Option<String> },
    /// None was kept, and why.
    Missing(String),
}

/// What the column's Ask Agent hands an agent (Swift's `SimulatorMCP.brief`):
/// the device, its OS, whether taps from Overterm reach it, and its
/// screenshot — masked as `sim_screenshot` masks — kept as a file.
pub fn brief(device: &Device, takes_input: bool, shot: &BriefShot) -> String {
    let input = if takes_input {
        "live — taps and keys from Overterm reach it (sim_tap, sim_type)"
    } else {
        "a picture here — sim_open_url and sim_launch still work"
    };
    let mut lines = vec![
        format!("Simulator: {}", device.name),
        format!("OS: {}", device.runtime),
        format!("UDID: {}", device.udid),
        format!("Input: {input}"),
    ];
    match shot {
        BriefShot::Kept { path, masked } => {
            if let Some(caption) = masked {
                lines.push(format!("Screenshot masking: {caption}."));
            }
            lines.push(format!("Screenshot: {path}"));
        }
        BriefShot::Missing(why) => lines.push(format!("No screenshot: {why}")),
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device() -> Device {
        Device {
            udid: "11111111-2222-3333-4444-555555555555".into(),
            name: "iPhone 17 Pro".into(),
            runtime: "iOS 26.2".into(),
            is_booted: true,
        }
    }

    #[test]
    fn the_brief_says_the_device_its_input_and_where_its_picture_is() {
        let kept = BriefShot::Kept {
            path: "/tmp/simulator-1.png".into(),
            masked: Some("1 region hidden · read by OCR, may miss some".into()),
        };
        assert_eq!(
            brief(&device(), true, &kept),
            "Simulator: iPhone 17 Pro\nOS: iOS 26.2\nUDID: 11111111-2222-3333-4444-555555555555\n\
             Input: live — taps and keys from Overterm reach it (sim_tap, sim_type)\n\
             Screenshot masking: 1 region hidden · read by OCR, may miss some.\n\
             Screenshot: /tmp/simulator-1.png"
        );
        let missing = BriefShot::Missing("simctl took no screenshot.".into());
        let said = brief(&device(), false, &missing);
        assert!(said.contains("Input: a picture here — sim_open_url and sim_launch still work"));
        assert!(said.ends_with("No screenshot: simctl took no screenshot."), "{said}");
        let plain = BriefShot::Kept { path: "/p.png".into(), masked: None };
        assert!(!brief(&device(), false, &plain).contains("masking"));
    }
}
