//! All servers of the app, and a text that is open in one.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use overterm_platform::process::{Environment, Processes};
use overterm_platform::{Folder, Platform};
use overterm_text::{Change, Rope, Splice};
use serde_json::{Value, json};

use crate::abilities::Abilities;
use crate::answer::{Answer, Fault, Promise, promise};
use crate::answers::{
    About, Completions, Diagnostic, Fold, Hover, Location, SignatureHelp, Symbol,
};
use crate::edits::{Open, WorkspaceEdit, in_order};
use crate::environment::Scratch;
use crate::find::{Launch, Places};
use crate::host::{Host, Limits};
use crate::list;
use crate::server::{Outcome, Question, Server, Status, Texts};
use crate::{lock, uri};

/// The app's language servers: one for each checkout and language, shared by
/// all texts of it. Kept as long as the app runs.
///
/// Dropped, all of them are told to end; [`shutdown`](Self::shutdown) also
/// waits for it.
#[derive(Debug)]
pub struct Servers {
    host: Arc<Host>,
    servers: Mutex<HashMap<(&'static str, PathBuf), Arc<Server>>>,
    /// Where none may start: Terraform's, by their folders.
    held: Mutex<HashSet<PathBuf>>,
    next: AtomicU64,
}

impl Servers {
    /// `environment` is that of the person's login shell: where their programs
    /// are, and what each server's own is made from. `processes` ends what is
    /// left if the app dies.
    ///
    /// In an isolated run no server starts but those given with
    /// [`set_program`](Self::set_program).
    pub fn new(platform: &Platform, processes: Processes, environment: Environment) -> Self {
        let folders = platform.folders();
        let home = folders.path(Folder::Home);
        let scratch = Scratch::new(folders.path(Folder::Cache).join("language-servers/terraform"));
        let places = Places::of(&environment, home, processes.clone());
        let mut host = Host::new(processes, environment, places, home, scratch);
        host.is_guarded = platform.is_isolated();
        Self {
            host: Arc::new(host),
            servers: Mutex::default(),
            held: Mutex::default(),
            next: AtomicU64::new(1),
        }
    }

    /// Other times than the app's: for tests, before anything is opened.
    #[must_use]
    pub fn with_limits(mut self, limits: Limits) -> Self {
        if let Some(host) = Arc::get_mut(&mut self.host) {
            host.limits = limits;
        }
        self
    }

    /// Starts what is installed on this computer in an isolated run too: for
    /// the tests with real servers, before anything is opened.
    #[must_use]
    pub fn with_installed(mut self) -> Self {
        if let Some(host) = Arc::get_mut(&mut self.host) {
            host.is_guarded = false;
        }
        self
    }

    /// The program for one of the languages (`go`, `typescript`, `python`,
    /// `rust`, `swift`, `c`, `json`, `yaml`, `bash`, `php`, `terraform`),
    /// whatever else is here; nothing to look for one again. Servers that run
    /// go on; one that was given up on gets another chance.
    ///
    /// This is a setting of the person's. It never comes from a checkout.
    pub fn set_program(&self, language: &str, program: Option<(PathBuf, Vec<String>)>) {
        let mut programs = lock(&self.host.programs);
        match program {
            Some((program, arguments)) => {
                programs.insert(language.to_owned(), Launch::new(program, arguments));
            }
            None => {
                programs.remove(language);
            }
        }
        drop(programs);
        self.host.forgive(language);
    }

    /// The `terraform` its language server runs, from the next start.
    pub fn set_terraform(&self, program: Option<PathBuf>) {
        *lock(&self.host.terraform) = program;
    }

    /// Whether a server is known for a file of this name, be it here or not.
    pub fn knows(path: &Path) -> bool {
        list::spec(path).is_some()
    }

    /// The folder that a Terraform file's server is started for: with every root in
    /// it, whose providers it starts. None for any other file. It looks at the disk.
    pub fn starts_providers_in(path: &Path) -> Option<PathBuf> {
        let (spec, _) = list::spec(path).filter(|it| it.0.is_terraform)?;
        spec.root(&uri::tidied(path))
    }

    /// Whether that is what a file's server does.
    pub fn starts_providers(path: &Path) -> bool {
        list::spec(path).is_some_and(|it| it.0.is_terraform)
    }

