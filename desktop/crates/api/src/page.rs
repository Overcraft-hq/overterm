//! One window's page: the collections of the checkout in front, the requests
//! open, and what the person does to them.
//!
//! - **It reads only while it is on screen.** Hidden, it reads no folder;
//!   what is open stays open.
//! - **Closing a request with an edit not saved asks first.**

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use gpui::{
    AppContext as _, Context, Entity, FocusHandle, Pixels, Point, Subscription, Task, WeakEntity,
    Window, prelude::*,
};
use overterm_api::collection::Collection;
use overterm_field::{Field, FieldEvent, here};
use overterm_platform::checkout_of;
use overterm_resource_list::{Cell, Column, Listing, Lists, Look};
use overterm_window::{ChromeTheme, Confirmation, Entry, Front, MenuItem, Workspace};

use crate::hub::Apis;
use crate::request::{RequestEvent, RequestView};
use crate::tree::{self, Line, Node};

/// How far below a checkout's top a collection is looked for: a monorepo's
/// docs app keeps one at frontend/apps/docs/api/bruno.
pub const DEPTH: usize = 6;

/// What a menu's line does to the page.
type Does = dyn Fn(&mut ApiPage, &mut Window, &mut Context<ApiPage>);

/// The list's one column: the tree's names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Col;

/// What the page has to show of the checkout in front.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Seen {
    /// Nothing was asked yet.
    Nothing,
    /// The tab in front is in no checkout.
    NoCheckout,
    Reading,
    Read,
}

pub struct ApiPage {
    /// A variable that another page has, while its collection is read.
    pub(crate) adding: Option<Task<()>>,
    pub hub: Entity<Apis>,
    pub window: WeakEntity<Workspace>,
    pub theme: ChromeTheme,
    pub focus: FocusHandle,
    pub filter: Entity<Field>,
    pub is_shown: bool,
    pub listing: Listing<Node, Col>,
    pub lines: Vec<Line>,
    /// The folders and collections folded away.
    pub folded: HashSet<PathBuf>,
    /// What the last thing done came to, until the next.
    pub said: Option<String>,
    /// The tab in front, and the checkout it is in.
    pub front: Front,
    pub top: Option<PathBuf>,
    pub collections: Vec<Collection>,
    pub seen: Seen,
    /// The requests open, and the one shown.
    pub requests: Vec<Entity<RequestView>>,
    pub request: Option<usize>,
    /// The name being typed, and what for.
    pub naming: Option<(crate::manage::Naming, Entity<Field>, Subscription)>,
    /// The last run, and whether it is shown in a request's place.
    pub run: Option<(Entity<crate::run::RunView>, Subscription)>,
    pub shows_run: bool,
    /// The mock strip's log is open.
    pub mock_log: bool,
    /// What the checkout offers to import, as the hub last found.
    pub found: Vec<overterm_api::discovery::Source>,
    /// The MCP inspector, and whether it is shown in a request's place.
    pub mcp_view: Option<Entity<crate::mcp_view::McpView>>,
    pub shows_mcp: bool,
    /// An MCP server's name and its command or URL, being typed.
    pub adding_mcp: Option<(Entity<Field>, Entity<Field>)>,
    reading: Option<Task<()>>,
    placing: Option<Task<()>>,
    /// A new request's address, until the checkout in front was read.
    pub(crate) wanted: Option<(String, gpui::AnyWindowHandle)>,
    /// Read again once the reading going on ends.
    is_due: bool,
    _requests: Vec<Subscription>,
    _hears: Vec<Subscription>,
}

