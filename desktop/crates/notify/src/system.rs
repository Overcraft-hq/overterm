//! The system that shows notices, whichever it is.

use std::time::Duration;

use futures::channel::mpsc::UnboundedSender;
use gpui::App;

use crate::notice::{Notice, NoticeId, Press};

/// Who shows the notices. Nothing here waits for the system but
/// [`finish`](Self::finish).
pub trait Desktop {
    fn show(&mut self, notice: Notice, cx: &mut App);

    /// The notices with these tags go.
    fn take_back(&mut self, tags: Vec<String>, cx: &mut App);

    /// Waits until what was asked is done, as long as `within` at most: the app
    /// quits.
    fn finish(&mut self, within: Duration);
}

/// What comes back of the notices.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Heard {
    Pressed(NoticeId, Press),
    /// One was asked for that nobody can see. Said once.
    Unable(Unable),
}

/// Why nobody sees them, where the person can do something about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unable {
    /// He said no to macOS' question, or switched them off there.
    Refused,
    /// Windows shows only those of programs that it knows.
    NotInstalled,
}

impl Unable {
    pub fn title(self) -> &'static str {
        match self {
            Self::Refused => "Notifications are switched off",
            Self::NotInstalled => "No notifications without the installer",
        }
    }

    /// What there is to do about it, in the three lines that the window has for it.
    pub fn words(self, app: Identity) -> String {
        match self {
            Self::Refused => format!(
                "A tab needed you while you were away. Allow them in System Settings ▸ Notifications ▸ {}.",
                app.name
            ),
            Self::NotInstalled => {
                "A tab needed you while you were away. Windows shows notifications only of apps that were installed.".into()
            }
        }
    }
}

/// The app, as a system knows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Identity {
    /// `io.github.example.app`.
    pub id: &'static str,
    pub name: &'static str,
}

/// The one this program runs on. What it hears goes to `heard`, from any thread.
///
/// It asks the system for nothing before the first notice. An isolated run and a
/// test have [`nobody`] instead.
pub fn desktop(app: Identity, heard: UnboundedSender<Heard>, cx: &mut App) -> Box<dyn Desktop> {
    #[cfg(target_os = "macos")]
    return crate::macos::desktop(app, heard, cx);
    #[cfg(target_os = "linux")]
    return crate::linux::desktop(app, heard, cx);
    #[cfg(windows)]
    return crate::toasts::desktop(app, heard, cx);
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    {
        let _ = (app, heard, cx);
        nobody()
    }
}

/// Shows nothing.
pub fn nobody() -> Box<dyn Desktop> {
    Box::new(Nobody)
}

struct Nobody;

impl Desktop for Nobody {
    fn show(&mut self, _: Notice, _: &mut App) {}
    fn take_back(&mut self, _: Vec<String>, _: &mut App) {}
    fn finish(&mut self, _: Duration) {}
}

const OPEN: &str = "open";
const CHOICE: &str = "choice-";

/// A press as a button is named among the system's: `open`, `choice-2`. Words that
/// are typed have no button of their own.
pub(crate) fn name_of(press: &Press) -> Option<String> {
    match press {
        Press::Open => Some(OPEN.into()),
        Press::Choice(number) => Some(format!("{CHOICE}{number}")),
        Press::Reply(_) | Press::Dismiss => None,
    }
}

/// The press that a button of this name is; none for one that isn't ours.
pub(crate) fn press_of(name: &str) -> Option<Press> {
    match name.strip_prefix(CHOICE) {
        Some(number) => number.parse().ok().map(Press::Choice),
        None => (name == OPEN).then_some(Press::Open),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_window_says_of_it_fits() {
        let app = Identity { id: "", name: "Overterm Preview" };
        for unable in [Unable::Refused, Unable::NotInstalled] {
            assert!(unable.words(app).chars().count() <= 130, "{unable:?}");
        }
    }

    #[test]
    fn a_buttons_name_is_read_back() {
        for press in [Press::Open, Press::Choice(1), Press::Choice(255)] {
            assert_eq!(name_of(&press).as_deref().and_then(press_of), Some(press));
        }
        for name in ["", "default", "choice-", "choice-x", "choice-256", "choice--1", "Open"] {
            assert_eq!(press_of(name), None, "{name}");
        }
    }
}
