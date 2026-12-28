//! Something that is said on a tab: its mark, the Inbox and, by whoever hears of
//! it, a notice.

use gpui::{App, WindowHandle};
use overterm_agents::attention::{Mark, Source};
use overterm_layout::{PaneId, TabId};
use overterm_window::Workspace;

/// Something was said of a tab: which one, and whether its mark is another by it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Said {
    pub tab: TabId,
    pub is_marked: bool,
}

/// `None` where that is no news: the person has the tab before him, or it says
/// more than that already.
pub(crate) fn say_on(
    window: WindowHandle<Workspace>,
    (tab, pane): (TabId, PaneId),
    from: Source,
    words: &str,
    cx: &mut App,
) -> Option<Said> {
    let said = window.update(cx, |it, window, cx| {
        let mark = |it: &Workspace| it.attention(tab).map(|it| it.mark()).unwrap_or_default();
        let before = mark(it);
        let is_news = it.tell(pane, from, Mark::Done, words, window, cx);
        is_news.then(|| Said { tab, is_marked: mark(it) != before })
    });
    said.ok().flatten()
}
