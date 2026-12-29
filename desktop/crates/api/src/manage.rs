//! What the page does to a collection's files: a request or a folder made,
//! renamed, copied, put in the Trash (asked first); a collection made or
//! imported; a cURL command made a request; a folder's requests run.

use std::path::{Path, PathBuf};

use gpui::{AppContext as _, Context, Entity, Focusable as _, PathPromptOptions, Window};
use overterm_field::{Field, FieldEvent, here};
use overterm_window::Confirmation;

use crate::files;
use crate::page::ApiPage;
use crate::run::RunView;
use crate::tree::{self, Node};

/// What the name being typed is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Naming {
    /// A request in this folder (a collection's root, or one of its folders).
    Request(PathBuf),
    /// A GraphQL request in this folder.
    Graphql(PathBuf),
    /// A request to this address, in this folder.
    To(PathBuf, String),
    Folder(PathBuf),
    /// A request or a folder renamed.
    Rename(Node),
    /// A new collection in the checkout.
    Collection,
}

impl Naming {
    pub fn title(&self) -> &'static str {
        match self {
            Naming::Request(_) | Naming::Graphql(_) | Naming::To(..) => "New request's name",
            Naming::Folder(_) => "New folder's name",
            Naming::Rename(_) => "New name",
            Naming::Collection => "New collection's name",
        }
    }
}

impl ApiPage {
    /// The folder a new request or folder goes into: the chosen folder or
    /// collection, or the chosen request's folder.
    pub fn folder_of(&self, node: &Node) -> PathBuf {
        match node {
            Node::Request(path) => path.parent().map(Path::to_owned).unwrap_or_default(),
            Node::Folder(path) | Node::Collection(path) => path.clone(),
        }
    }

    /// A new request to what listens at `url`, in the collection that is chosen: asked for
    /// by name once the checkout of the tab in front is read, so nothing is written yet.
    pub fn request_to(&mut self, url: String, window: &mut Window, cx: &mut Context<Self>) {
        self.said = None;
        self.wanted = Some((url, window.window_handle()));
        self.place(cx);
    }

