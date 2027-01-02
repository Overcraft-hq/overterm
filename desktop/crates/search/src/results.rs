//! Open Results in a Tab (Swift's `SearchResultsModel`, `SearchResultsView`): the search's
//! file contents kept open at the right of the window, so walking twenty matches is one
//! search — the overlay goes at its first pick, this list stays. Read only while it is on
//! screen: a search asked for while hidden runs when it shows again; Refresh asks again.

use std::path::PathBuf;

use gpui::accesskit::Role;
use gpui::{
    AnyView, App, AppContext as _, Context, Entity, FocusHandle, FontWeight, IntoElement, Render,
    SharedString, Task, WeakEntity, Window, div, prelude::*, px,
};
use overterm_e2e::Node;
use overterm_search::checkout::{ContentMatch, Found, Options};
use overterm_window::{About, ChromeTheme, Front, Icon, Panel, Stands, Workspace, panel_header};

use crate::read::{Reader, limits_for};

pub static RESULTS: About = About {
    id: "search",
    name: "Search",
    icon: Icon::SEARCH,
    key: None,
    stands: Stands::Right,
    commands: &[],
};

pub const OPEN_RESULTS: &str = "Open Results in a Tab";

/// The search kept open: what was asked, and what it found.
pub struct ResultsView {
    workspace: WeakEntity<Workspace>,
    reader: Option<Reader>,
    theme: ChromeTheme,
    focus: FocusHandle,
    query: String,
    options: Options,
    root: Option<PathBuf>,
    found: Option<Found<ContentMatch>>,
    /// The line picked last: it stays marked.
    picked: Option<(String, i64)>,
    shown: bool,
    /// Asked for while hidden: read once it shows.
    stale: bool,
    searching: Option<Task<()>>,
    /// How many searches began: a test's count.
    pub(crate) runs: usize,
}

/// The panel as a window has it.
pub struct Results(Entity<ResultsView>);

impl Results {
    pub fn new(reader: Option<Reader>, cx: &mut Context<Workspace>) -> Self {
        let workspace = cx.weak_entity();
        Self(cx.new(|cx| ResultsView {
            workspace,
            reader,
            theme: ChromeTheme::default(),
            focus: cx.focus_handle(),
            query: String::new(),
            options: Options::default(),
            root: None,
            found: None,
            picked: None,
            shown: false,
            stale: false,
            searching: None,
            runs: 0,
        }))
    }
}

impl ResultsView {
    /// The overlay's query, its switches and checkout, searched again here.
    pub fn open(&mut self, query: String, options: Options, root: PathBuf, cx: &mut Context<Self>) {
        (self.query, self.options, self.root) = (query, options, Some(root));
        (self.found, self.picked) = (None, None);
        self.run(cx);
    }

