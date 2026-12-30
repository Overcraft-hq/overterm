//! The agents' `sim_` tools as the bridge's feature (Swift's `SimulatorMCP`
//! served by the bridge): their calls are `overterm_simulator::tools`', over
//! `simctl` and the columns the windows show.
//!
//! - `sim_devices` reads; `sim_launch` and `sim_appearance` change only what
//!   the simulator shows and ask nobody (the bridge's `UNASKED`);
//!   `sim_open_url`, `sim_terminate`, `sim_tap` and `sim_type` ask first, as
//!   the browser's acting tools do (Allow, for the session, always, Deny).
//! - `sim_tap` and `sim_type` are listed only while some window's column
//!   shows a booted device live and takes its input; they are sent to that
//!   column, which presses on the interface's thread.
//! - `sim_screenshot` is the device's own PNG with what looks secret boxed
//!   out by what Vision reads on it (`overterm_simulator::ocr`, Swift's
//!   `ScreenshotOCR`): token shapes and the app's secret env values, unless
//!   `browser.agentScreenshotMasking` is off. Where the text can't be read,
//!   no picture leaves.
//!
//! Agents never boot, erase or install: a booted device or nothing.

use std::sync::atomic::{AtomicBool, Ordering};

use base64::Engine as _;
use std::sync::{Arc, Mutex, PoisonError, Weak};

use futures::channel::mpsc::UnboundedSender;
use overterm_bridge::{Act, Answer, Call, Feature, Plan, Tool, ToolError};
use overterm_platform::process::Cancel;
use overterm_simulator::agent::{self, Stroke, UrlCheck};
use overterm_simulator::geometry::Point;
use overterm_simulator::list::Device;
use overterm_simulator::ocr;
use overterm_simulator::simctl::Simctl;
use overterm_simulator::tools::{self, Control, Definition, Reply, Screen};
use overterm_simulator::verbs::Picture;

/// What a window's column shows, as the bridge's threads read it.
pub(crate) struct Seen {
    shown: Mutex<Option<Device>>,
    takes_input: AtomicBool,
    gestures: UnboundedSender<Gesture>,
}

/// What an agent's call asks the column to press.
pub(crate) enum Gesture {
    Tap(Point),
    Type(Vec<Stroke>),
}

/// Every window's column, by the bridge's threads.
static SEEN: Mutex<Vec<Weak<Seen>>> = Mutex::new(Vec::new());

impl Seen {
    /// One for a window's column, listed for the agents while it lives.
    pub(crate) fn new(gestures: UnboundedSender<Gesture>) -> Arc<Seen> {
        let seen = Arc::new(Seen {
            shown: Mutex::new(None),
            takes_input: AtomicBool::new(false),
            gestures,
        });
        let mut all = SEEN.lock().unwrap_or_else(PoisonError::into_inner);
        all.retain(|it| it.strong_count() > 0);
        all.push(Arc::downgrade(&seen));
        seen
    }

    /// What the column shows now: the device on screen, and whether its
    /// input is live.
    pub(crate) fn set(&self, shown: Option<Device>, takes_input: bool) {
        *self.shown.lock().unwrap_or_else(PoisonError::into_inner) = shown;
        self.takes_input.store(takes_input, Ordering::Relaxed);
    }
}

impl Screen for Seen {
    fn shown(&self) -> Option<Device> {
        self.shown.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn takes_input(&self) -> bool {
        self.takes_input.load(Ordering::Relaxed)
    }

    fn tap(&self, at: Point) -> bool {
        self.takes_input() && self.gestures.unbounded_send(Gesture::Tap(at)).is_ok()
    }

    fn type_keys(&self, strokes: &[Stroke]) -> bool {
        self.takes_input() && self.gestures.unbounded_send(Gesture::Type(strokes.to_vec())).is_ok()
    }
}

/// The column the tools act on: one showing a device live, else one
/// showing a device. A window of its own isn't told apart: the first.
fn screen() -> Option<Arc<Seen>> {
    let all: Vec<Arc<Seen>> = SEEN
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .filter_map(Weak::upgrade)
        .collect();
    let live = all.iter().find(|it| it.takes_input() && it.shown().is_some()).cloned();
    live.or_else(|| all.into_iter().find(|it| it.shown().is_some()))
}

fn input_live() -> bool {
    screen().is_some_and(|it| tools::input_live([&*it as &dyn Screen]))
}

/// What the person set, read at every list and call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AgentWishes {
    /// `browser.simulator` and `browser.simulatorAgentAccess`.
    pub is_on: bool,
    /// `browser.agentScreenshotMasking`: a screenshot's secrets boxed out.
    pub mask_screenshots: bool,
}