impl ApiPage {
    pub fn new(
        hub: Entity<Apis>,
        workspace: WeakEntity<Workspace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let filter = cx.new(|cx| Field::new("Filter", cx));
        let own = cx.entity_id();
        cx.on_release(move |this, cx| this.hub.update(cx, |it, _| it.show(own, false))).detach();
        let _hears = vec![
            cx.observe(&hub, |this, _, cx| this.hub_changed(cx)),
            here::subscribe(&filter, window, cx, Self::filter_said),
        ];
        let mut listing = Listing::new(vec![Column::new(Col, "Requests", 320.0).unsorted()]);
        listing.has_folds = true;
        Self {
            hub,
            window: workspace,
            theme: ChromeTheme::default(),
            focus: cx.focus_handle(),
            filter,
            is_shown: false,
            listing,
            lines: Vec::new(),
            folded: HashSet::new(),
            adding: None,
            said: None,
            front: Front::default(),
            top: None,
            collections: Vec::new(),
            seen: Seen::Nothing,
            requests: Vec::new(),
            request: None,
            naming: None,
            run: None,
            shows_run: false,
            mock_log: false,
            found: Vec::new(),
            mcp_view: None,
            shows_mcp: false,
            adding_mcp: None,
            reading: None,
            placing: None,
            wanted: None,
            is_due: false,
            _requests: Vec::new(),
            _hears,
        }
    }

    pub fn set_shown(&mut self, is_shown: bool, cx: &mut Context<Self>) {
        if self.is_shown == is_shown {
            return;
        }
        self.is_shown = is_shown;
        let own = cx.entity_id();
        self.hub.update(cx, |it, _| it.show(own, is_shown));
        if is_shown {
            self.place(cx);
        }
        cx.notify();
    }

    pub fn apply(&mut self, theme: &ChromeTheme, cx: &mut Context<Self>) {
        self.theme = *theme;
        let colors = overterm_field::FieldColors {
            text: theme.text,
            dim: theme.text3,
            selection: theme.accent.opacity(0.3),
        };
        self.filter.update(cx, |it, cx| {
            it.colors = colors;
            cx.notify();
        });
        for request in &self.requests {
            request.update(cx, |it, cx| it.apply(theme, cx));
        }
        cx.notify();
    }

    fn hub_changed(&mut self, cx: &mut Context<Self>) {
        let found = self.top.as_ref().map(|top| self.hub.read(cx).discovered(top).to_vec());
        self.found = found.unwrap_or_default();
        for request in &self.requests {
            request.update(cx, |_, cx| cx.notify());
        }
        cx.notify();
    }