    /// Ends the Terraform server of a [folder](Self::starts_providers_in) at once, with the
    /// providers it has started, and lets none start there before
    /// [`release_providers`](Self::release_providers). Texts that are open in it have none
    /// any more: they are to be opened again then.
    pub fn hold_providers(&self, root: &Path) {
        let mut servers = lock(&self.servers);
        lock(&self.held).insert(root.to_owned());
        servers.retain(|(_, at), server| {
            let is_it = server.spec.is_terraform && at == root;
            if is_it {
                server.hold();
            }
            !is_it
        });
    }

    pub fn release_providers(&self, root: &Path) {
        lock(&self.held).remove(root);
    }

    /// Opens a text with its language's server, which starts if it doesn't
    /// run; nothing where no server is known for the file.
    ///
    /// `path` is a full one. This looks at the folders above it: not for the
    /// interface's thread. The text may have changed when it is back, so tell
    /// it of the present one ([`OpenText::changed`] without splices). `wake`
    /// is called on another thread when [`diagnostics`](OpenText::diagnostics)
    /// or [`status`](OpenText::status) may be new, and not again before one of
    /// them was looked at.
    pub fn open(
        &self,
        path: &Path,
        text: &Rope,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Option<OpenText> {
        let (spec, language) = list::spec(path)?;
        let path = uri::tidied(path);
        let uri: Arc<str> = uri::of(&path)?.into();
        let root = spec.root(&path)?;
        let server = {
            let mut servers = lock(&self.servers);
            if spec.is_terraform && lock(&self.held).contains(&root) {
                return None;
            }
            servers.retain(|_, server| !server.is_unused() || Arc::strong_count(server) > 1);
            let new = || Arc::new(Server::new(self.host.clone(), spec, root.clone()));
            servers.entry((spec.id, root.clone())).or_insert_with(new).clone()
        };
        let owner = self.next.fetch_add(1, Ordering::Relaxed);
        server.open(path, &uri, language, text, (owner, Arc::new(wake)));
        Some(OpenText { server, uri, owner })
    }

    /// Ends all servers, in the protocol's order and then by force, and waits
    /// for it: some 5 seconds if they all hang. No other starts.
    pub fn shutdown(&self) {
        self.end();
        let servers: Vec<_> = lock(&self.servers).values().cloned().collect();
        let limit = self.host.limits.farewell * 7 / 2;
        let until = Instant::now() + limit;
        for server in servers {
            let mut state = server.state();
            while state.is_running() {
                let left = until.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    break;
                }
                state = server.wait(state, Some(left));
            }
        }
    }

    fn end(&self) {
        self.host.end();
        for server in lock(&self.servers).values() {
            // Taken once, so that none is between looking and waiting.
            drop(server.state());
            server.notify();
        }
    }
}

impl Drop for Servers {
    fn drop(&mut self) {
        self.end();
    }
}

/// A text that is open in an editor, with its language's server. Dropped, it
/// is closed there, once no other editor has it.
///
/// Nothing here waits: what a caller says goes in line, and what it asks comes
/// as an [`Answer`]. A question is of the text as it was last told. Questions
/// a server can't answer aren't put, and have an empty answer.
pub struct OpenText {
    server: Arc<Server>,
    uri: Arc<str>,
    owner: u64,
}

impl OpenText {
    /// The text is now `text`; `splices` are what
    /// [`Applied`](overterm_text::Applied) has, since the last time this was
    /// called. Without them, or if they don't fit, the whole text is told.
    pub fn changed(&self, splices: &[Splice], text: &Rope) {
        self.server.edit(&self.uri, self.owner, splices, text);
    }

    /// The text, as it was last told, is in its file.
    pub fn saved(&self) {
        self.server.save(&self.uri);
    }

    /// What the server has against the text, each where that is now.
    pub fn diagnostics(&self) -> Arc<[Diagnostic]> {
        let mut state = self.server.state();
        let document = state.texts.get_mut(&self.uri);
        document.map(|document| document.diagnostics(self.owner)).unwrap_or_default()
    }

    pub fn status(&self) -> Status {
        if let Some(document) = self.server.state().texts.get_mut(&self.uri) {
            document.looked(self.owner);
        }
        self.server.status()
    }

    /// Ends the server and starts it again: one that went wrong, that was
    /// given up on, or that wasn't here before. All texts of it go along.
    pub fn restart(&self) {
        self.server.restart();
    }

    /// Why the last one that ended by itself did, be another running or not.
    pub fn last_end(&self) -> Option<String> {
        self.server.last_end()
    }

    /// What a person calls the server (`gopls`), once it was found.
    pub fn server_name(&self) -> Option<String> {
        self.server.state().name.clone()
    }

