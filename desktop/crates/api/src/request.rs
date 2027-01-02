//! A request open (Swift's `APIRequestModel` and `APIRequestView`): its file in
//! an editor, and over it a form. The editor's text is the request: every edit
//! in the form is an edit to that text, one step to undo, and what is typed in
//! the text comes back into the form. ⌘S saves the file as the editor saves any.

use std::path::PathBuf;

use gpui::{
    AppContext as _, ClickEvent, Context, Entity, EventEmitter, FocusHandle, Focusable,
    Subscription, WeakEntity, Window, prelude::*,
};
use overterm_api::bru::{BruFile, Pair};
use overterm_api::collection::Collection;
use overterm_api::request::{AuthMode, BodyMode, METHODS};
use overterm_editor::{EditorEvent, EditorPane, Look, Options, Save};
use overterm_field::{Field, FieldEvent, here};
use overterm_window::{ChromeTheme, Entry, MenuItem, Workspace};

use crate::form::{self, Kind, Part, Tab};
use crate::hub::Apis;

/// What a menu's line does to the request.
pub(crate) type Does = dyn Fn(&mut RequestView, &mut Window, &mut Context<RequestView>);

/// A menu's line: its words, whether it is the one now, what it does.
type Line = (String, bool, Box<Does>);

/// A row of a dictionary block.
pub struct Row {
    pub enabled: bool,
    pub key: Entity<Field>,
    pub value: Entity<Field>,
}

impl Row {
    fn pair(&self, cx: &gpui::App) -> Pair {
        let mut pair = Pair::new(self.key.read(cx).text(), self.value.read(cx).text());
        pair.enabled = self.enabled;
        pair
    }
}

/// A part of the tab shown: rows, or a text in an editor of its own.
pub enum Shown {
    Rows {
        block: String,
        rows: Vec<Row>,
    },
    Text {
        block: String,
        editor: Entity<EditorPane>,
    },
    /// An environment's secrets by name.
    Secrets {
        names: Vec<String>,
    },
}

impl Shown {
    pub fn block(&self) -> &str {
        match self {
            Shown::Rows { block, .. } | Shown::Text { block, .. } => block,
            Shown::Secrets { .. } => form::SECRETS,
        }
    }
}

/// What the page hears of a request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RequestEvent {
    /// Whether closing it would lose an edit.
    Unsaved(bool),
    /// ⌘S on a draft: its name to be asked.
    SaveDraft,
}

pub struct RequestView {
    pub path: PathBuf,
    pub kind: Kind,
    pub hub: Entity<Apis>,
    /// The file, the one thing that holds the request.
    pub editor: Entity<EditorPane>,
    /// The editor's text as the form last read it.
    pub file: BruFile,
    pub url: Entity<Field>,
    /// The Settings tab's timeout, in milliseconds.
    pub timeout: Entity<Field>,
    pub tab: Tab,
    pub shown: Vec<Shown>,
    /// The text itself in the form's place.
    pub shows_source: bool,
    /// The collection it is in, as the page read it.
    pub collection: Option<Collection>,
    pub focus: FocusHandle,
    pub(crate) window: WeakEntity<Workspace>,
    pub(crate) theme: ChromeTheme,
    /// The file couldn't be read: why.
    pub problem: Option<String>,
    /// The answer's text, read only, once there is one.
    pub response: Option<Entity<EditorPane>>,
    pub response_tab: crate::response::ResponseTab,
    /// The events list's place, and how many events it last followed to.
    pub(crate) events_scroll: gpui::ScrollHandle,
    pub(crate) events_followed: std::cell::Cell<usize>,
    pub showing: crate::response::Showing,
    /// The names the URL and headers use that nothing defines.
    pub undefined: Vec<String>,
    /// What the last thing done came to, until the next edit.
    pub said: Option<String>,
    /// The Schema tab's text, read only.
    pub schema: Option<Entity<EditorPane>>,
    /// The latest response's body as a picture, where it is an image.
    pub picture: Option<std::sync::Arc<gpui::Image>>,
    /// Where the gRPC methods' menu was asked for while they were being read:
    /// it opens there once they are.
    pub(crate) methods_asked: Option<gpui::Point<gpui::Pixels>>,
    _parts: Vec<Subscription>,
    _hears: Vec<Subscription>,
}

