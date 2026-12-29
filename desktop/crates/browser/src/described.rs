//! The column as a scenario reads it and presses it (issue-tracker#188).
//!
//! ```text
//! field #browser.address "http://localhost:5173"
//! row #browser.page.0 [selected] "http://localhost:5173"
//! button #browser.newPage "New Page"
//! button #browser.history [selected] "History"
//! list #browser.history.list
//!   row #browser.history.<id> "Vite App — localhost:5173"
//! status #browser.device "iPhone — 393 × 852"
//! status #browser.shields "on"
//! row #browser.download.<id> "report.pdf — Downloaded"
//! status #browser.elsewhere "Pages can’t be shown inside the window…"
//! ```
//!
//! Pressed: `browser.newPage`, `browser.history`, `browser.history.<id>`
//! (opens it), `browser.history.clear.<hour|today|all>`, `browser.device`
//! (on or off), `browser.device.rotate`, `browser.device.<preset>`,
//! `browser.page.<at>`, `browser.shields` (the site off or on again).

use gpui::{App, Context, Window};
use overterm_browser::device::PRESETS;
use overterm_browser::history::Range;
use overterm_window::Node;

use crate::column::{Column, ELSEWHERE};

impl Column {
    /// What it shows now, as text.
    pub(crate) fn nodes(&self, cx: &App) -> Vec<Node> {
        let mut nodes = Vec::new();
        if !overterm_webview::WebView::is_supported() {
            nodes.push(Node::new("status").id("browser.elsewhere").text(ELSEWHERE));
        }
        nodes.push(Node::new("field").id("browser.address").text(self.address().read(cx).text()));
        if let Some(pages) = self.pages() {
            for (at, page) in pages.list().iter().enumerate() {
                let mut node =
                    Node::new("row").id(&format!("browser.page.{at}")).text(&page.address);
                if at == pages.active_index() {
                    node = node.state("selected");
                }
                if page.locked {
                    node = node.state("locked");
                }
                nodes.push(node);
            }
        }
        nodes.push(Node::new("button").id("browser.newPage").text("New Page"));
        let history = Node::new("button").id("browser.history").text("History");
        nodes.push(if self.shows_history() { history.state("selected") } else { history });
        if self.shows_history() {
            let mut list = Node::new("list").id("browser.history.list");
            for entry in self.history_entries() {
                let title =
                    if entry.title.trim().is_empty() { entry.bare() } else { entry.title.clone() };
                list = list.child(
                    Node::new("row")
                        .id(&format!("browser.history.{}", entry.id))
                        .text(&format!("{title} — {}", entry.bare())),
                );
            }
            nodes.push(list);
        }
        if let Some(mode) =
            self.pages().and_then(|it| it.active()).and_then(|it| it.device.as_ref())
        {
            nodes.push(Node::new("status").id("browser.device").text(&mode.title()));
        }
        if let Some(on) = self.shields_here() {
            nodes.push(Node::new("status").id("browser.shields").text(if on {
                "on"
            } else {
                "off"
            }));
        }
        for item in self.downloads.items() {
            let words = format!("{} — {}", item.name, item.status());
            nodes.push(Node::new("row").id(&format!("browser.download.{}", item.id)).text(&words));
        }
        nodes
    }

    /// A press on one of its nodes; none when it has no such node.
    pub(crate) fn press(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Result<(), String>> {
        let rest = id.strip_prefix("browser.")?;
        match rest {
            "newPage" => self.new_page(&crate::keys::NewPage, window, cx),
            "history" => self.toggle_history(window, cx),
            "device" => self.toggle_device(cx),
            "device.rotate" => self.press_device(|it| it.rotate(), cx)?,
            "shields" => self.toggle_site_shields(cx),
            _ => {
                if let Some(range) = rest.strip_prefix("history.clear.") {
                    let range = match range {
                        "hour" => Range::LastHour,
                        "today" => Range::Today,
                        "all" => Range::All,
                        _ => return Some(Err(format!("nothing is {id}"))),
                    };
                    self.clear_history_now(range, cx);
                } else if let Some(entry) = rest.strip_prefix("history.") {
                    let url = self
                        .history_entries()
                        .iter()
                        .find(|it| it.id.to_string() == entry)
                        .map(|it| it.url.clone())?;
                    self.open_from_history_now(&url, window, cx);
                } else if let Some(at) = rest.strip_prefix("page.") {
                    let at: usize = at.parse().ok()?;
                    if self.pages().is_none_or(|it| at >= it.list().len()) {
                        return Some(Err(format!("nothing is {id}")));
                    }
                    self.select_page(at, window, cx);
                } else {
                    let preset = rest.strip_prefix("device.")?;
                    let preset = PRESETS.iter().find(|it| it.id == preset)?;
                    self.press_device(|it| it.choose(preset), cx)?;
                }
            }
        }
        cx.notify();
        Some(Ok(()))
    }
}