type Wished = Arc<dyn Fn() -> AgentWishes + Send + Sync>;

/// The tools; none where there is no simctl (off the Mac, or an isolated
/// run without a stand-in).
pub fn agent_feature(
    simctl: Option<Simctl>,
    wishes: impl Fn() -> AgentWishes + Send + Sync + 'static,
) -> Option<Feature> {
    let simctl = Arc::new(simctl?);
    let wishes: Wished = Arc::new(wishes);
    let on = wishes.clone();
    let mut feature = Feature::new("Simulator", move || on().is_on, tools::UNAVAILABLE)
        .instructions(tools::INSTRUCTIONS);
    for definition in tools::definitions() {
        feature = feature.tool(tool(definition, simctl.clone(), wishes.clone()));
    }
    Some(feature)
}

fn tool(definition: Definition, simctl: Arc<Simctl>, wishes: Wished) -> Tool {
    let Definition { name, description, schema, only_while_live, .. } = definition;
    let tool = match name {
        "sim_screenshot" => Tool::reads(name, description, schema, move |call| {
            screenshot(call, &simctl, wishes().mask_screenshots)
        }),
        "sim_devices" => {
            Tool::reads(name, description, schema, move |call| answer(name, call, &simctl))
        }
        "sim_launch" | "sim_appearance" => {
            Tool::shows(name, description, schema, move |call| answer(name, call, &simctl))
        }
        "sim_terminate" => {
            Tool::destroys(name, description, schema, move |call| asked(name, call, simctl.clone()))
        }
        _ => Tool::acts_outside(name, description, schema, move |call| {
            asked(name, call, simctl.clone())
        }),
    };
    if only_while_live { tool.when(input_live, tools::LIVE_REFUSAL) } else { tool }
}

/// One call, through the pure core.
fn answer(name: &str, call: &Call, simctl: &Simctl) -> Result<Answer, ToolError> {
    let screen = screen();
    let screen = screen.as_deref().map(|it| it as &dyn Screen);
    match tools::call(name, call.arguments(), simctl as &dyn Control, screen) {
        Ok(Reply::Text(text)) => Ok(Answer::text(text)),
        // Only `sim_screenshot` answers it, and that is `screenshot`'s.
        Ok(Reply::Screenshot(device)) => {
            Ok(Answer::error(format!("No screenshot of {} was taken.", device.label())))
        }
        Err(tools::ToolError::Arguments(why)) => Err(ToolError::arguments(why)),
        Err(tools::ToolError::Result(why)) => Ok(Answer::error(why)),
    }
}

/// The secret values of the app's environment, which every pane starts
/// with, each once: what a shell exported after it started isn't known here.
fn secret_values() -> Vec<String> {
    let env: Vec<(String, String)> = std::env::vars().collect();
    let mut out: Vec<String> = Vec::new();
    for value in overterm_masking::names::values(&env, &[]) {
        if !out.iter().any(|it| it == value) {
            out.push(value.to_owned());
        }
    }
    out
}

/// `sim_screenshot` (Swift's `SimulatorMCP.screenshot`): the device's own
/// PNG, masked by what is read on it; a picture masking can't read never
/// leaves.
fn screenshot(call: &Call, simctl: &Simctl, masked: bool) -> Result<Answer, ToolError> {
    let screen = screen();
    let screen = screen.as_deref().map(|it| it as &dyn Screen);
    let device = match tools::target(call.arguments(), simctl as &dyn Control, screen) {
        Ok(device) => device,
        Err(tools::ToolError::Arguments(why)) => return Err(ToolError::arguments(why)),
        Err(tools::ToolError::Result(why)) => return Ok(Answer::error(why)),
    };
    let shot = match picture(&device, simctl, masked) {
        Ok(shot) => shot,
        Err(why) => return Ok(Answer::error(why)),
    };
    Ok(Answer::image(base64::engine::general_purpose::STANDARD.encode(&shot.png), "image/png")
        .and_text(said(&device.label(), &shot)))
}

/// The device's screen, masked unless `masked` is false; a picture masking
/// can't read never leaves: why, instead.
pub(crate) fn picture(
    device: &Device,
    simctl: &Simctl,
    masked: bool,
) -> Result<ocr::Masked, String> {
    let Some(png) = simctl.screenshot(&device.udid, Picture::Png, &Cancel::new()) else {
        return Err(format!("simctl took no screenshot of {}.", device.label()));
    };
    let values = masked.then(secret_values);
    ocr::mask(png, values.as_deref(), overterm_simulator_kit::recognize).map_err(|why| {
        format!("No screenshot left Overterm: its text couldn't be read to mask it ({why}).")
    })
}