impl EventEmitter<RequestEvent> for RequestView {}

impl Focusable for RequestView {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl RequestView {
    pub fn new(
        path: PathBuf,
        hub: Entity<Apis>,
        collection: Option<Collection>,
        workspace: WeakEntity<Workspace>,
        theme: ChromeTheme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let platform = hub.read(cx).platform.clone();
        let options = Options { breadcrumb: false, ..Options::default() };
        let opened = path.clone();
        let editor =
            cx.new(|cx| EditorPane::open(opened, &platform, options, Look::default(), window, cx));
        let url = cx.new(|cx| Field::new("URL", cx).stops());
        let wishes = hub.read(cx).wishes;
        let placeholder = format!("App's — {} s", wishes.timeout);
        let timeout = cx.new(|cx| Field::new(placeholder, cx).stops());
        let kind = Kind::of(&path);
        let _hears = vec![
            here::subscribe(&editor, window, cx, Self::editor_said),
            here::subscribe(&url, window, cx, Self::url_said),
            here::subscribe(&timeout, window, cx, Self::timeout_said),
            here::observe(&hub, window, cx, |this: &mut Self, _, window, cx| {
                this.show_response(window, cx);
                this.methods_read(window, cx);
            }),
        ];
        Self {
            path,
            kind,
            hub,
            editor,
            file: BruFile::new(),
            url,
            timeout,
            tab: Tab::first(&BruFile::new(), kind),
            shown: Vec::new(),
            shows_source: false,
            collection,
            focus: cx.focus_handle(),
            window: workspace,
            theme,
            problem: None,
            response: None,
            response_tab: crate::response::ResponseTab::Body,
            events_scroll: gpui::ScrollHandle::new(),
            events_followed: std::cell::Cell::new(0),
            showing: crate::response::Showing::Latest,
            undefined: Vec::new(),
            said: None,
            schema: None,
            picture: None,
            methods_asked: None,
            _parts: Vec::new(),
            _hears,
        }
    }

    pub fn is_read(&self, cx: &gpui::App) -> bool {
        !self.editor.read(cx).is_reading()
    }

    pub fn is_unsaved(&self, cx: &gpui::App) -> bool {
        self.editor.read(cx).is_unsaved()
    }

    pub fn name(&self) -> String {
        let name = self.file.name();
        if !name.is_empty() && self.kind == Kind::Request {
            return name;
        }
        match self.kind {
            Kind::Folder => "Folder Settings".into(),
            Kind::Collection => "Collection Settings".into(),
            Kind::Environment => format!("Environment “{}”", self.environment_name()),
            Kind::Request => self
                .path
                .file_stem()
                .map(|it| it.to_string_lossy().into_owned())
                .unwrap_or_default(),
        }
    }

    pub fn apply(&mut self, theme: &ChromeTheme, cx: &mut Context<Self>) {
        self.theme = *theme;
        let colors = overterm_field::FieldColors {
            text: theme.text,
            dim: theme.text3,
            selection: theme.accent.opacity(0.3),
        };
        let mut fields = vec![self.url.clone()];
        for shown in &self.shown {
            if let Shown::Rows { rows, .. } = shown {
                for row in rows {
                    fields.extend([row.key.clone(), row.value.clone()]);
                }
            }
        }
        for field in fields {
            field.update(cx, |it, cx| {
                it.colors = colors;
                cx.notify();
            });
        }
        cx.notify();
    }