    /// Refresh: the same search again.
    pub fn run(&mut self, cx: &mut Context<Self>) {
        let (Some(reader), Some(root)) = (self.reader.clone(), self.root.clone()) else { return };
        if !self.shown {
            self.stale = true;
            return;
        }
        self.stale = false;
        self.runs += 1;
        let (query, options) = (self.query.clone(), self.options);
        let looks = async move { reader.search(&root, &query, limits_for(true), options).await };
        let looks = cx.background_executor().spawn(looks);
        self.searching = Some(cx.spawn(async move |this, cx| {
            let found = looks.await;
            let _ = this.update(cx, |this, cx| {
                this.found = Some(found);
                this.searching = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn set_shown(&mut self, shown: bool, cx: &mut Context<Self>) {
        self.shown = shown;
        if !shown {
            // Hidden mid-search: stopped, and read again when it shows.
            if self.searching.take().is_some() {
                self.stale = true;
            }
        } else if self.stale {
            self.run(cx);
        }
    }

    /// "12 lines in 4 files", or why there are none.
    pub fn summary(&self) -> String {
        if self.query.is_empty() {
            return "Nothing searched yet: Search Terminal & Files… opens results here.".into();
        }
        let Some(found) = &self.found else { return "Searching…".into() };
        if let Some(refused) = &found.refused {
            return refused.clone();
        }
        if found.failed {
            return "git couldn’t search this checkout.".into();
        }
        let lines = found.items.len();
        let mut files: Vec<&str> = found.items.iter().map(|it| it.path.as_str()).collect();
        files.dedup();
        let more = if found.cut { " — more there, not all shown" } else { "" };
        match lines {
            0 => format!("Nothing found for “{}”", self.query),
            _ => format!(
                "{lines} line{} in {} file{}{more}",
                if lines == 1 { "" } else { "s" },
                files.len(),
                if files.len() == 1 { "" } else { "s" }
            ),
        }
    }

    fn pick(&mut self, path: String, line: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else { return };
        self.picked = Some((path.clone(), line));
        let workspace = self.workspace.clone();
        window.defer(cx, move |window, cx| {
            crate::view::open_at(&workspace, &root.join(&path), line, window, cx);
        });
        cx.notify();
    }

    pub(crate) fn nodes(&self) -> Vec<Node> {
        let mut nodes = vec![
            Node::new("text").id("searchResults.summary").text(&self.summary()),
            Node::new("text").id("searchResults.query").text(&self.query),
            Node::new("button").id("searchResults.refresh").text("Refresh"),
        ];
        for found in self.found.iter().flat_map(|it| &it.items) {
            let id = format!("searchResults.line.{}:{}", found.path, found.line);
            let mut node = Node::new("row").id(&id).text(&found.text);
            if self.picked.as_ref() == Some(&(found.path.clone(), found.line)) {
                node = node.state("picked");
            }
            nodes.push(node);
        }
        nodes
    }

    fn press(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Result<(), String>> {
        if id == "searchResults.refresh" {
            self.run(cx);
            return Some(Ok(()));
        }
        let (path, line) = id.strip_prefix("searchResults.line.")?.rsplit_once(':')?;
        let line: i64 = line.parse().ok()?;
        let has =
            self.found.iter().flat_map(|it| &it.items).any(|it| it.path == path && it.line == line);
        if !has {
            return Some(Err(format!("nothing is {id}")));
        }
        self.pick(path.to_owned(), line, window, cx);
        Some(Ok(()))
    }
}

impl Render for ResultsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let refresh = div()
            .id("searchResults.refresh")
            .role(Role::Button)
            .aria_label("Refresh")
            .px(px(8.0))
            .rounded(px(5.0))
            .border_1()
            .border_color(theme.border)
            .cursor_pointer()
            .child("Refresh")
            .on_click(cx.listener(|this, _, _, cx| this.run(cx)));
        let header = panel_header("Search", "The search kept open", &theme).child(refresh);
        let mut rows: Vec<gpui::AnyElement> = Vec::new();
        let mut last: Option<&str> = None;
        let items: Vec<ContentMatch> = self.found.iter().flat_map(|it| it.items.clone()).collect();
        for (at, found) in items.iter().enumerate() {
            if last != Some(found.path.as_str()) {
                rows.push(
                    div()
                        .px(px(12.0))
                        .pt(px(8.0))
                        .text_size(px(11.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text2)
                        .child(found.path.clone())
                        .into_any_element(),
                );
                last = Some(found.path.as_str());
            }
            let picked = self.picked.as_ref() == Some(&(found.path.clone(), found.line));
            let (path, line) = (found.path.clone(), found.line);
            rows.push(
                div()
                    .id(("line", at))
                    .role(Role::ListItem)
                    .aria_label(SharedString::from(format!(
                        "{}:{} {}",
                        found.path, found.line, found.text
                    )))
                    .flex()
                    .gap(px(8.0))
                    .px(px(12.0))
                    .py(px(2.0))
                    .when(picked, |it| it.bg(theme.row_selected))
                    .cursor_pointer()
                    .child(
                        div()
                            .w(px(36.0))
                            .flex_none()
                            .text_color(theme.text3)
                            .child(found.line.to_string()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_family("monospace")
                            .child(found.text.trim().to_owned()),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.pick(path.clone(), line, window, cx)
                    }))
                    .into_any_element(),
            );
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .text_size(px(12.0))
            .track_focus(&self.focus)
            .child(header)
            .child(div().px(px(12.0)).pb(px(6.0)).text_color(theme.text3).child(self.summary()))
            .child(
                div()
                    .id("search results")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(rows),
            )
    }
}

impl Panel for Results {
    fn about(&self) -> &'static About {
        &RESULTS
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

    fn look_at(&self, _: &Front, _: &mut Window, _: &mut App) {}

    fn apply(&self, theme: &ChromeTheme, cx: &mut App) {
        let theme = *theme;
        self.0.update(cx, |it, cx| {
            it.theme = theme;
            cx.notify();
        });
    }

    /// Its button stands at the strip's end once something was searched.
    fn is_offered(&self, cx: &App) -> bool {
        !self.0.read(cx).query.is_empty()
    }

    fn nodes(&self, cx: &App) -> Vec<Node> {
        self.0.read(cx).nodes()
    }

    fn press(&self, id: &str, window: &mut Window, cx: &mut App) -> Option<Result<(), String>> {
        if !id.starts_with("searchResults.") {
            return None;
        }
        self.0.update(cx, |it, cx| it.press(id, window, cx))
    }
}
