//! What stands beside the tabs, or over them: a panel of the sidebar, a view at
//! the right, or a page. Each says itself what it is, and the rail, the strip,
//! the keys and the words over them follow: a new one is added to what the app's [`Host`](crate::Host)
//! makes, and nowhere else.

use std::path::PathBuf;

use gpui::{AnyView, App, FocusHandle, Hsla, SharedString, Task, Window};

use overterm_e2e::Node;

use crate::icons::Icon;
use crate::rows::Row;
use crate::theme::ChromeTheme;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stands {
    /// In the sidebar, one of them at a time.
    Beside,
    /// At the right of the window, one of them at a time. Its button is at the
    /// strip's end, and the one it takes the place from is there again when it
    /// goes ([`Workspace::close_aside`](crate::Workspace::close_aside)).
    Right,
    /// Over what the tabs show, the whole of it. Its button is at the rail's
    /// foot, and a tab that is chosen puts it away.
    Over,
}

/// What it is, whether there is one yet or not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct About {
    /// Its name in what is remembered: never another one later.
    pub id: &'static str,
    pub name: &'static str,
    pub icon: Icon,
    /// The key that shows it, on a Mac and elsewhere, as GPUI writes one.
    pub key: Option<(&'static str, &'static str)>,
    pub stands: Stands,
    /// What it does besides, wherever the keyboard is: each is in the menus under
    /// its name, and on its key.
    pub commands: &'static [PanelCommand],
}

/// One thing a panel does, shown or not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PanelCommand {
    /// Its name in the file of a person's keys.
    pub id: &'static str,
    pub title: &'static str,
    /// As [`About::key`].
    pub key: Option<(&'static str, &'static str)>,
}

/// What the person has in front, for a panel to be about.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Front {
    /// Where the tab is.
    pub directory: Option<PathBuf>,
    /// What it shows, when that is a file.
    pub file: Option<PathBuf>,
}

/// A figure that a panel at the right has at the strip's end, beside the picture of its
/// button.
#[derive(Clone, Debug, PartialEq)]
pub struct Gauge {
    pub words: SharedString,
    pub ink: Hsla,
    /// All of it, under the pointer and to who can't see it.
    pub says: SharedString,
}

/// The note that the person keeps for a branch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BranchNote {
    pub file: PathBuf,
    /// What is still to be done, as it is written there.
    pub open: Vec<SharedString>,
    /// `Branch note — 3 open tasks`.
    pub says: SharedString,
    /// The person wants it at the strip's end.
    pub in_strip: bool,
}

/// What was selected in a terminal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selected {
    pub text: String,
    /// The command that it came from, by the shell's word.
    pub command: Option<String>,
    pub folder: Option<PathBuf>,
}

/// Each of these is called while the window is at work: none of them may reach
/// back into it at once.
pub trait Panel: 'static {
    fn about(&self) -> &'static About;
    fn view(&self) -> AnyView;
    /// What has the keyboard when the panel does.
    fn focus_handle(&self, cx: &App) -> FocusHandle;
    /// On screen or not. One that isn't reads nothing, and follows nothing.
    fn set_shown(&self, shown: bool, window: &mut Window, cx: &mut App);
    /// Another tab came to the front, or went elsewhere. Said only to a panel
    /// on screen, and before it is told that it is.
    fn look_at(&self, front: &Front, window: &mut Window, cx: &mut App);
    fn apply(&self, theme: &ChromeTheme, cx: &mut App);
    /// Drawn with the strip: what it is of was read before, and the window is told
    /// when that is another.
    fn gauge(&self, _: &App) -> Option<Gauge> {
        None
    }
    /// One of its [`About::commands`] was asked for.
    fn run(&self, _command: &'static str, _: &mut Window, _: &mut App) {}
    /// What a button is called that puts what is selected in a terminal into something of
    /// this panel's; none where it takes no text now.
    fn takes_text(&self, _: &App) -> Option<&'static str> {
        None
    }
    /// That button was pressed.
    fn take_text(&self, _: Selected, _: &mut Window, _: &mut App) {}
    /// What of it a list of everything has ([`Workspace::ask_rows`](crate::Workspace::ask_rows)),
    /// on screen or not. Read only now that it is asked, and what blocks not on the
    /// interface's thread. None where it has nothing to say.
    fn rows(&self, _: &Front, _: &mut App) -> Option<Task<Vec<Row>>> {
        None
    }
    /// A few words on its button at the strip's end, for one that [`Stands::Right`]:
    /// the changes' counts. It tells the window when they change.
    fn badge(&self, _: &App) -> Option<SharedString> {
        None
    }
    /// Whether its button stands at the strip's end now, for one that [`Stands::Right`].
    /// One that has nothing to show until something is put into it has none before.
    fn is_offered(&self, _: &App) -> bool {
        true
    }
    /// The note there is for a branch of a repository, by its name: what was read of it
    /// before, on screen or not. The window is told when that is another.
    fn branch_note(&self, _repository: &str, _branch: &str, _: &App) -> Option<BranchNote> {
        None
    }
    /// What it shows, for who reads the window as text
    /// ([`Workspace::describe`](crate::Workspace::describe)). Never a secret. Read
    /// only while it is shown.
    fn nodes(&self, _: &App) -> Vec<Node> {
        Vec::new()
    }
    /// One of its [`Panel::nodes`] pressed by a scenario, as a click on it would:
    /// None when none of its own has that id. Not the window: what changes it
    /// is deferred.
    fn press(&self, _id: &str, _: &mut Window, _: &mut App) -> Option<Result<(), String>> {
        None
    }
}