    /// The checkout in front was read, or there is none.
    pub(crate) fn takes_wanted(&mut self, cx: &mut Context<Self>) {
        let Some((url, window)) = self.wanted.take() else { return };
        let Some(collection) = self.collection() else {
            let why = "No collection to open it in: make one here, or import one, first.";
            self.said = Some(why.to_owned());
            return cx.notify();
        };
        let environment = self.hub.read(cx).environment(collection);
        let variables = crate::send::open_values(collection, environment.as_deref());
        let url = files::templated(&format!("{}/", url.trim_end_matches('/')), &variables);
        let naming = Naming::To(collection.root.clone(), url);
        let page = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| {
                page.update(cx, |it, cx| it.ask_name(naming, window, cx))
            });
        });
    }

    /// A field over the tree's foot for a name; Return does it, Escape doesn't.
    pub fn ask_name(&mut self, naming: Naming, window: &mut Window, cx: &mut Context<Self>) {
        let field = cx.new(|cx| Field::new(naming.title(), cx));
        if let Naming::Rename(node) = &naming {
            let name = self
                .lines
                .iter()
                .find(|it| it.node == *node)
                .map(|it| it.words.clone())
                .unwrap_or_default();
            field.update(cx, |it, cx| {
                it.set_text(&name, cx);
                it.select_all(cx);
            });
        }
        let hears = here::subscribe(&field, window, cx, Self::name_said);
        let focus = field.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        // Again once the press that asked has ended: the list takes the
        // keyboard on its release.
        window.defer(cx, move |window, cx| window.focus(&focus, cx));
        self.naming = Some((naming, field, hears));
        cx.notify();
    }

    fn name_said(
        &mut self,
        _: &Entity<Field>,
        event: &FieldEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            FieldEvent::Entered(_) => self.named(window, cx),
            FieldEvent::Escaped => {
                self.naming = None;
                window.focus(&self.focus, cx);
                cx.notify();
            }
            _ => {}
        }
    }

    /// The name typed, done.
    pub fn named(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((naming, field, _)) = self.naming.take() else { return };
        let name = field.read(cx).text().trim().to_owned();
        window.focus(&self.focus, cx);
        if name.is_empty() {
            return cx.notify();
        }
        let collection = |path: &Path| tree::collection_of(&self.collections, path).cloned();
        let mut reopen = Vec::new();
        let done = match &naming {
            Naming::Request(folder) => {
                files::new_request(collection(folder).as_ref(), folder, &name, None).map(Some)
            }
            Naming::Graphql(folder) => {
                let file = overterm_api::bru::BruFile::new_graphql_request(&name, "", 1);
                files::new_request(collection(folder).as_ref(), folder, &name, Some(file)).map(Some)
            }
            Naming::To(folder, url) => {
                let file = overterm_api::bru::BruFile::new_request(&name, "get", url, 1);
                files::new_request(collection(folder).as_ref(), folder, &name, Some(file)).map(Some)
            }
            Naming::Folder(parent) => files::new_folder(parent, &name).map(|_| None),
            Naming::Rename(node) => self.rename(node, &name, cx).map(|moved| {
                reopen = moved;
                None
            }),
            Naming::Collection => match self.top.clone() {
                Some(top) => {
                    let place = files::new_collection_place(&top, &name);
                    files::new_collection(&place, &name, "http://localhost:3000").map(|_| None)
                }
                None => Ok(None),
            },
        };
        match done {
            Ok(opened) => {
                self.said = None;
                self.read(cx);
                for path in reopen.iter().chain(opened.iter()) {
                    self.open(path, window, cx);
                }
            }
            Err(why) => self.said = Some(why.to_string()),
        }
        cx.notify();
    }

    /// A request open follows its file; one with an edit not saved isn't
    /// renamed under it.
    fn rename(
        &mut self,
        node: &Node,
        name: &str,
        cx: &mut Context<Self>,
    ) -> std::io::Result<Vec<PathBuf>> {
        let path = node.path().to_owned();
        let open: Vec<usize> = self
            .requests
            .iter()
            .enumerate()
            .filter(|(_, it)| it.read(cx).path.starts_with(&path))
            .map(|(at, _)| at)
            .collect();
        if open.iter().any(|at| self.requests[*at].read(cx).is_unsaved(cx)) {
            return Err(std::io::Error::other("Save it first: it has an edit not saved."));
        }
        let made = files::rename(&path, !matches!(node, Node::Request(_)), name)?;
        // What was open is opened again where it went.
        let moved: Vec<PathBuf> = open
            .iter()
            .rev()
            .map(|at| {
                let old = self.requests[*at].read(cx).path.clone();
                self.forget(*at, cx);
                match old.strip_prefix(&path) {
                    Ok(rest) if !rest.as_os_str().is_empty() => made.join(rest),
                    _ => made.clone(),
                }
            })
            .collect();
        Ok(moved)
    }

    /// A copy of the request beside it.
    pub fn duplicate(&mut self, path: &Path, cx: &mut Context<Self>) {
        let name = self
            .lines
            .iter()
            .find(|it| it.node.path() == path)
            .map(|it| it.words.clone())
            .unwrap_or_default();
        match files::duplicate(path, &name) {
            Ok(_) => self.read(cx),
            Err(why) => self.said = Some(why.to_string()),
        }
        cx.notify();
    }

    /// Put in the Trash, asked first; what of it is open closes.
    pub fn ask_delete(&mut self, node: Node, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(node, Node::Collection(_)) {
            return;
        }
        let name = self
            .lines
            .iter()
            .find(|it| it.node == node)
            .map(|it| it.words.clone())
            .unwrap_or_default();
        let what =
            if matches!(node, Node::Folder(_)) { "folder and its requests" } else { "request" };
        let asks = Confirmation {
            title: format!("Move “{name}” to the Trash?").into(),
            lines: vec![format!("The {what} can be put back from the Trash.").into()],
            button: "Move to Trash".into(),
            is_destructive: true,
            ..Confirmation::default()
        };
        let page = cx.weak_entity();
        let answered = move |yes: bool, _: &mut Window, cx: &mut gpui::App| {
            if yes {
                let _ = page.update(cx, |it, cx| it.delete(&node, cx));
            }
        };
        let _ = self.window.update(cx, |it, cx| it.confirm(asks, answered, window, cx));
    }

    fn delete(&mut self, node: &Node, cx: &mut Context<Self>) {
        let path = node.path().to_owned();
        let trash = self.hub.read(cx).platform.trash();
        match trash.put(&path) {
            Ok(_) => {
                let open: Vec<usize> = self
                    .requests
                    .iter()
                    .enumerate()
                    .filter(|(_, it)| it.read(cx).path.starts_with(&path))
                    .map(|(at, _)| at)
                    .collect();
                for at in open.into_iter().rev() {
                    self.forget(at, cx);
                }
                self.said = None;
                self.read(cx);
            }
            Err(why) => self.said = Some(format!("Not moved to the Trash: {why}")),
        }
        cx.notify();
    }

    /// A run, asked first where it is to production with the environment's
    /// name typed: a folder always (Swift's `runQuestion`).
    pub fn ask_run(&mut self, node: &Node, window: &mut Window, cx: &mut Context<Self>) {
        let path = node.path().to_owned();
        let Some(collection) = tree::collection_of(&self.collections, &path).cloned() else {
            return;
        };
        let Some(environment) = self.hub.read(cx).production(&collection) else {
            return self.run(node, cx);
        };
        let item =
            if path == collection.root { Some(&collection.tree) } else { collection.item(&path) };
        let Some(item) = item else { return };
        let requests = item.all_requests();
        let writes = requests
            .iter()
            .filter(|it| !crate::marks::reads(it.method.as_deref().unwrap_or("GET")))
            .count();
        let count = if requests.len() == 1 {
            "1 request".to_owned()
        } else {
            format!("{} requests", requests.len())
        };
        let changing = match writes {
            0 => String::new(),
            all if all == requests.len() => ", each of which may change something".into(),
            some => format!(", {some} of which may change something"),
        };
        let asks = Confirmation {
            title: format!("Run “{}” on production?", item.name).into(),
            scope: Some(crate::marks::scope(&environment, &collection.name).into()),
            is_grave: true,
            lines: vec![format!("{count}{changing}. Type “{environment}” to run them.").into()],
            typed: Some(environment.into()),
            button: "Run".into(),
            is_destructive: true,
            ..Confirmation::default()
        };
        let (page, node) = (cx.weak_entity(), node.clone());
        let answered = move |yes: bool, _: &mut Window, cx: &mut gpui::App| {
            if yes {
                let _ = page.update(cx, |it, cx| it.run(&node, cx));
            }
        };
        let _ = self.window.update(cx, |it, cx| it.confirm(asks, answered, window, cx));
    }

    /// The folder's or the collection's requests run, shown in place of a
    /// request.
    pub fn run(&mut self, node: &Node, cx: &mut Context<Self>) {
        let path = node.path().to_owned();
        let Some(collection) = tree::collection_of(&self.collections, &path).cloned() else {
            return;
        };
        let item =
            if path == collection.root { Some(&collection.tree) } else { collection.item(&path) };
        let Some(item) = item.cloned() else { return };
        if let Some(run) = &self.run {
            run.0.update(cx, |it, cx| it.stop(cx));
        }
        let snapshot = self.hub.read(cx).snapshot(&collection);
        let (hub, workspace, theme) = (self.hub.clone(), self.window.clone(), self.theme);
        let run = cx.new(|cx| RunView::new(&item, snapshot, hub, workspace, theme, cx));
        let hears = cx.observe(&run, |_, _, cx| cx.notify());
        self.run = Some((run, hears));
        self.shows_run = true;
        cx.notify();
    }

    /// A request made from the cURL command on the clipboard, in the folder.
    pub fn curl_on_clipboard(
        &mut self,
        folder: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = cx.read_from_clipboard().and_then(|it| it.text()).unwrap_or_default();
        self.curl(folder, &text, window, cx);
    }

    pub fn curl(&mut self, folder: &Path, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let file = match overterm_api::curl::parse(text) {
            Ok(file) => file,
            Err(why) => {
                self.said = Some(format!("No cURL command on the clipboard: {why}"));
                return cx.notify();
            }
        };
        let collection = tree::collection_of(&self.collections, folder).cloned();
        let name = file.name();
        let name = if name.is_empty() { "Request".to_owned() } else { name };
        let path = files::unique(&folder.join(format!("{}.bru", files::file_name(&name))), false);
        let name = path.file_stem().map(|it| it.to_string_lossy().into_owned()).unwrap_or(name);
        match files::new_request(collection.as_ref(), folder, &name, Some(file)) {
            Ok(path) => {
                self.said = None;
                self.read(cx);
                self.open(&path, window, cx);
            }
            Err(why) => self.said = Some(why.to_string()),
        }
        cx.notify();
    }

    /// An OpenAPI document, a Postman collection or a .http file picked from
    /// the system's dialog, written as a collection of its own in the
    /// checkout.
    pub fn choose_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let options = PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Import".into()),
        };
        let asks = cx.prompt_for_paths(options);
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(chosen))) = asks.await else { return };
            let Some(path) = chosen.into_iter().next() else { return };
            let _ = this.update(cx, |it, cx| it.import(&path, cx));
        })
        .detach();
    }

    /// `path` imported as a collection of its own in the checkout; what
    /// couldn't come across is said under the tree, not in an alert.
    pub fn import(&mut self, path: &Path, cx: &mut Context<Self>) -> Option<PathBuf> {
        let Some(top) = self.top.clone() else {
            self.said = Some("The tab in front is in no checkout to import into.".into());
            cx.notify();
            return None;
        };
        let import = match files::read_import(path) {
            Ok(import) => import,
            Err(why) => {
                self.said = Some(why);
                cx.notify();
                return None;
            }
        };
        let place = files::new_collection_place(&top, &import.name);
        let written = files::write_collection(&import, &place);
        let made = match written {
            Ok(folder) => {
                let mut notes = import.notes.clone();
                notes.insert(0, format!("Imported “{}”.", import.name));
                self.said = Some(notes.join(" "));
                self.read(cx);
                Some(folder)
            }
            Err(why) => {
                self.said = Some(why.to_string());
                None
            }
        };
        cx.notify();
        made
    }

    /// The menu's lines for a line of the tree, beyond Open and Reload.
    pub fn more_verbs(&self, node: &Node) -> Vec<(String, Verb)> {
        let folder = self.folder_of(node);
        let mut verbs = vec![
            ("New Request".into(), Verb::Name(Naming::Request(folder.clone()))),
            ("New GraphQL Request".into(), Verb::Name(Naming::Graphql(folder.clone()))),
            ("New Folder".into(), Verb::Name(Naming::Folder(folder.clone()))),
            ("New Request from cURL on the Clipboard".into(), Verb::Curl(folder)),
        ];
        match node {
            Node::Request(path) => {
                verbs.push(("Rename…".into(), Verb::Name(Naming::Rename(node.clone()))));
                verbs.push(("Duplicate".into(), Verb::Duplicate(path.clone())));
                verbs.push(("Move to Trash…".into(), Verb::Delete(node.clone())));
            }
            Node::Folder(_) => {
                verbs.push(("Run Folder".into(), Verb::Run(node.clone())));
                verbs.push(("Rename…".into(), Verb::Name(Naming::Rename(node.clone()))));
                verbs.push(("Move to Trash…".into(), Verb::Delete(node.clone())));
            }
            Node::Collection(root) => {
                verbs.push(("Run Collection".into(), Verb::Run(node.clone())));
                let collection = self.collections.iter().find(|it| it.root == *root);
                for environment in
                    collection.map(|it| it.environments.as_slice()).unwrap_or_default()
                {
                    let label = format!("Open Environment “{}”", environment.name);
                    verbs.push((label, Verb::Open(environment.path.clone())));
                }
            }
        }
        verbs
    }

    pub fn act(&mut self, verb: Verb, window: &mut Window, cx: &mut Context<Self>) {
        match verb {
            Verb::Name(naming) => self.ask_name(naming, window, cx),
            Verb::Curl(folder) => self.curl_on_clipboard(&folder, window, cx),
            Verb::Duplicate(path) => self.duplicate(&path, cx),
            Verb::Delete(node) => self.ask_delete(node, window, cx),
            Verb::Run(node) => self.ask_run(&node, window, cx),
            Verb::Open(path) => {
                self.open(&path, window, cx);
            }
        }
    }
}

/// What a line of the tree's menu does.
#[derive(Clone, Debug)]
pub enum Verb {
    Name(Naming),
    Curl(PathBuf),
    Duplicate(PathBuf),
    Delete(Node),
    Run(Node),
    /// A file of the collection's opened: an environment.
    Open(PathBuf),
}
