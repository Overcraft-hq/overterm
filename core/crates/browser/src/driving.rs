//! An agent driving a page (Swift's `BrowserDriving`): the band that says so
//! while its call runs and a moment after, and the person's two ways in —
//! Take Over, which holds the agent's next calls until Give Back, and Stop,
//! which ends the calls in flight. The words, when the band shows, which
//! calls still run while the person holds the page.

use std::time::Duration;

/// How long the band stays after the agent's last action.
pub const LINGER: Duration = Duration::from_secs(3);

/// `browser.drivingBandPosition`: where the band sits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Position {
    Top,
    Bottom,
}

impl Position {
    pub const ALL: [Position; 2] = [Position::Top, Position::Bottom];

    pub fn name(self) -> &'static str {
        match self {
            Position::Top => "top",
            Position::Bottom => "bottom",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Position::Top => "Above the page",
            Position::Bottom => "Below the page",
        }
    }
}

/// Who drives the page now, and what they did last.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct State {
    /// The asker's words: "Claude Code in the tab “feat/x”".
    pub asker: String,
    /// The last action, as the Agent tab's row says it ("clicked “Save”").
    pub last_action: Option<String>,
    /// A call runs now (else the band lingers after the last one).
    pub running: bool,
}

/// The band's sentence.
pub fn words(state: &State, taken_over: bool) -> String {
    if taken_over {
        return format!(
            "You have taken over this page — {} waits until you give it back.",
            state.asker
        );
    }
    let mut chars = state.asker.chars();
    let who = match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    };
    match state.last_action.as_deref().filter(|it| !it.is_empty()) {
        Some(action) => format!("{who} is using this page — {action}."),
        None => format!("{who} is using this page."),
    }
}

/// The band shows while an agent drives the page, or the person holds it.
pub fn shows(state: Option<&State>, taken_over: bool) -> bool {
    state.is_some() || taken_over
}

/// What an agent's call reads while the person holds the page.
pub const TAKEN_OVER_REFUSAL: &str = "The person has taken over this page and is using it now. Wait until they give it back; browser_tabs still lists this tab's pages.";

/// What an agent's call in flight ends with when the person stops it.
pub const STOPPED_BY_PERSON: &str =
    "The person stopped this call from the browser. Ask them before trying again.";

/// What an agent's call in flight ends with when the person takes over.
pub const TAKEN_OVER_IN_FLIGHT: &str = "The person took over this page while the call ran: it was ended. Wait until they give it back.";

/// The tools that still run while the person holds the page: they only list.
pub fn allows_while_taken_over(tool: &str) -> bool {
    tool == "browser_tabs"
}

/// The status line's word on a run just ended.
pub fn summary(actions: usize, refused: usize, failed: usize) -> String {
    crate::status_line::actions(actions, refused, failed)
}
