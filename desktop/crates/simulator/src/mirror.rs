//! Where the picture comes from (Swift's `SimulatorMirror`), and what the
//! pane says. Two ways, the better one it can get:
//!
//! - **Live**: the IOSurface CoreSimulator draws the device into, in a layer
//!   as it is, and taps go back the same way. Xcode's private machinery.
//! - **Screenshots**: where that machinery isn't there — no Xcode, or one
//!   that has moved it — `simctl io screenshot` three or four times a
//!   second. A picture, not a simulator one can use, but never a blank pane.

use std::time::Duration;

/// What the pane shows of the device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Stopped,
    /// Asked, nothing back yet — booting, or shutting down under us.
    Waiting,
    /// Screenshots: no live screen to be had.
    Polling,
    /// The device's own surface, and taps go back to it.
    Live,
}

/// What the way to the device's own screen found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reached {
    /// No developer folder: no Xcode, or `xcode-select` points nowhere.
    NoXcode,
    /// Xcode's frameworks didn't load, or have no such device or no display.
    NoScreen,
    /// A screen: live.
    Screen,
}

/// The status that starts once the screen's way is known: live, else
/// screenshots.
pub fn start(reached: Reached) -> Status {
    match reached {
        Reached::Screen => Status::Live,
        Reached::NoXcode | Reached::NoScreen => Status::Polling,
    }
}

/// After one screenshot: a frame keeps polling at once; none — shut down, or
/// shutting down — waits, and asks again slowly.
pub fn after_screenshot(frame: bool) -> (Status, Option<Duration>) {
    if frame { (Status::Polling, None) } else { (Status::Waiting, Some(Duration::from_secs(1))) }
}

/// What the screen tells VoiceOver: the device, and whether it is live and
/// takes clicks, or a picture.
pub fn screen_value(status: Status, takes_input: bool, booted: bool) -> &'static str {
    match status {
        Status::Live if takes_input => "Live — clicks and keys go to the device",
        Status::Live => "Live picture — the device ignores taps from other apps",
        Status::Polling => "Screenshots, a few a second — no taps",
        Status::Waiting => "Waiting for the screen",
        Status::Stopped if booted => "Not showing",
        Status::Stopped => "Not running",
    }
}

/// ↗'s tip: taps go to Simulator.app only when the pane can't send them
/// itself.
pub fn open_tip(takes_input: bool) -> &'static str {
    if takes_input {
        "Open in Simulator.app — clicks and keys here go to the device too"
    } else {
        "Open Simulator.app — taps go there"
    }
}

/// "Couldn't boot iPhone 17 Pro: <what simctl said>", on one line and not
/// too long for the note.
pub fn boot_failure(name: &str, said: &str) -> String {
    let lines: Vec<&str> = crate::text::lines(said)
        .map(|it| it.trim_matches(crate::text::is_space))
        .filter(|it| !it.is_empty())
        .collect();
    let short = crate::text::shortened(&lines.join(" "), 200);
    let reason = if short.is_empty() { "simctl gave no reason" } else { &short };
    format!("Couldn't boot {name}: {reason}")
}
