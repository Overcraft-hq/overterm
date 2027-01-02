//! A review over the tabs (⇧⌘R): what a branch, some commits, a range or a
//! pull request changed, a file at a time, side by side. Swift's review tabs,
//! one review at a time on a page of the window's.
//!
//! | Module | What |
//! |---|---|
//! | `agents` | agents' `ui_open_review`: a review of the pane's checkout, offered on a card |
//! | `keys` | the sheet `?` shows: the page's keys and the lines' |
//! | `layout` | split or unified, the dividers dragged, kept for every review |
//! | `load` | its files read at once, a file's diff when looked at; git's or `gh pr diff`'s |
//! | `page` | the review: which file, viewed, the filter, the changes `n` and `p` go to |
//! | `section` | what another feature shows over the files |
//! | `view` | the files at the left, the one picked side by side, the keys |
//!
//! What a review is, its patch cut into files, its rows side by side, its file
//! list and filter are `overterm-git`'s (`review`), held to Swift's answers.
//! Nothing is read while the page isn't on screen but what was asked for, and
//! every run is the runner's.

mod agents;
mod keys;
mod layout;
mod load;
mod page;
mod section;
#[cfg(test)]
mod tests;
mod view;

use std::path::PathBuf;
use std::rc::Rc;

use gpui::{AnyView, App, AppContext as _, Context, Entity, FocusHandle, Window};
use overterm_git::review::Source;
use overterm_platform::Platform;
use overterm_platform::process::Processes;
use overterm_window::{About, ChromeTheme, Front, Icon, Node, Panel, Stands, Workspace};

pub use agents::{Ask, Checkout, Opening, agent_feature};
pub use load::{Loaded, Loader};
pub use section::{Reviewed, Section};

use crate::page::ReviewPage;

pub static REVIEW: About = About {
    id: "review",
    name: "Review",
    icon: Icon::CHANGES,
    key: Some(("cmd-shift-r", "ctrl-shift-x shift-r")),
    stands: Stands::Over,
    commands: &[],
};

/// The page as a window has it.
#[derive(Clone)]
pub struct Review(Entity<ReviewPage>);

impl Review {
    pub fn new(
        platform: &Platform,
        processes: &Processes,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Self {
        let loader = Loader::new(processes, &platform.environment());
        let (platform, workspace) = (platform.clone(), cx.weak_entity());
        Self(cx.new(|cx| ReviewPage::new(loader, platform, workspace, window, cx)))
    }

    /// The one that `workspace` has.
    pub fn of(workspace: &Workspace) -> Option<Self> {
        workspace.view_of(REVIEW.id)?.downcast().ok().map(Self)
    }

    /// With `section` between its head and its files.
    #[must_use]
    pub fn with_section(self, section: Rc<dyn Section>, cx: &mut App) -> Self {
        self.0.update(cx, |it, _| it.section = Some(section));
        self
    }

    /// Reviews `source` in `root` in place of what was, and brings the page.
    pub fn open(&self, root: PathBuf, source: Source, window: &mut Window, cx: &mut App) {
        self.0.update(cx, |it, cx| it.open(root, source, cx));
        let workspace = self.0.read(cx).workspace.clone();
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| drop(it.show_page(REVIEW.id, window, cx)));
        });
    }
}

impl Panel for Review {
    fn about(&self) -> &'static About {
        &REVIEW
    }

    fn view(&self) -> AnyView {
        self.0.clone().into()
    }

    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.0.read(cx).focus.clone()
    }

    fn set_shown(&self, shown: bool, _: &mut Window, cx: &mut App) {
        self.0.update(cx, |it, cx| it.set_shown(shown, cx));
    }

    fn look_at(&self, front: &Front, _: &mut Window, cx: &mut App) {
        self.0.update(cx, |it, cx| it.look_at(front.directory.clone(), cx));
    }

    fn apply(&self, theme: &ChromeTheme, cx: &mut App) {
        self.0.update(cx, |it, cx| it.apply(theme, cx));
    }

    /// `review.layout`, Split or Unified as its state, with `.split` and `.unified`; the
    /// files, `review.file.<path>` (`viewed` when it is), the one shown `selected`; the shown
    /// file's rows counted, `review.diff`; why it couldn't be read, `review.failed`.
    fn nodes(&self, cx: &App) -> Vec<Node> {
        let page = self.0.read(cx);
        let layout = page.laying.layout.name();
        let button = |id: &str, words: &str| Node::new("button").id(id).text(words);
        let switch = Node::new("group")
            .id("review.layout")
            .state(layout)
            .child(button("review.layout.split", "Split"))
            .child(button("review.layout.unified", "Unified"));
        let mut files = Node::new("list").id("review.files");
        for file in page.files().iter().take(500) {
            let mut row =
                Node::new("row").id(&format!("review.file.{}", file.path)).text(&file.path);
            if page.viewed.contains(&file.path) {
                row = row.state("viewed");
            }
            if page.selected.as_ref() == Some(&file.path) {
                row = row.state("selected");
            }
            files = files.child(row);
        }
        let diff = Node::new("list").id("review.diff").text(&page.laid.len().to_string());
        let mut nodes =
            vec![switch, files, diff, Node::new("button").id("review.keysButton").text("Keys")];
        if let page::Phase::Failed(why) = &page.phase {
            nodes.push(Node::new("status").id("review.failed").text(why));
        }
        if page.shows_keys {
            let mut sheet = Node::new("dialog").id("review.keys").text("Keys in the review");
            for (key, says) in keys::KEYS {
                sheet = sheet.child(Node::new("row").id(&format!("review.keys.{key}")).text(says));
            }
            nodes.push(sheet);
        }
        nodes
    }

    fn press(&self, id: &str, window: &mut Window, cx: &mut App) -> Option<Result<(), String>> {
        if id == "review.keysButton" {
            let page = self.0.clone();
            window.defer(cx, move |_, cx| page.update(cx, |it, cx| it.toggle_keys(cx)));
            return Some(Ok(()));
        }
        let layout = match id {
            "review.layout.split" => layout::Layout::Split,
            "review.layout.unified" => layout::Layout::Unified,
            _ => {
                let path = id.strip_prefix("review.file.")?.to_owned();
                let page = self.0.clone();
                window.defer(cx, move |_, cx| page.update(cx, |it, cx| it.select(&path, cx)));
                return Some(Ok(()));
            }
        };
        let page = self.0.clone();
        window.defer(cx, move |_, cx| page.update(cx, |it, cx| it.set_layout(layout, cx)));
        Some(Ok(()))
    }
}