    fn filter_said(
        &mut self,
        _: &Entity<Field>,
        event: &FieldEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            FieldEvent::Changed => self.make(cx),
            FieldEvent::Escaped | FieldEvent::Entered(_) => window.focus(&self.focus, cx),
            FieldEvent::Copied(_) | FieldEvent::Pasted => {}
        }
    }

    // Where it looks.

    /// Another tab is in front: its checkout is read, while the page shows.
    pub fn look_at(&mut self, front: &Front, cx: &mut Context<Self>) {
        let is_other = self.front != *front;
        self.front = front.clone();
        if self.is_shown && is_other {
            self.place(cx);
        }
    }

    /// Finds the checkout of the tab in front, and reads it.
    pub(crate) fn place(&mut self, cx: &mut Context<Self>) {
        let Some(directory) = self.front.directory.clone() else {
            // No tab says where it is: what was read stays — My Requests
            // where nothing was.
            if self.top.is_none() {
                self.seen = Seen::NoCheckout;
                self.read(cx);
            }
            if self.reading.is_none() {
                self.takes_wanted(cx);
            }
            return cx.notify();
        };
        let home = self.hub.read(cx).platform.folders().path(overterm_platform::Folder::Home);
        let home = home.to_owned();
        let found = cx.background_executor().spawn(async move {
            let top = checkout_of(&directory, Some(&home));
            // A folder in no checkout is no place to look: it may be a whole disk.
            top.join(".git").symlink_metadata().is_ok().then_some(top)
        });
        self.placing = Some(cx.spawn(async move |this, cx| {
            let top = found.await;
            let _ = this.update(cx, |this, cx| {
                this.placing = None;
                this.set_top(top, cx);
            });
        }));
    }

    /// The checkout whose collections are shown.
    pub fn set_top(&mut self, top: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.top != top {
            self.top = top;
            self.collections.clear();
            self.seen = Seen::Nothing;
        }
        if self.top.is_none() {
            self.seen = Seen::NoCheckout;
            self.make(cx);
        }
        self.read(cx);
    }

    /// The checkout's collections read again, off this thread.
    /// A tab in no checkout shows My Requests: the person's own, in
    /// Overterm's folder.
    pub fn read(&mut self, cx: &mut Context<Self>) {
        if !self.is_shown {
            return;
        }
        let top = self.top.clone();
        let personal = self.hub.read(cx).personal_root();
        if self.reading.is_some() {
            self.is_due = true;
            return;
        }
        if self.collections.is_empty() && top.is_some() {
            self.seen = Seen::Reading;
        }
        let read = cx.background_executor().spawn(async move {
            match top {
                Some(top) => read_collections(&top),
                None => Collection::personal_all(&personal),
            }
        });
        self.reading = Some(cx.spawn(async move |this, cx| {
            let collections = read.await;
            let _ = this.update(cx, |this, cx| {
                this.reading = None;
                this.collections = collections;
                if this.top.is_some() {
                    this.seen = Seen::Read;
                }
                let read = this.collections.clone();
                let top = this.top.clone();
                this.hub.update(cx, |it, cx| {
                    it.refresh_mocks(&read, cx);
                    it.reload_mcp(top.as_deref(), cx);
                    if let Some(top) = &top {
                        it.discover(top, cx);
                    }
                });
                this.tell_requests(cx);
                this.make(cx);
                if std::mem::take(&mut this.is_due) {
                    this.read(cx);
                } else if this.placing.is_none() {
                    this.takes_wanted(cx);
                }
            });
        }));
        cx.notify();
    }

    /// Each request open hears of its collection as read now.
    fn tell_requests(&mut self, cx: &mut Context<Self>) {
        for request in &self.requests {
            let path = self.hub.read(cx).place(&request.read(cx).path);
            let collection = tree::collection_of(&self.collections, &path).cloned();
            request.update(cx, |it, cx| {
                it.collection = collection;
                cx.notify();
            });
        }
    }

    /// The lines again, from what is read now.
    pub fn make(&mut self, cx: &mut Context<Self>) {
        let filter = self.filter.read(cx).text().to_owned();
        let lines = tree::lines(&self.collections, &self.folded, &filter);
        let nodes: HashSet<Node> = lines.iter().map(|it| it.node.clone()).collect();
        self.listing.chosen.keep(|it| nodes.contains(it));
        self.lines = lines;
        cx.notify();
    }

    pub fn chosen(&self) -> Option<&Node> {
        self.listing.chosen.lead()
    }

    /// The collection the chosen line is in, else the first.
    pub fn collection(&self) -> Option<&Collection> {
        let chosen = self.chosen().map(Node::path);
        chosen
            .and_then(|path| tree::collection_of(&self.collections, path))
            .or(self.collections.first())
    }

    pub fn toggle(&mut self, node: &Node, cx: &mut Context<Self>) {
        let path = node.path().to_owned();
        if !self.folded.remove(&path) {
            self.folded.insert(path);
        }
        self.make(cx);
    }

    // Requests.

    /// The request at `path` open and shown, made where it isn't open yet.
    pub fn open(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<RequestView> {
        let found = self.requests.iter().position(|it| it.read(cx).path == path);
        let at = match found {
            Some(at) => at,
            None => {
                let place = self.hub.read(cx).place(path);
                let collection = tree::collection_of(&self.collections, &place).cloned();
                let (hub, workspace, theme) = (self.hub.clone(), self.window.clone(), self.theme);
                let path = path.to_owned();
                let request = cx.new(|cx| {
                    RequestView::new(path, hub, collection, workspace, theme, window, cx)
                });
                let hears =
                    cx.subscribe_in(&request, window, |this, request, event, window, cx| {
                        match event {
                            // Saved: the tree says what the file says now.
                            RequestEvent::Unsaved(false) => this.read(cx),
                            RequestEvent::Unsaved(true) => cx.notify(),
                            RequestEvent::SaveDraft => {
                                let path = request.read(cx).path.clone();
                                this.ask_name(crate::manage::Naming::Draft(path), window, cx);
                            }
                        }
                    });
                self.requests.push(request);
                self._requests.push(hears);
                self.requests.len() - 1
            }
        };
        self.request = Some(at);
        self.shows_run = false;
        let request = self.requests[at].clone();
        let focus = request.read(cx).focus.clone();
        window.focus(&focus, cx);
        cx.notify();
        request
    }

    /// Closes the request; an edit not saved is asked about first.
    pub fn close_request(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(request) = self.requests.get(at).cloned() else { return };
        if !request.read(cx).is_unsaved(cx) {
            return self.forget_request(at, cx);
        }
        let name = request.read(cx).name();
        let asks = Confirmation {
            title: format!("Close “{name}” without saving?").into(),
            lines: vec!["Its edits that aren't saved are lost.".into()],
            button: "Close".into(),
            is_destructive: true,
            ..Confirmation::default()
        };
        let page = cx.weak_entity();
        let answered = move |yes: bool, _: &mut Window, cx: &mut gpui::App| {
            if yes {
                let _ = page.update(cx, |it, cx| {
                    let at = it.requests.iter().position(|it| *it == request);
                    if let Some(at) = at {
                        it.forget_request(at, cx);
                    }
                });
            }
        };
        let _ = self.window.update(cx, |it, cx| it.confirm(asks, answered, window, cx));
    }

    pub(crate) fn forget(&mut self, at: usize, cx: &mut Context<Self>) {
        self.forget_request(at, cx);
    }

    fn forget_request(&mut self, at: usize, cx: &mut Context<Self>) {
        if at >= self.requests.len() {
            return;
        }
        let gone = self.requests.remove(at);
        drop(self._requests.remove(at));
        // A draft closed unsaved is gone.
        let draft = gone.read(cx).path.clone();
        self.hub.update(cx, |it, _| it.discard_draft(&draft));
        // A WebSocket request's socket, a gRPC one's call, goes with it.
        let path = gone.read(cx).path.clone();
        self.hub.update(cx, |it, _| it.close_socket(&path));
        self.request = match self.requests.len() {
            0 => None,
            count => Some(at.min(count - 1)),
        };
        cx.notify();
    }

    /// What can be done to a line, for its menu.
    pub fn verbs(&self, node: &Node, cx: &Context<Self>) -> Vec<Entry> {
        let page = cx.weak_entity();
        let item = |label: &str, does: Box<Does>| {
            let page = page.clone();
            let does: std::rc::Rc<Does> = does.into();
            Entry::Item(MenuItem::new(label.to_owned(), move |window, cx| {
                let does = does.clone();
                let _ = page.update(cx, |it, cx| does(it, window, cx));
            }))
        };
        let mut entries = Vec::new();
        match node {
            Node::Request(path) => {
                let path = path.clone();
                entries.push(item(
                    "Open",
                    Box::new(move |it, window, cx| {
                        it.open(&path, window, cx);
                    }),
                ));
            }
            Node::Folder(path) => {
                let settings = path.join("folder.bru");
                entries.push(item(
                    "Folder Settings",
                    Box::new(move |it, window, cx| {
                        it.open(&settings, window, cx);
                    }),
                ));
            }
            Node::Collection(path) => {
                let settings = path.join("collection.bru");
                entries.push(item(
                    "Collection Settings",
                    Box::new(move |it, window, cx| {
                        it.open(&settings, window, cx);
                    }),
                ));
                entries.push(Entry::Line);
                entries.extend(self.mock_verbs(path, cx));
            }
        }
        entries.push(Entry::Line);
        for (label, verb) in self.more_verbs(node) {
            entries.push(item(
                &label,
                Box::new(move |it, window, cx| it.act(verb.clone(), window, cx)),
            ));
        }
        entries.push(Entry::Line);
        entries.push(item("Import…", Box::new(|it, window, cx| it.choose_import(window, cx))));
        entries.push(item("Reload", Box::new(|it, _, cx| it.read(cx))));
        entries
    }
}