    fn editor_said(
        &mut self,
        _: &Entity<EditorPane>,
        event: &EditorEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            EditorEvent::Opened => {
                self.problem = None;
                let text = self.editor.read(cx).text().to_string();
                self.file = BruFile::parse(&text);
                self.tab = Tab::first(&self.file, self.kind);
                self.refresh(true, window, cx);
            }
            EditorEvent::NotOpened => {
                self.problem = Some("The file couldn't be read.".into());
                cx.notify();
            }
            EditorEvent::Changed => self.text_changed(window, cx),
            EditorEvent::Unsaved(unsaved) => {
                cx.emit(RequestEvent::Unsaved(*unsaved));
                cx.notify();
            }
            EditorEvent::Saved => cx.notify(),
            _ => {}
        }
    }

    /// The text changed: typed in the source, undone, read again from disk.
    /// What the form wrote itself comes back here too, and is no change.
    fn text_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.editor.read(cx).text().to_string();
        if text == self.file.text() {
            return;
        }
        self.file = BruFile::parse(&text);
        self.said = None;
        self.refresh(false, window, cx);
    }

    /// Applies `change` to the file and hands the new text to the editor.
    pub fn edit(
        &mut self,
        change: impl FnOnce(&mut BruFile),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut copy = self.file.clone();
        change(&mut copy);
        if copy == self.file {
            return;
        }
        self.file = copy;
        // What the last thing done said lasts until the next edit, the
        // form's as well as the text's.
        self.said = None;
        let text = self.file.text();
        self.editor.update(cx, |it, cx| it.set_text(text, window, cx));
        self.refresh(false, window, cx);
    }

    /// The form again from the file: only what differs, so the field typed
    /// in keeps its caret.
    fn refresh(&mut self, again: bool, window: &mut Window, cx: &mut Context<Self>) {
        let url = form::url_of(&self.file);
        if self.url.read(cx).text() != url {
            self.url.update(cx, |it, cx| it.set_text(&url, cx));
        }
        let timeout = self.file.request_timeout().map(|it| it.to_string()).unwrap_or_default();
        let typed: String =
            self.timeout.read(cx).text().chars().filter(char::is_ascii_digit).collect();
        if typed.parse::<i64>().ok() != self.file.request_timeout() {
            self.timeout.update(cx, |it, cx| it.set_text(&timeout, cx));
        }
        if !Tab::of(self.kind, &self.file).contains(&self.tab) {
            self.tab = Tab::first(&self.file, self.kind);
        }
        let parts = self.tab.parts(&self.file, self.kind);
        let same = !again
            && parts.len() == self.shown.len()
            && parts.iter().zip(&self.shown).all(|(part, shown)| {
                part.block() == shown.block()
                    && matches!(
                        (part, shown),
                        (Part::Pairs(_), Shown::Rows { .. })
                            | (Part::Text(_), Shown::Text { .. })
                            | (Part::Secrets, Shown::Secrets { .. })
                    )
            });
        if same {
            self.fill(window, cx);
        } else {
            self.make(parts, window, cx);
        }
        self.undefined = self.undefined_now(cx);
        cx.notify();
    }

    /// The shown parts made anew for the tab.
    fn make(&mut self, parts: Vec<Part>, window: &mut Window, cx: &mut Context<Self>) {
        self.shown.clear();
        self._parts.clear();
        for (at, part) in parts.into_iter().enumerate() {
            match part {
                Part::Secrets => {
                    self.shown.push(Shown::Secrets { names: self.file.secret_names() });
                }
                Part::Pairs(block) => {
                    let pairs = self.file.pairs(&block);
                    let rows = pairs.iter().map(|it| self.row(at, it, window, cx)).collect();
                    self.shown.push(Shown::Rows { block, rows });
                }
                Part::Text(block) => {
                    let text = form::text_of(&self.file, &block);
                    let language = form::language_in(&self.file, &block)
                        .and_then(overterm_syntax::Language::named);
                    let knower = (block == "body:graphql")
                        .then(|| crate::completing::knower(cx.entity().downgrade()));
                    let options = Options {
                        name: block.clone().into(),
                        language,
                        line_numbers: false,
                        breadcrumb: false,
                        knower,
                        ..Options::default()
                    };
                    let is_docs = block == form::DOCS;
                    let editor = cx.new(|cx| {
                        let mut pane =
                            EditorPane::with_text(text, options, Look::default(), window, cx);
                        // Docs read as they render, Markdown's signs kept in
                        // the text (a note's Live Preview).
                        if is_docs {
                            pane.set_live_preview(true, window, cx);
                        }
                        pane
                    });
                    let hears = here::subscribe(
                        &editor,
                        window,
                        cx,
                        move |this: &mut Self, editor, event, window, cx| {
                            if let EditorEvent::Changed = event {
                                this.text_typed(at, editor.clone(), window, cx);
                            }
                        },
                    );
                    self._parts.push(hears);
                    self.shown.push(Shown::Text { block, editor });
                }
            }
        }
    }

    fn row(&mut self, at: usize, pair: &Pair, window: &mut Window, cx: &mut Context<Self>) -> Row {
        let key = cx.new(|cx| {
            let mut field = Field::new("Name", cx).stops();
            field.set_text(&pair.key, cx);
            field
        });
        let value = cx.new(|cx| {
            let mut field = Field::new("Value", cx).stops();
            field.set_text(&pair.value, cx);
            field
        });
        for field in [&key, &value] {
            let hears =
                here::subscribe(field, window, cx, move |this: &mut Self, _, event, window, cx| {
                    if let FieldEvent::Changed = event {
                        this.rows_typed(at, window, cx);
                    }
                });
            self._parts.push(hears);
        }
        Row { enabled: pair.enabled, key, value }
    }

    /// The parts kept, their contents set to the file's where they differ.
    fn fill(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut remake = false;
        for shown in &self.shown {
            match shown {
                Shown::Rows { block, rows } => {
                    let pairs = self.file.pairs(block);
                    let typed: Vec<Pair> =
                        rows.iter().map(|it| it.pair(cx)).filter(|it| !it.key.is_empty()).collect();
                    if typed != pairs {
                        remake = true;
                    }
                }
                Shown::Secrets { names } => {
                    if *names != self.file.secret_names() {
                        remake = true;
                    }
                }
                Shown::Text { block, editor } => {
                    let text = form::text_of(&self.file, block);
                    let language = form::language_in(&self.file, block)
                        .and_then(overterm_syntax::Language::named);
                    let same = *editor.read(cx).text() == *text.as_str();
                    editor.update(cx, |it, cx| {
                        if !same {
                            it.set_text(text, window, cx);
                        }
                        if block == form::MESSAGE {
                            it.set_language(language, cx);
                        }
                    });
                }
            }
        }
        if remake {
            let parts = self.tab.parts(&self.file, self.kind);
            self.make(parts, window, cx);
        }
    }

    /// The timeout typed: its digits as the file's `settings { timeout }`,
    /// none the app's.
    fn timeout_said(
        &mut self,
        _: &Entity<Field>,
        event: &FieldEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let FieldEvent::Changed = event {
            let digits: String =
                self.timeout.read(cx).text().chars().filter(char::is_ascii_digit).collect();
            let typed = digits.parse::<i64>().ok();
            if typed != self.file.request_timeout() {
                self.edit(|file| file.set_request_timeout(typed), window, cx);
            }
        }
    }

    /// The host whose certificate the collection may let through: the URL's
    /// as it would be sent, an HTTPS one.
    pub fn secure_host(&self, cx: &gpui::App) -> Option<String> {
        let setup = self.hub.read(cx).setup(&self.ask());
        let context = crate::send::context(&setup);
        let plan = overterm_api::plan::make(&self.file, &context, &setup.boundary).ok()?;
        overterm_api::tls_exceptions::secure_host(&plan.url)
    }

    /// The collection lets `secure_host` through unchecked, or checks it
    /// again — Overterm's folder, never the collection's files.
    pub fn set_host_excepted(&mut self, excepted: bool, cx: &mut Context<Self>) {
        let (Some(host), Some(collection)) = (self.secure_host(cx), self.collection.as_ref())
        else {
            return;
        };
        let tls = self.hub.read(cx).tls();
        if let Err(why) = tls.set(excepted, &host, &collection.root) {
            self.said = Some(format!("The exception couldn't be kept: {why}"));
        }
        cx.notify();
    }

    fn url_said(
        &mut self,
        _: &Entity<Field>,
        event: &FieldEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            FieldEvent::Changed => {
                let typed = self.url.read(cx).text().to_owned();
                if typed != form::url_of(&self.file) {
                    self.edit(|file| form::type_url(file, &typed), window, cx);
                }
            }
            // Return is Swift's (`onSubmit`): an HTTP request sent, a
            // WebSocket connected, a gRPC server's methods read again. ⌘↩
            // never comes here (`url_box`).
            FieldEvent::Entered(_) if self.kind == Kind::Request => {
                if self.is_websocket() {
                    if !self.hub.read(cx).sockets.get(&self.path).is_some_and(|it| it.is_active()) {
                        self.connect(window, cx);
                    }
                } else if self.is_grpc() {
                    self.read_grpc_schema(true, cx);
                } else {
                    self.send(window, cx);
                }
            }
            _ => {}
        }
    }

    fn rows_typed(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Shown::Rows { block, rows }) = self.shown.get(at) else { return };
        let block = block.clone();
        let pairs: Vec<Pair> =
            rows.iter().map(|it| it.pair(cx)).filter(|it| !it.key.is_empty()).collect();
        self.edit(|file| form::set_pairs(file, &block, pairs), window, cx);
    }

    fn text_typed(
        &mut self,
        at: usize,
        editor: Entity<EditorPane>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Shown::Text { block, .. }) = self.shown.get(at) else { return };
        let block = block.clone();
        let text = editor.read(cx).text().to_string();
        if form::text_of(&self.file, &block) != text {
            self.edit(|file| form::set_text(file, &block, &text), window, cx);
        }
    }

    /// A row switched on or off.
    pub fn toggle_row(
        &mut self,
        at: usize,
        row: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(Shown::Rows { rows, .. }) = self.shown.get_mut(at)
            && let Some(row) = rows.get_mut(row)
        {
            row.enabled = !row.enabled;
        }
        self.rows_typed(at, window, cx);
    }

    pub fn remove_row(
        &mut self,
        at: usize,
        row: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(Shown::Rows { rows, .. }) = self.shown.get_mut(at)
            && row < rows.len()
        {
            rows.remove(row);
        }
        self.rows_typed(at, window, cx);
    }

    /// A row to type in: in the file once it has a name.
    pub fn add_row(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let row = self.row(at, &Pair::new("", ""), window, cx);
        let key = row.key.clone();
        if let Some(Shown::Rows { rows, .. }) = self.shown.get_mut(at) {
            rows.push(row);
        }
        window.focus(&key.focus_handle(cx), cx);
        cx.notify();
    }

    /// An environment's name, as the store keys its secrets: its file's.
    pub fn environment_name(&self) -> String {
        self.path.file_stem().map(|it| it.to_string_lossy().into_owned()).unwrap_or_default()
    }

    /// The collection an environment's file is of: the folder above its own.
    fn environment_root(&self) -> PathBuf {
        let folder = self.path.parent().and_then(|it| it.parent());
        folder.map(PathBuf::from).unwrap_or_default()
    }

    /// A variable of the environment made a secret: its value to the
    /// system's secret store now, its name into `vars:secret` and out of the
    /// file's `vars`.
    pub fn make_secret(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let mut copy = self.file.clone();
        let Some(value) = form::make_secret(&mut copy, name) else { return };
        let (root, environment) = (self.environment_root(), self.environment_name());
        self.hub.read(cx).secrets.set(Some(&value), &root, &environment, name);
        self.edit(|file| *file = copy, window, cx);
    }

    /// The offer under an auth field holding a credential as it is.
    pub fn secret_offer(&self, cx: &gpui::App) -> Option<form::SecretOffer> {
        if self.kind != form::Kind::Request
            && self.kind != form::Kind::Folder
            && self.kind != form::Kind::Collection
        {
            return None;
        }
        let environment = self.collection.as_ref().and_then(|it| self.hub.read(cx).environment(it));
        form::secret_offer(&self.file, form::auth_mode(&self.file, self.kind), environment)
    }

    /// Move to a Secret: the field's value kept as a secret of the
    /// environment picked, `{{name}}` put in its place — one edit to the
    /// buffer, made only once the secret is kept.
    pub fn move_to_secret(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(offer) = self.secret_offer(cx) else { return };
        let (Some(collection), Some(environment)) = (self.collection.clone(), offer.environment)
        else {
            self.said =
                Some("Pick an environment first: its secrets are where the value would go.".into());
            return cx.notify();
        };
        let value = self.file.value(&offer.field, &offer.block).unwrap_or_default();
        let value = value.trim().to_owned();
        // The request's and its folders' own variables win over the
        // environment's: a name one of them holds isn't the secret's.
        let mut shadowing = std::collections::BTreeMap::new();
        for folder in collection.folders_containing(&self.path) {
            if let Some(file) = overterm_api::collection::Collection::folder_file(&folder) {
                shadowing.extend(overterm_api::variables::Variables::map(
                    &file.pairs("vars:pre-request"),
                ));
            }
        }
        shadowing
            .extend(overterm_api::variables::Variables::map(&self.file.pairs("vars:pre-request")));
        let kept = self.hub.read(cx).add_secret(
            &collection,
            &environment,
            &offer.name,
            &value,
            &shadowing,
        );
        match kept {
            Ok(name) => {
                let (block, field) = (offer.block, offer.field);
                self.edit(
                    |file| file.set_value(&format!("{{{{{name}}}}}"), &field, &block),
                    window,
                    cx,
                );
                self.said = Some(format!(
                    "Moved to {{{{{name}}}}}, a secret of “{environment}” in the secret store — save the file to take the value out of it."
                ));
            }
            Err(why) => self.said = Some(why),
        }
        cx.notify();
    }

    /// A secret made a variable again: its value, read from the store, back in
    /// the file.
    pub fn make_plain(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (root, environment) = (self.environment_root(), self.environment_name());
        let value = self.hub.read(cx).secrets.value(&root, &environment, name).unwrap_or_default();
        self.edit(|file| form::make_plain(file, name, &value), window, cx);
    }

    pub fn show_tab(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        if self.tab != tab {
            self.tab = tab;
            self.refresh(true, window, cx);
            if tab == Tab::Schema {
                self.read_schema(false, cx);
                self.show_response(window, cx);
            }
        }
    }

    /// The text itself, or the form over it.
    pub fn toggle_source(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.shows_source = !self.shows_source;
        if self.shows_source {
            let focus = self.editor.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
        } else {
            window.focus(&self.focus, cx);
        }
        cx.notify();
    }

    pub fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.hub.read(cx).is_draft(&self.path) {
            return cx.emit(RequestEvent::SaveDraft);
        }
        let saved = self.editor.update(cx, |it, cx| it.save(window, cx));
        saved.detach();
    }

    fn on_save(&mut self, _: &Save, window: &mut Window, cx: &mut Context<Self>) {
        self.save(window, cx);
    }

    /// ⌘↩ sends, ⌘. stops.
    fn key(&mut self, event: &gpui::KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keys = &event.keystroke;
        if keys.modifiers != gpui::Modifiers::secondary_key(cx) {
            return;
        }
        match keys.key.as_str() {
            "enter" => self.send(window, cx),
            "." => self.stop(cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    // Menus.

    pub(crate) fn menu(&self, items: Vec<Line>, cx: &Context<Self>) -> Vec<Entry> {
        let view = cx.weak_entity();
        items
            .into_iter()
            .map(|(label, checked, does)| {
                let view = view.clone();
                let does: std::rc::Rc<Does> = does.into();
                Entry::Item(
                    MenuItem::new(label, move |window, cx| {
                        let does = does.clone();
                        let _ = view.update(cx, |it, cx| does(it, window, cx));
                    })
                    .checked(checked),
                )
            })
            .collect()
    }

    pub fn method_entries(&self, cx: &Context<Self>) -> Vec<Entry> {
        let now = self.file.method();
        let items = METHODS
            .iter()
            .map(|method| {
                let upper = method.to_uppercase();
                let checked = upper == now;
                let does: Box<Does> = Box::new(move |it, window, cx| {
                    it.edit(|file| file.set_method(method), window, cx)
                });
                (upper, checked, does)
            })
            .collect();
        self.menu(items, cx)
    }

    pub fn body_entries(&self, cx: &Context<Self>) -> Vec<Entry> {
        let now = self.file.body_mode();
        let items = BodyMode::ALL
            .into_iter()
            .filter(|it| *it != BodyMode::File)
            .map(|mode| {
                let does: Box<Does> = Box::new(move |it, window, cx| {
                    it.edit(|file| file.set_body_mode(mode), window, cx);
                    it.refresh(true, window, cx);
                });
                (mode.title().to_owned(), mode == now, does)
            })
            .collect();
        self.menu(items, cx)
    }

    pub fn auth_entries(&self, cx: &Context<Self>) -> Vec<Entry> {
        let kind = self.kind;
        let now = form::auth_mode(&self.file, kind);
        let items = form::auth_modes(kind)
            .into_iter()
            .map(|mode: AuthMode| {
                let does: Box<Does> = Box::new(move |it, window, cx| {
                    it.edit(|file| form::set_auth_mode(file, kind, mode), window, cx);
                    it.refresh(true, window, cx);
                });
                (mode.title().to_owned(), mode == now, does)
            })
            .collect();
        self.menu(items, cx)
    }

    /// The collection's environments, and none.
    pub fn environment_entries(&self, cx: &Context<Self>) -> Vec<Entry> {
        let Some(collection) = self.collection.clone() else { return Vec::new() };
        let now = self.hub.read(cx).environment(&collection);
        let root = collection.root.clone();
        let mut names: Vec<Option<String>> = vec![None];
        names.extend(collection.environments.iter().map(|it| Some(it.name.clone())));
        let items = names
            .into_iter()
            .map(|name| {
                let label = name.clone().unwrap_or_else(|| "No Environment".into());
                let checked = name == now;
                let root = root.clone();
                let does: Box<Does> = Box::new(move |it, _, cx| {
                    let name = name.clone();
                    it.hub.update(cx, |hub, cx| hub.pick(&root, name, cx));
                });
                (label, checked, does)
            })
            .collect();
        let mut entries = self.menu(items, cx);
        entries.extend(crate::marks::mark_entries(&self.hub, &collection, cx));
        entries
    }

    pub(crate) fn open_menu(
        &mut self,
        entries: Vec<Entry>,
        event: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at = event.position();
        let _ = self.window.update(cx, |it, cx| it.open_menu(entries, at, window, cx));
    }

    pub(crate) fn actions(
        &self,
        element: gpui::Stateful<gpui::Div>,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        element.on_action(cx.listener(Self::on_save)).on_key_down(cx.listener(Self::key))
    }
}
