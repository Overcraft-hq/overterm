//! The iOS simulator at the right of the window, on a Mac (Swift's
//! `SimulatorViewController`): the Mac's devices in a picker, the one shown
//! booted from here, its screen live where Xcode's own frameworks can be
//! reached (`overterm-simulator-kit`) and `simctl` screenshots where they
//! can't, a press and the keyboard sent back while it takes them, Home, and
//! the Device menu's lines.
//!
//! It shares the right of the window with the browser and the rest: the one
//! slot, never two columns (Swift had it inside the browser's column, where
//! the phone and the globe swapped; here each is its own panel of the slot,
//! which gives the same one-at-a-time).
//!
//! Nothing is read while it isn't shown. An isolated run (a test, a
//! scenario) reaches no simulator of the person's: only a stand-in `xcrun`
//! its harness handed (`OVERTERM_XCRUN`), and never Xcode's frameworks.
//!
//! Off the Mac there is no simulator: [`panel`] answers `None`, and the
//! window has no phone.

mod agents;
mod asks;
mod column;
mod described;

use std::path::PathBuf;
use std::rc::Rc;

use gpui::{AnyView, App, AppContext as _, Context, Entity, FocusHandle, Window};
use overterm_platform::process::{Environment, Processes};
use overterm_simulator::simctl::Simctl;
use overterm_window::{About, ChromeTheme, Front, Icon, Node, Panel, Stands, Workspace};

pub use crate::agents::{AgentWishes, agent_feature};
use crate::column::Column;

pub static SIMULATOR: About = About {
    id: "simulator",
    name: "Simulator",
    icon: Icon::PHONE,
    key: None,
    stands: Stands::Right,
    commands: &[],
};

/// What the person set, read when it is used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wishes {
    /// `browser.simulator`: off, it reads nothing and says so.
    pub is_on: bool,
    /// `browser.agentScreenshotMasking`: Ask Agent's screenshot masked.
    pub mask_screenshots: bool,
}

impl Default for Wishes {
    fn default() -> Self {
        Self { is_on: true, mask_screenshots: true }
    }
}

/// How the column reaches the simulators.
pub struct Reach {
    /// `xcrun simctl`; none where there is none, or none an isolated run was handed.
    pub simctl: Option<Simctl>,
    /// Where `xcode-select` is asked for the developer folder, whose frameworks
    /// give the live screen; none in an isolated run, which never opens them.
    pub live: Option<(Processes, Environment)>,
    /// The person's home: never searched for `.apns` files, nor above it.
    pub home: PathBuf,
    /// A test's run: the camera's copy goes to the window's own clipboard,
    /// never the system's.
    pub isolated: bool,
}

/// The column, on a Mac; none elsewhere.
pub fn panel(
    reach: Reach,
    wishes: impl Fn(&App) -> Wishes + 'static,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> Option<SimulatorPanel> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let workspace = cx.weak_entity();
    let wishes: Rc<dyn Fn(&App) -> Wishes> = Rc::new(wishes);
    Some(SimulatorPanel(cx.new(|cx| Column::new(workspace, reach, wishes, window, cx))))
}

/// The column as a window has it.
pub struct SimulatorPanel(Entity<Column>);

impl Panel for SimulatorPanel {
    fn about(&self) -> &'static About {
        &SIMULATOR
    }

    fn view(&self) -> AnyView {
        self.0.clone().into()
    }

    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.0.read(cx).focus.clone()
    }

    fn set_shown(&self, shown: bool, window: &mut Window, cx: &mut App) {
        self.0.update(cx, |it, cx| it.set_shown(shown, window, cx));
    }

    fn look_at(&self, front: &Front, window: &mut Window, cx: &mut App) {
        let folder = front.directory.clone();
        self.0.update(cx, |it, cx| it.look_at(folder, window, cx));
    }

    fn apply(&self, theme: &ChromeTheme, cx: &mut App) {
        self.0.update(cx, |it, cx| {
            it.theme = *theme;
            cx.notify();
        });
    }

    fn nodes(&self, cx: &App) -> Vec<Node> {
        self.0.read(cx).nodes(cx)
    }

    fn press(&self, id: &str, window: &mut Window, cx: &mut App) -> Option<Result<(), String>> {
        self.0.update(cx, |it, cx| it.press(id, window, cx))
    }
}