/// The collections under `top`, each read whole.
pub fn read_collections(top: &Path) -> Vec<Collection> {
    Collection::find(top, DEPTH).iter().filter_map(|root| Collection::load(root)).collect()
}

impl Lists for ApiPage {
    type Name = Node;
    type Column = Col;

    fn listing(&self) -> &Listing<Node, Col> {
        &self.listing
    }

    fn listing_mut(&mut self) -> &mut Listing<Node, Col> {
        &mut self.listing
    }

    fn theme(&self) -> &ChromeTheme {
        &self.theme
    }

    fn focus(&self) -> &FocusHandle {
        &self.focus
    }

    fn count(&self) -> usize {
        self.lines.len()
    }

    fn name(&self, at: usize) -> Option<Node> {
        self.lines.get(at).map(|it| it.node.clone())
    }

    fn place(&self, name: &Node) -> Option<usize> {
        self.lines.iter().position(|it| it.node == *name)
    }

    fn look(&self, at: usize, _: &Context<Self>) -> Look {
        let Some(line) = self.lines.get(at) else { return Look::default() };
        let method = line.method.clone().unwrap_or_default();
        Look {
            depth: line.depth,
            is_open: line.is_open,
            spoken: format!("{method} {}", line.words).trim().to_owned().into(),
            ..Look::default()
        }
    }