/// Each brief's picture its own file name.
static BRIEFS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// What the column's Ask Agent hands an agent: the device the tools would
/// act on, whether `seen` takes its taps, and its screenshot — masked as
/// `sim_screenshot` masks — kept as a file in the run's own folder. None
/// with nothing booted. It blocks: simctl and Vision run on this thread.
pub(crate) fn brief(simctl: &Simctl, seen: &Seen, masked: bool) -> Option<String> {
    let devices = simctl.devices(&Cancel::new());
    let device = tools::default_device(&devices, Some(seen as &dyn Screen))?.clone();
    let takes_input = seen.takes_input() && seen.shown().is_some_and(|it| it.udid == device.udid);
    let shot = match picture(&device, simctl, masked) {
        Ok(shot) => {
            let at = BRIEFS.fetch_add(1, Ordering::Relaxed);
            let file = simctl.scratch().join(format!("simulator-{}-{at}.png", std::process::id()));
            match std::fs::write(&file, &shot.png) {
                Ok(()) => tools::BriefShot::Kept {
                    path: file.display().to_string(),
                    masked: shot.masked.then(|| shot.caption()),
                },
                Err(error) => tools::BriefShot::Missing(format!("it couldn't be kept: {error}")),
            }
        }
        Err(why) => tools::BriefShot::Missing(why),
    };
    Some(tools::brief(&device, takes_input, &shot))
}

/// What a screenshot says of itself: the device, its size, what was hidden.
fn said(label: &str, shot: &ocr::Masked) -> String {
    let size = ocr::size_words(&shot.png).map(|it| format!(", {it}")).unwrap_or_default();
    format!("{label}{size}. {}", shot.caption())
}

/// A call that acts: its arguments checked, the person asked, then run.
fn asked(name: &'static str, call: &Call, simctl: Arc<Simctl>) -> Result<Plan, ToolError> {
    let what = what(name, call)?;
    let act = Act { doing: doing(name).to_owned(), what, place: None };
    Ok(Plan::act(act, move |call, _| answer(name, call, &simctl)))
}

/// After "Let the agent" (Swift's `AgentToolGate.doing`).
fn doing(name: &str) -> &'static str {
    match name {
        "sim_terminate" => "terminate an app on the simulator",
        "sim_open_url" => "open an address on the simulator",
        "sim_tap" => "tap the simulator",
        _ => "type into the simulator",
    }
}

/// What this call does, as the question shows it; a malformed call refused
/// before anybody is asked.
fn what(name: &str, call: &Call) -> Result<String, ToolError> {
    let text = |key: &str| call.text(key).unwrap_or("");
    let shown = |it: &str| overterm_browser::actions::shown(it, 80);
    Ok(match name {
        "sim_terminate" => {
            let bundle = agent::bundle_id(text("bundle_id")).ok_or_else(|| {
                ToolError::arguments(
                    "sim_terminate needs “bundle_id”, a bundle identifier like com.example.shop.",
                )
            })?;
            format!("terminate {}", shown(&bundle))
        }
        "sim_open_url" => match agent::url(text("url")) {
            UrlCheck::Open(url) => format!("open {}", shown(&without_query(&url))),
            UrlCheck::Refused(why) => return Err(ToolError::arguments(why)),
        },
        "sim_tap" => {
            let ratio = |key| call.arguments().get(key).and_then(agent::ratio);
            let (Some(x), Some(y)) = (ratio("x"), ratio("y")) else {
                return Err(ToolError::arguments(
                    "sim_tap needs “x” and “y”, each a fraction of the screen from 0 to 1.",
                ));
            };
            format!("tap at x {x}, y {y}")
        }
        _ => {
            agent::strokes(text("text")).map_err(ToolError::arguments)?;
            format!("type {}", overterm_browser::actions::typed(text("text"), None))
        }
    })
}

/// An address as a question shows it: never its query or fragment, where
/// tokens travel.
fn without_query(url: &str) -> String {
    let end = url.find(['?', '#']).unwrap_or(url.len());
    url[..end].to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_never_shows_an_addresss_query() {
        assert_eq!(without_query("myapp://orders/1?token=abc#x"), "myapp://orders/1");
        assert_eq!(without_query("https://example.com/"), "https://example.com/");
    }

    #[test]
    fn each_acting_tool_says_what_it_does() {
        assert_eq!(doing("sim_open_url"), "open an address on the simulator");
        assert_eq!(doing("sim_type"), "type into the simulator");
    }
}
