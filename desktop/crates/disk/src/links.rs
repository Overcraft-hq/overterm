//! From another view to what it is about on the page.

use std::path::PathBuf;

use gpui::{App, Context, Window};
use overterm_window::Workspace;

use crate::page::DiskPage;
use crate::panel::DISK;
use crate::rows::Section;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    /// What takes space in the checkout with this top.
    Checkout(PathBuf),
    /// What of the tools could go.
    Tools,
    /// How full the disk is.
    Volume,
}

/// Shows it on this window's page, once the window is done with what it is at.
pub fn show(link: Link, window: &mut Window, cx: &mut App) {
    window.defer(cx, move |window, cx| {
        let Some(workspace) = window.root::<Workspace>().flatten() else { return };
        let view = workspace.update(cx, |it, cx| it.show_page(DISK.id, window, cx));
        if let Some(page) = view.and_then(|it| it.downcast::<DiskPage>().ok()) {
            page.update(cx, |page, cx| page.follow(link, cx));
        }
    });
}

impl DiskPage {
    pub(crate) fn follow(&mut self, link: Link, cx: &mut Context<Self>) {
        let section = match link {
            Link::Checkout(top) => {
                self.open_checkout(top, cx);
                Section::Folders
            }
            Link::Tools => Section::Tools,
            Link::Volume => Section::Volume,
        };
        self.go(section, cx);
        self.set_filter("", cx);
    }
}