    fn cell(&self, at: usize, _: &Col, _: &Context<Self>) -> Cell {
        let Some(line) = self.lines.get(at) else { return Cell::words("") };
        let theme = &self.theme;
        let method = line.method.as_deref().map(|method| {
            gpui::div()
                .flex_none()
                .w(gpui::px(40.0))
                .text_size(gpui::px(10.0))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(method_color(method, theme))
                .child(tree::short_method(method).to_owned())
        });
        let words = gpui::div()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .text_ellipsis()
            .whitespace_nowrap()
            .when(matches!(line.node, Node::Collection(_)), |it| {
                it.font_weight(gpui::FontWeight::SEMIBOLD)
            })
            .child(line.words.clone());
        let docs = line.has_docs.then(|| {
            gpui::div().flex_none().text_color(theme.text3).text_size(gpui::px(10.0)).child("docs")
        });
        Cell::drawn(
            gpui::div()
                .flex()
                .items_center()
                .gap(gpui::px(6.0))
                .children(method)
                .child(words)
                .children(docs),
        )
    }

    fn folded(&mut self, at: usize, _: bool, cx: &mut Context<Self>) {
        if let Some(line) = self.lines.get(at) {
            let node = line.node.clone();
            self.toggle(&node, cx);
        }
    }

    fn opened(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(line) = self.lines.get(at) else { return };
        match line.node.clone() {
            Node::Request(path) => {
                self.open(&path, window, cx);
            }
            node => self.toggle(&node, cx),
        }
    }

    fn menu(&self, chosen: &[Node], cx: &Context<Self>) -> Vec<Entry> {
        match chosen {
            [one] => self.verbs(one, cx),
            _ => Vec::new(),
        }
    }

    fn open_menu(
        &mut self,
        entries: Vec<Entry>,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let _ = self.window.update(cx, |it, cx| it.open_menu(entries, at, window, cx));
    }
}

/// A method's colour, as Bruno's sidebar gives it.
pub fn method_color(method: &str, theme: &ChromeTheme) -> gpui::Hsla {
    match method {
        "GET" => theme.green_text,
        "POST" => theme.accent,
        "PUT" | "PATCH" => theme.orange_text,
        "DELETE" => overterm_window::color(overterm_window::status::FAILED),
        _ => theme.text2,
    }
}

impl gpui::Focusable for ApiPage {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}
