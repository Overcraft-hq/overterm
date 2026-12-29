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
//! - `sim_screenshot` gives no picture: what is secret on it would be boxed
//!   out by reading the screen (Swift's OCR), which isn't here yet, and a
//!   picture that can't be masked never leaves. It says so.
//!
//! Agents never boot, erase or install: a booted device or nothing.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};

use futures::channel::mpsc::UnboundedSender;
use overterm_bridge::{Act, Answer, Call, Feature, Plan, Tool, ToolError};
use overterm_simulator::agent::{self, Stroke, UrlCheck};
use overterm_simulator::geometry::Point;
use overterm_simulator::list::Device;
use overterm_simulator::simctl::Simctl;
use overterm_simulator::tools::{self, Control, Definition, Reply, Screen};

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
}

/// `sim_screenshot`'s answer while no picture can be masked.
pub const NO_PICTURE: &str = "No picture: Overterm boxes out what looks secret on a simulator's screen by reading it, and can't read it here yet — a picture that can't be masked never leaves. sim_devices, sim_open_url, sim_launch, sim_terminate and sim_appearance still work; ask the person what the screen shows.";

/// The tools; none where there is no simctl (off the Mac, or an isolated
/// run without a stand-in).
pub fn agent_feature(
    simctl: Option<Simctl>,
    wishes: impl Fn() -> AgentWishes + Send + Sync + 'static,
) -> Option<Feature> {
    let simctl = Arc::new(simctl?);
    let mut feature = Feature::new("Simulator", move || wishes().is_on, tools::UNAVAILABLE)
        .instructions(tools::INSTRUCTIONS);
    for definition in tools::definitions() {
        feature = feature.tool(tool(definition, simctl.clone()));
    }
    Some(feature)
}

fn tool(definition: Definition, simctl: Arc<Simctl>) -> Tool {
    let Definition { name, description, schema, only_while_live, .. } = definition;
    let tool = match name {
        "sim_devices" | "sim_screenshot" => {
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
        Ok(Reply::Screenshot(_)) => Ok(Answer::error(NO_PICTURE)),
        Err(tools::ToolError::Arguments(why)) => Err(ToolError::arguments(why)),
        Err(tools::ToolError::Result(why)) => Ok(Answer::error(why)),
    }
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