    /// The programs that are looked for, the best first: what a person may
    /// install where there is none ([`Status::Missing`]).
    pub fn programs(&self) -> Vec<&'static str> {
        self.server.spec.programs()
    }

    /// The last lines it wrote to its stderr. They may say anything the
    /// checkout does: for the person, on this computer.
    pub fn log(&self) -> Vec<String> {
        self.server.log()
    }

    /// Whether the server wants to be asked for completions once this is
    /// typed.
    pub fn opens_completion(&self, typed: char) -> bool {
        self.server.state().abilities.opens_completion(typed)
    }

    /// The same for signatures; `is_shown` while one is.
    pub fn opens_signature(&self, typed: char, is_shown: bool) -> bool {
        self.server.state().abilities.opens_signature(typed, is_shown)
    }

    /// What may be typed at `at`; `typed` is the letter that was just typed,
    /// if that is why it is asked.
    pub fn completions(&self, at: usize, typed: Option<char>) -> Answer<Completions> {
        let mut asking = self.asking("textDocument/completion", |can| can.completion.is_some());
        asking.params = place(&asking, at, move |can| match typed {
            Some(typed) if can.opens_completion(typed) => {
                json!({"triggerKind": 2, "triggerCharacter": typed.to_string()})
            }
            _ => json!({"triggerKind": 1}),
        });
        self.ask(asking, |value, about| Ok(Completions::read(value, about)))
    }

    pub fn hover(&self, at: usize) -> Answer<Option<Hover>> {
        let mut asking = self.asking("textDocument/hover", |can| can.hover);
        asking.params = place(&asking, at, |_| Value::Null);
        self.ask(asking, |value, about| Ok(Hover::read(value, about)))
    }

    /// The signatures of the call `at` is in. `is_shown` while hints are.
    pub fn signatures(
        &self,
        at: usize,
        typed: Option<char>,
        is_shown: bool,
    ) -> Answer<Option<SignatureHelp>> {
        let mut asking = self.asking("textDocument/signatureHelp", |can| can.signature.is_some());
        asking.params = place(&asking, at, move |can| match typed {
            Some(typed) if can.opens_signature(typed, is_shown) => json!({
                "triggerKind": 2,
                "triggerCharacter": typed.to_string(),
                "isRetrigger": is_shown,
            }),
            // By hand, or the text changed under hints that are shown.
            _ => json!({"triggerKind": if is_shown { 3 } else { 1 }, "isRetrigger": is_shown}),
        });
        self.ask(asking, |value, _| {
            Ok(Some(SignatureHelp::read(value)).filter(|help| help.current().is_some()))
        })
    }

    pub fn definitions(&self, at: usize) -> Answer<Vec<Location>> {
        let mut asking = self.asking("textDocument/definition", |can| can.definition);
        asking.params = place(&asking, at, |_| Value::Null);
        self.ask(asking, |value, about| Ok(Location::read_all(value, about.encoding)))
    }

    pub fn references(&self, at: usize, with_declaration: bool) -> Answer<Vec<Location>> {
        let mut asking = self.asking("textDocument/references", |can| can.references);
        let context = move |_: &Abilities| json!({"includeDeclaration": with_declaration});
        asking.params = place(&asking, at, context);
        self.ask(asking, |value, about| Ok(Location::read_all(value, about.encoding)))
    }

    pub fn symbols(&self) -> Answer<Vec<Symbol>> {
        let asking = self.asking("textDocument/documentSymbol", |can| can.symbols);
        self.ask(asking, |value, about| Ok(Symbol::read_all(value, about)))
    }

    pub fn folds(&self) -> Answer<Vec<Fold>> {
        let asking = self.asking("textDocument/foldingRange", |can| can.folding);
        self.ask(asking, |value, _| Ok(Fold::read_all(value)))
    }

    /// What formats the text: one edit's changes. Empty where the server
    /// doesn't format, or has nothing to change.
    pub fn formatting(&self, tab: u32, with_spaces: bool) -> Answer<Vec<Change>> {
        let mut asking = self.asking("textDocument/formatting", |can| can.formatting);
        let uri = self.uri.clone();
        asking.params = Box::new(move |_, _| {
            let options = json!({"tabSize": tab, "insertSpaces": with_spaces});
            json!({"textDocument": {"uri": &*uri}, "options": options})
        });
        self.ask(asking, |value, about| in_order(about.changes(value)).ok_or(Fault::Unreadable))
    }

    /// Gives what is at `at` another name, everywhere in the checkout. The
    /// edit is checked and nothing is written: see [`WorkspaceEdit`].
    pub fn rename(&self, at: usize, name: &str) -> Answer<WorkspaceEdit> {
        let mut asking = self.asking("textDocument/rename", |can| can.rename);
        asking.otherwise = Err(Fault::Unable);
        let mut place = place(&asking, at, |_| Value::Null);
        let name = name.to_owned();
        // The edit is of the texts as the server has them when it is asked.
        let texts: Arc<Mutex<Vec<(PathBuf, Open)>>> = Arc::default();
        let kept = texts.clone();
        asking.params = Box::new(move |can, open| {
            let copy = |text: &crate::documents::Document| {
                let (path, version) = (text.path.clone(), text.version);
                (text.real.clone(), Open { path, version, text: text.text.clone() })
            };
            *lock(&kept) = open.values().filter(|text| text.is_told).map(copy).collect();
            let mut params = place(can, open);
            params["newName"] = name.as_str().into();
            params
        });
        let checkout = self.server.checkout.clone();
        self.ask(asking, move |value, about| {
            let texts = std::mem::take(&mut *lock(&texts));
            let open = |path: &Path, real: &Path| {
                let is_it = |(other, open): &&(PathBuf, Open)| open.path == path || other == real;
                texts.iter().find(is_it).map(|(_, open)| open.clone())
            };
            WorkspaceEdit::read(value, &checkout, about.encoding, open).map_err(Fault::Edit)
        })
    }

    fn asking<T: Default>(
        &self,
        method: &'static str,
        is_possible: fn(&Abilities) -> bool,
    ) -> Asking<T> {
        let text = self.server.state().texts.get(&self.uri).map(|document| document.text.clone());
        let uri = self.uri.clone();
        Asking {
            method,
            is_possible,
            otherwise: Ok(T::default()),
            text: text.unwrap_or_default(),
            params: Box::new(move |_, _| json!({"textDocument": {"uri": &*uri}})),
            uri: self.uri.clone(),
        }
    }

    fn ask<T: Send + 'static>(
        &self,
        asking: Asking<T>,
        read: impl FnOnce(&Value, &About) -> Result<T, Fault> + Send + 'static,
    ) -> Answer<T> {
        let (promise, answer) = promise();
        let question = Asked { asking, read, promise };
        let id = self.server.ask(&self.uri, Box::new(question));
        let server = self.server.clone();
        answer.or_take_back(move || server.take_back(id))
    }
}

impl Drop for OpenText {
    fn drop(&mut self) {
        self.server.close(&self.uri, self.owner);
    }
}

impl fmt::Debug for OpenText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OpenText").field("uri", &self.uri).finish_non_exhaustive()
    }
}

type Params = Box<dyn FnMut(&Abilities, &Texts) -> Value + Send>;

struct Asking<T> {
    method: &'static str,
    is_possible: fn(&Abilities) -> bool,
    /// The answer where the server doesn't do it.
    otherwise: Result<T, Fault>,
    /// The text it is about.
    text: Rope,
    params: Params,
    uri: Arc<str>,
}

/// Params that name a place in the text, with their `context`.
fn place<T>(
    asking: &Asking<T>,
    at: usize,
    context: impl Fn(&Abilities) -> Value + Send + 'static,
) -> Params {
    let (uri, text) = (asking.uri.clone(), asking.text.clone());
    Box::new(move |can, _| {
        let place = can.encoding.position(&text, at.min(text.len()));
        let mut params = json!({
            "textDocument": {"uri": &*uri},
            "position": {"line": place.line, "character": place.character},
        });
        let context = context(can);
        if !context.is_null() {
            params["context"] = context;
        }
        params
    })
}

struct Asked<T, R> {
    asking: Asking<T>,
    read: R,
    promise: Promise<T>,
}

impl<T, R> Question for Asked<T, R>
where
    T: Send,
    R: FnOnce(&Value, &About) -> Result<T, Fault> + Send,
{
    fn method(&self) -> &'static str {
        self.asking.method
    }

    fn is_possible(&self, abilities: &Abilities) -> bool {
        (self.asking.is_possible)(abilities)
    }

    fn params(&mut self, abilities: &Abilities, texts: &Texts) -> Value {
        (self.asking.params)(abilities, texts)
    }

    fn answer(self: Box<Self>, outcome: Outcome) {
        let Self { asking, read, promise } = *self;
        promise.keep(match outcome {
            Outcome::Said(value, encoding) => read(&value, &About { text: &asking.text, encoding }),
            Outcome::Impossible => asking.otherwise,
            Outcome::Fault(fault) => Err(fault),
        });
    }
}
