//! Which roots are production: those that the person has marked, and no other. What
//! something is called says nothing by itself.
//!
//! He marks a root by its path, or many at once: by a pattern for whatever a root names, by
//! an AWS account, by a Kubernetes context. So a root is held against all of that
//! ([`About`]): its path, its workspace, both of its backends, its providers, the var files
//! that every run loads, and the profile that is set in the environment. Its branch is none
//! of it: that names the work and not where it goes.
//!
//! **There are three answers** ([`Answer`]): it is marked, it isn't, or it isn't known,
//! since what can't be read may be what is marked. Whoever acts for the person takes the
//! third for the first ([`Mark::is_production`]). Without any mark there is only one answer.
//!
//! **An expression isn't worked out.** `profile = var.profile` names nothing here, though
//! terraform finds a profile in it. A root that isn't marked says so
//! ([`Answer::NotMarked`]), for whoever marks by names to mark it by its path.
//!
//! The disk is asked one thing: whether a path that he has marked and the root's are one
//! folder, written in other letters or with a link on the way.

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf, is_separator};
use std::{fmt, io};

use regex::{Regex, RegexBuilder};
use same_file::Handle;

use crate::backend::{Backend, Identity, Settings, Workspaces};
use crate::disk::is_nothing;
use crate::disk::{Root, WRITTEN_DOWN};
use crate::said::escaped;

/// What a person has said of a root. Nothing else makes one production.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mark {
    /// He has marked it, or nobody knows that he hasn't.
    pub is_production: bool,
    /// It is the latter: not all of it can be read.
    pub is_not_known: bool,
    /// Whether things may be made there, where he has said so either way.
    pub is_writable: Option<bool>,
}

/// All that he has marked.
#[derive(Clone, Debug, Default)]
pub struct Marked {
    /// `terraform.roots`: by their paths from the checkout's top.
    roots: BTreeMap<String, Set>,
    /// `terraform.productionPattern`.
    pattern: Pattern,
    /// `terraform.productionAccounts`, as digits alone.
    accounts: BTreeSet<String>,
    /// One of those that is no account's number.
    odd_account: Option<String>,
    /// Those that `kubernetes.contexts` calls production.
    contexts: BTreeSet<String>,
}

/// An entry of `terraform.roots`. Its class only raises: `remote` lowers nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Set {
    pub is_production: bool,
    pub is_writable: Option<bool>,
}

#[derive(Clone, Debug, Default)]
enum Pattern {
    #[default]
    None,
    Is(Regex),
    /// It isn't one here, though it may be elsewhere (`prod(?!uct)`): nobody knows what is
    /// meant by it.
    Odd,
}

/// What he has said of one root by its path.
#[derive(Default)]
struct ByPath<'a> {
    set: Set,
    /// The path that makes it production, as he has it.
    by: Option<&'a String>,
    /// One of which the disk doesn't say whether it is the root's.
    unsure: Option<&'a String>,
}

/// What is known of a root, in one of its workspaces: each is judged by itself.
#[derive(Clone, Copy, Debug)]
pub struct About<'a> {
    pub checkout: &'a Path,
    /// From the checkout's top; `""` is the top.
    pub root: &'a str,
    /// `None` where nobody can say which it is, or will be.
    pub workspace: Option<&'a str>,
    pub files: Files<'a>,
    /// The files of values that a run is told to take, and those for its backend, by name.
    /// The ones that every run takes are the root's own.
    pub var_files: &'a [String],
    /// `AWS_PROFILE`, as terraform would be given it.
    pub profile: Option<&'a str>,
    /// Terragrunt is at work in the checkout: `live/` is where its units are, and no name.
    pub is_terragrunts: bool,
    /// The states that are production by another root, or by this one under another name:
    /// see [`States`].
    pub states: &'a [Reached],
}

/// What the files of a root say.
#[derive(Clone, Copy, Debug)]
pub enum Files<'a> {
    Of(&'a Root),
    /// They can't be read.
    NotRead,
    /// It is taken for a module, or for something of Terragrunt's: no state is reached from
    /// it, and only its path is asked about.
    NoRoot,
}

/// All that is said of a root at one moment, for whoever acts on it and tells him why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Judged {
    pub answer: Answer,
    /// Whether things may be made there, where he has said so either way.
    pub is_writable: Option<bool>,
    /// He marks roots at all, this one or others.
    pub has_marks: bool,
}

/// What stands beside a root's name wherever it is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Badge {
    Production,
    /// A mark may mean it, and nobody can say.
    MayBeProduction,
    /// Nor what his marks are.
    MarksNotRead,
}

impl fmt::Display for Badge {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(match self {
            Self::Production => "PRODUCTION",
            Self::MayBeProduction => "MAY BE PRODUCTION",
            Self::MarksNotRead => "MARKS NOT READ",
        })
    }
}

/// Whether a root is production.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Marked(Why),
    NotMarked {
        /// What could name one and has to be worked out: `provider aws profile`. Empty where
        /// nothing is marked by names.
        unseen: Vec<String>,
    },
    NotKnown(Unknown),
}

/// By what a root is production.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// He has said so of this root.
    Set,
    /// His pattern matches what it names: `workspace`, `prod`.
    Named(String, String),
    /// The pattern matches `AWS_PROFILE`, and nothing of the root's own.
    Profile(String),
    Account(String),
    /// Where a Kubernetes context of his stands, and its name.
    Context(String, String),
    /// It reaches the state of one that is, in this backend.
    State(String),
}

/// What isn't known, and may be what is marked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unknown {
    /// All that he has marked: it wasn't read, or one of it is nothing that can be read.
    Marks,
    /// `terraform.productionPattern` is no pattern.
    Pattern,
    /// This one in `terraform.productionAccounts` is no account.
    Account(String),
    /// These files of the root, by name. None: the folder itself.
    Files(Vec<String>),
    /// Whether this one in `terraform.roots` is the root's folder: the disk doesn't say.
    Folder(String),
    /// Which workspace is selected.
    Workspace,
}

/// One of his marks. It is what a state is remembered with, for the state is production no
/// longer than the mark stands.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum By {
    /// A root's path, as he has it.
    Root(String),
    Pattern(String),
    Account(String),
    Context(String),
}

/// The states that a mark has made production, each by one that did. A folder may get
/// another name, or be copied, and still reach the same state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct States(HashMap<Reached, By>);

/// A state as a root reaches it. Which store an `s3` means is often said to `init` alone, so
/// before that nobody knows it, and two that may be one are taken for one
/// ([`may_be`](Self::may_be)).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Reached {
    pub state: Identity,
    /// Where it is in whichever store has a bucket of that name. Of an `s3` alone.
    pub in_any_store: Option<String>,
    /// The folder of the root that reaches it, where its store isn't known yet.
    pub awaits_init: Option<PathBuf>,
}

impl From<Identity> for Reached {
    fn from(state: Identity) -> Self {
        Self { state, in_any_store: None, awaits_init: None }
    }
}

impl Reached {
    /// Whether the two are one state, or one of them may turn out to be the other.
    fn may_be(&self, other: &Self) -> bool {
        let is_unknown = self.awaits_init.is_some() || other.awaits_init.is_some();
        let is_there = self.in_any_store.is_some() && self.in_any_store == other.in_any_store;
        self.state == other.state || is_unknown && is_there
    }
}

/// Of a backend, what may have a name in it.
const OF_BACKENDS: [&str; 16] = [
    "bucket",
    "key",
    "prefix",
    "workspace_key_prefix",
    "organization",
    "hostname",
    "address",
    "endpoint",
    "container_name",
    "storage_account_name",
    "profile",
    "role_arn",
    "secret_suffix",
    "namespace",
    "config_context",
    "path",
];

/// Of a provider.
const OF_PROVIDERS: [&str; 5] =
    ["profile", "role_arn", "project", "subscription_id", "config_context"];

impl Marked {
    /// `roots` by their paths, as a person writes them: `.` is the top, and `./envs/prod/` is
    /// `envs/prod`. `contexts` are those that are production.
    pub fn new(
        roots: impl IntoIterator<Item = (String, Set)>,
        pattern: &str,
        accounts: impl IntoIterator<Item = String>,
        contexts: impl IntoIterator<Item = String>,
    ) -> Self {
        let mut marked = Self {
            pattern: Pattern::of(pattern),
            contexts: contexts.into_iter().collect(),
            ..Self::default()
        };
        for (path, set) in roots {
            let one = marked.roots.entry(plain(&path)).or_default();
            one.also(set);
        }
        for text in accounts.into_iter().filter(|text| !text.trim().is_empty()) {
            match account(&text) {
                Some(number) => _ = marked.accounts.insert(number),
                None => marked.odd_account = Some(text),
            }
        }
        marked
    }

    /// Whether he still says so.
    pub fn stands(&self, by: &By) -> bool {
        match by {
            By::Root(path) => self.roots.get(&*plain(path)).is_some_and(|set| set.is_production),
            By::Pattern(text) => matches!(&self.pattern, Pattern::Is(it) if it.as_str() == text),
            By::Account(number) => self.accounts.contains(number),
            By::Context(name) => self.contexts.contains(name),
        }
    }

    /// Nothing is production by any of it.
    pub fn is_nothing(&self) -> bool {
        self.misread().is_none()
            && !self.goes_by_names()
            && !self.roots.values().any(|root| root.is_production)
    }

    /// A mark that nobody understands: any root may be meant by it, and the person has to be
    /// told. Whoever acts for him does as if the marks weren't read.
    pub fn misread(&self) -> Option<Unknown> {
        if matches!(self.pattern, Pattern::Odd) {
            return Some(Unknown::Pattern);
        }
        self.odd_account.clone().map(Unknown::Account)
    }

    /// Those paths of his that lead to no folder in the checkout at `top`: he may have
    /// mistyped one, and has to be told where he looks at its roots. It changes no answer,
    /// for he marks roots for all his checkouts at once, and another repository has others.
    /// It asks the disk.
    pub fn unmet(&self, top: &Path) -> Vec<&str> {
        let is_none = |path: &str| matches!(folder(&top.join(path)), Ok(None));
        let is_unmet = |path: &&String| {
            is_none(path) && as_written(path).is_none_or(|written| is_none(&written))
        };
        self.roots.keys().filter(is_unmet).map(String::as_str).collect()
    }

    /// Whether a root may be production by what its files say.
    fn goes_by_names(&self) -> bool {
        matches!(self.pattern, Pattern::Is(_))
            || !self.accounts.is_empty()
            || !self.contexts.is_empty()
    }

    /// It asks the disk whether a path of his is the root's, so not where a window is drawn.
    pub fn judge(&self, root: &About<'_>) -> Judged {
        let by_path = self.by_path(root);
        let answer = self.answer_with(root, &by_path);
        Judged { answer, is_writable: by_path.set.is_writable, has_marks: self.has_any() }
    }

    /// What is said of a root while one of the marks is nothing that can be read: these are
    /// what can be. It isn't known whether it is production, and where he has closed it, it
    /// stays closed. They give no leave.
    pub fn while_not_read(&self, root: &About<'_>) -> Judged {
        let is_writable = self.by_path(root).set.is_writable.filter(|is_writable| !is_writable);
        Judged { is_writable, ..Judged::not_read() }
    }

    /// Whether he has said anything of any root, by whatever means.
    fn has_any(&self) -> bool {
        self.misread().is_some() || self.goes_by_names() || !self.roots.is_empty()
    }

    /// For whoever acts for the person. It asks the disk, as [`judge`](Self::judge) does.
    pub fn mark(&self, root: &About<'_>) -> Mark {
        self.judge(root).mark()
    }

    /// The same.
    pub fn answer(&self, root: &About<'_>) -> Answer {
        self.judge(root).answer
    }

    fn answer_with(&self, root: &About<'_>, by_path: &ByPath<'_>) -> Answer {
        let own = self.own(root, by_path, &backends(root));
        if let Some(why) = own.or_else(|| self.reached(root)) {
            return Answer::Marked(why);
        }
        if let Some(name) = root.profile.filter(|name| self.pattern.is_in(name)) {
            return Answer::Marked(Why::Profile(name.to_owned()));
        }
        let unsure = || by_path.unsure.map(|path| Unknown::Folder(path.to_owned()));
        match self.misread().or_else(unsure).or_else(|| self.hidden(root)) {
            Some(unknown) => Answer::NotKnown(unknown),
            None => Answer::NotMarked { unseen: self.unseen(root) },
        }
    }

    /// `Envs/Prod` is the folder `envs/prod` on some disks and another one on others, so the
    /// disk is asked whether they are one. It knows nothing of `gone/../envs/prod`, whose text
    /// says enough: either of the two counts.
    fn by_path(&self, root: &About<'_>) -> ByPath<'_> {
        let own = plain(root.root);
        // Not before there is something to hold it against: most people mark no path.
        let its_folder = OnceCell::new();
        let its_folder = || its_folder.get_or_init(|| folder(&root.checkout.join(&own)));
        let mut found = ByPath::default();
        for (path, set) in &self.roots {
            let is_it = as_written(path).is_some_and(|written| written == own)
                || match (its_folder(), folder(&root.checkout.join(path))) {
                    (Ok(Some(it)), Ok(Some(other))) => *it == other,
                    (Ok(None), _) | (_, Ok(None)) => false,
                    _ => {
                        found.unsure = found.unsure.or(set.holds_back().then_some(path));
                        false
                    }
                };
            if is_it {
                found.set.also(*set);
                found.by = found.by.or(set.is_production.then_some(path));
            }
        }
        found
    }

    /// What makes the state that the root has in `backend` production too, by whatever name
    /// a root reaches it. What the root's other backend names says nothing of this one, nor
    /// does the environment's profile, for one `export` would mark every state.
    fn by(&self, root: &About<'_>, by_path: &ByPath<'_>, backend: &Backend) -> Option<By> {
        Some(match self.own(root, by_path, std::slice::from_ref(backend))? {
            Why::Set => By::Root(by_path.by?.to_owned()),
            Why::Account(number) => By::Account(number),
            Why::Context(_, name) => By::Context(name),
            Why::Named(..) => match &self.pattern {
                Pattern::Is(pattern) => By::Pattern(pattern.as_str().to_owned()),
                _ => return None,
            },
            Why::Profile(_) | Why::State(_) => return None,
        })
    }

    /// By what is the root's own, with these backends of it.
    fn own(&self, root: &About<'_>, by_path: &ByPath<'_>, backends: &[Backend]) -> Option<Why> {
        self.named(root, backends).or_else(|| by_path.by.map(|_| Why::Set))
    }

    /// What could name one, and only terraform knows what it says.
    fn unseen(&self, root: &About<'_>) -> Vec<String> {
        let Files::Of(files) = root.files else { return Vec::new() };
        if !self.goes_by_names() {
            return Vec::new();
        }
        let said = |of: &str, names: &[&str], unsaid: &[&str]| -> Vec<String> {
            let names = unsaid.iter().filter(|name| names.contains(name));
            names.map(|name| format!("{of} {name}")).collect()
        };
        let backend = files.config.backend.iter();
        let backend = backend.flat_map(|it| said("backend", &OF_BACKENDS, &it.unsaid));
        let providers = files.config.providers.iter();
        let providers = providers
            .flat_map(|it| said(&format!("provider {}", it.name), &OF_PROVIDERS, &it.unsaid));
        backend.chain(providers).collect()
    }

    /// By something that it names.
    fn named(&self, root: &About<'_>, backends: &[Backend]) -> Option<Why> {
        let named = |what: &str, name: &str| self.by_name(what, name);
        let path = || {
            let below = root
                .root
                .strip_prefix("live")
                .filter(|rest| root.is_terragrunts && (rest.is_empty() || rest.starts_with('/')));
            let is_named = self.pattern.is_in(below.unwrap_or(root.root));
            is_named.then(|| Why::Named("path".to_owned(), root.root.to_owned()))
        };
        let why = root.workspace.and_then(|name| named("workspace", name)).or_else(path);
        let Files::Of(files) = root.files else { return why };
        why.or_else(|| backends.iter().find_map(|backend| self.of_backend(backend)))
            .or_else(|| {
                let mut all = files.var_files.iter().chain(root.var_files);
                all.find_map(|name| named("var file", name))
            })
            .or_else(|| {
                files.config.providers.iter().find_map(|provider| {
                    let what = format!("provider {}", provider.name);
                    self.of_settings(&what, &OF_PROVIDERS, &provider.settings)
                })
            })
            .or_else(|| {
                let roles = backends.iter().filter_map(|backend| backend.setting("role_arn"));
                let roles = roles.flat_map(crate::config::accounts);
                let mut all = files.config.accounts.iter().map(String::as_str).chain(roles);
                let is_one = |number: &&str| self.accounts.contains(*number);
                all.find(is_one).map(|number| Why::Account(number.to_owned()))
            })
    }

    fn by_name(&self, what: &str, name: &str) -> Option<Why> {
        self.pattern.is_in(name).then(|| Why::Named(what.to_owned(), name.to_owned()))
    }

    fn of_backend(&self, backend: &Backend) -> Option<Why> {
        self.of_settings("backend", &OF_BACKENDS, &backend.settings).or_else(|| {
            match &backend.workspaces {
                Workspaces::One(name) => self.by_name("backend workspace", name),
                Workspaces::Prefix(start) => {
                    let is_named = self.pattern.is_in(start);
                    is_named.then(|| Why::Named("backend workspaces".into(), format!("{start}*")))
                }
                Workspaces::Unsaid | Workspaces::Tags => None,
            }
        })
    }

    fn of_settings(&self, of: &str, names: &[&str], settings: &Settings) -> Option<Why> {
        let said = names.iter().filter_map(|name| Some((*name, settings.get(name)?)));
        let named = said.into_iter().find(|(_, value)| self.pattern.is_in(value));
        let named = named.map(|(name, it)| Why::Named(format!("{of} {name}"), it.clone()));
        named.or_else(|| {
            let context = settings.get("config_context").filter(|it| self.contexts.contains(*it));
            context.map(|it| Why::Context(format!("{of} config_context"), it.clone()))
        })
    }

    /// By a state that is production already.
    fn reached(&self, root: &About<'_>) -> Option<Why> {
        let states = backends(root).into_iter().flat_map(|it| {
            // As the files have it too: a store that they no longer name may be left for
            // Amazon's.
            let as_named = state_of(root, &it).map(Reached::from);
            reached(root, &it).into_iter().chain(as_named)
        });
        let mut marked = states.filter(|it| root.states.iter().any(|one| one.may_be(it)));
        marked.next().map(|it| Why::State(it.state.backend))
    }

    /// What can't be told, where it may be what is marked.
    fn hidden(&self, root: &About<'_>) -> Option<Unknown> {
        let goes_by_files = self.goes_by_names() || !root.states.is_empty();
        let files = match root.files {
            Files::NoRoot => return None,
            Files::NotRead if goes_by_files => return Some(Unknown::Files(Vec::new())),
            Files::NotRead => return None,
            Files::Of(files) => files,
        };
        let mut hidden = Vec::new();
        if goes_by_files {
            hidden.extend(files.config.unread.iter().chain(&files.config.half_read).cloned());
            // What `init` wrote down of the backend. The others of its files name nothing.
            let record = files.unread.iter().filter(|name| **name == WRITTEN_DOWN);
            hidden.extend(record.map(|name| (*name).to_owned()));
        }
        hidden.sort();
        hidden.dedup();
        if !hidden.is_empty() {
            return Some(Unknown::Files(hidden));
        }
        // Any workspace may be called what the pattern has, and have a state of its own.
        let needs_one = matches!(self.pattern, Pattern::Is(_)) || !root.states.is_empty();
        (root.workspace.is_none() && needs_one).then_some(Unknown::Workspace)
    }
}

impl Judged {
    /// While nobody knows what he has marked.
    pub fn not_read() -> Self {
        Self { answer: Answer::NotKnown(Unknown::Marks), is_writable: None, has_marks: true }
    }

    pub fn mark(&self) -> Mark {
        Mark {
            is_production: !matches!(self.answer, Answer::NotMarked { .. }),
            is_not_known: matches!(self.answer, Answer::NotKnown(_)),
            is_writable: self.is_writable,
        }
    }

    pub fn badge(&self) -> Option<Badge> {
        match self.answer {
            Answer::Marked(_) => Some(Badge::Production),
            Answer::NotKnown(Unknown::Marks) => Some(Badge::MarksNotRead),
            Answer::NotKnown(_) => Some(Badge::MayBeProduction),
            Answer::NotMarked { .. } => None,
        }
    }

    /// The answer in a sentence, for a person to read. That a root isn't marked is no news to one
    /// who marks none, and to one who does it is: he may have forgotten this one.
    pub fn words(&self) -> Option<String> {
        let is_news = self.has_marks || !matches!(self.answer, Answer::NotMarked { .. });
        is_news.then(|| sentence(&self.answer.to_string()))
    }
}

/// "Production: account 123456789012".
fn sentence(words: &str) -> String {
    let (first, rest) = words.split_at(words.chars().next().map_or(0, char::len_utf8));
    format!("{}{rest}", first.to_uppercase())
}

impl States {
    /// Keeps the states of `root` that a mark of his makes production.
    pub fn learn(&mut self, marked: &Marked, root: &About<'_>) {
        self.also(Self::of(marked, root), root);
    }

    /// Those alone. It asks the disk.
    pub fn of(marked: &Marked, root: &About<'_>) -> Self {
        let by_path = marked.by_path(root);
        let mut own = Self::default();
        for backend in backends(root) {
            let by = marked.by(root, &by_path, &backend);
            if let Some((state, by)) = reached(root, &backend).zip(by) {
                own.keep(state, by);
            }
        }
        own
    }

    /// Keeps `own`, which are those [`of`](Self::of) this root.
    pub fn also(&mut self, own: Self, root: &About<'_>) {
        let folder = folder_of(root);
        for (state, by) in own.0 {
            if state.awaits_init.is_none() && state.in_any_store.is_some() {
                // What may have been any store's until its init said whose it is.
                let awaits_init = Some(folder.clone());
                self.0.retain(|it, _| {
                    it.awaits_init != awaits_init || it.in_any_store != state.in_any_store
                });
            }
            self.keep(state, by);
        }
    }

    pub fn keep(&mut self, state: Reached, by: By) {
        if state.in_any_store.is_some() {
            // As it was written down before that was.
            self.0.remove(&state.state.clone().into());
        }
        self.0.insert(state, by);
    }

    /// Those whose marks still stand.
    pub fn under(&self, marked: &Marked) -> Vec<Reached> {
        let standing = self.0.iter().filter(|(_, by)| marked.stands(by));
        standing.map(|(state, _)| state.clone()).collect()
    }

    /// To be written down by whoever keeps them.
    pub fn iter(&self) -> impl Iterator<Item = (&Reached, &By)> {
        self.0.iter()
    }
}

fn backends(root: &About<'_>) -> Vec<Backend> {
    if let Files::Of(files) = root.files { files.backends() } else { Vec::new() }
}

fn folder_of(root: &About<'_>) -> PathBuf {
    root.checkout.join(root.root)
}

/// Which state a root reaches in one of its backends. `None` where nobody can say.
fn state_of(root: &About<'_>, backend: &Backend) -> Option<Identity> {
    backend.identity(root.workspace?, &folder_of(root))
}

/// The same, with the store that the root's `init` has said where its files name none.
fn reached(root: &About<'_>, backend: &Backend) -> Option<Reached> {
    let state = state_of(root, backend)?;
    if backend.kind != "s3" {
        return Some(state.into());
    }
    let in_any_store = |backend: &Backend| {
        let mut backend = backend.clone();
        backend.settings.remove("endpoint");
        Some(state_of(root, &backend)?.location)
    };
    let here = in_any_store(backend);
    let known = |state| Reached { state, in_any_store: here.clone(), awaits_init: None };
    if backend.setting("endpoint").is_some() {
        return Some(known(state));
    }
    let init = if let Files::Of(files) = root.files { files.written_down.as_ref() } else { None };
    let init = init.filter(|init| init.kind == backend.kind && in_any_store(init) == here);
    match init.and_then(|init| state_of(root, init)) {
        Some(state) => Some(known(state)),
        None => Some(Reached { awaits_init: Some(folder_of(root)), ..known(state) }),
    }
}

impl Set {
    fn holds_back(&self) -> bool {
        self.is_production || self.is_writable == Some(false)
    }

    /// Of two for one root what holds back more counts.
    fn also(&mut self, other: Self) {
        self.is_production |= other.is_production;
        self.is_writable = match (self.is_writable, other.is_writable) {
            (Some(false), _) | (_, Some(false)) => Some(false),
            (one, other) => one.or(other),
        };
    }
}

impl Pattern {
    /// Letters are the same large and small.
    fn of(text: &str) -> Self {
        let text = text.trim();
        if text.is_empty() {
            return Self::None;
        }
        RegexBuilder::new(text).case_insensitive(true).build().map_or(Self::Odd, Self::Is)
    }

    fn is_in(&self, name: &str) -> bool {
        matches!(self, Self::Is(pattern) if !name.is_empty() && pattern.is_match(name))
    }
}

/// A root's path as a checkout has it: `""` for the top. `\` is between two folders on
/// Windows, and a letter of a name elsewhere.
fn plain(path: &str) -> String {
    let parts = path.trim().split(is_separator).filter(|part| !matches!(*part, "" | "."));
    parts.collect::<Vec<_>>().join("/")
}

/// A [`plain`] path with each `..` worked out in the text alone, whatever is on the disk.
/// `None` for one that leads out of the checkout.
fn as_written(path: &str) -> Option<String> {
    let mut parts = Vec::new();
    for part in path.split('/').filter(|part| !part.is_empty()) {
        match part {
            ".." => _ = parts.pop()?,
            _ => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

/// Which folder a path leads to: two paths with the same one are one folder. `None` where
/// there is none.
fn folder(path: &Path) -> io::Result<Option<Handle>> {
    // Looked at before it is opened: a pipe would wait for somebody to write.
    let found = match path.metadata() {
        Ok(about) if !about.is_dir() => return Ok(None),
        Ok(_) => Handle::from_path(path),
        Err(error) => Err(error),
    };
    match found {
        Ok(folder) => Ok(Some(folder)),
        Err(error) if is_nothing(&error) => Ok(None),
        Err(error) => Err(error),
    }
}

/// An account's twelve digits, as people write them: `1234-5678-9012`. `None` for what is no
/// account.
fn account(text: &str) -> Option<String> {
    let digits: String = text.chars().filter(|it| !(it.is_whitespace() || *it == '-')).collect();
    let is_one = digits.len() == 12 && digits.bytes().all(|it| it.is_ascii_digit());
    is_one.then_some(digits)
}

/// As a person reads it of a root.
impl fmt::Display for Answer {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Marked(why) => write!(out, "production: {why}"),
            Self::NotMarked { unseen } if unseen.is_empty() => {
                out.write_str("not marked as production")
            }
            Self::NotMarked { unseen } => {
                let unseen = unseen.join(", ");
                write!(
                    out,
                    "not marked as production by what can be read; only terraform knows what \
                     this says: {}",
                    escaped(&unseen)
                )
            }
            Self::NotKnown(unknown) => write!(out, "may be production: {unknown}"),
        }
    }
}

impl fmt::Display for Why {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Set => out.write_str("set by hand in terraform.roots"),
            Self::Named(what, name) => write!(out, "{what} {}", escaped(name)),
            Self::Profile(name) => write!(out, "AWS_PROFILE {}", escaped(name)),
            Self::Account(number) => write!(out, "account {number}"),
            Self::Context(what, name) => {
                write!(out, "{what} {}, a Kubernetes context marked production", escaped(name))
            }
            Self::State(kind) => write!(
                out,
                "its state is one you marked production in another root or worktree ({kind})"
            ),
        }
    }
}

impl fmt::Display for Unknown {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Marks => out.write_str("what you have marked as production isn't read"),
            Self::Pattern => {
                out.write_str("terraform.productionPattern isn't a pattern that Overterm can read")
            }
            Self::Account(text) => {
                write!(out, "“{}” in terraform.productionAccounts is no account", escaped(text))
            }
            Self::Files(names) if names.is_empty() => out.write_str("its folder can't be read"),
            Self::Files(names) => {
                let names: Vec<_> = names.iter().map(|name| escaped(name)).collect();
                write!(out, "{} can't be read, or not all of it", names.join(", "))
            }
            Self::Folder(path) => {
                let path = escaped(path);
                write!(out, "whether “{path}” in terraform.roots is this folder can't be told")
            }
            Self::Workspace => out.write_str("which workspace is selected can't be told"),
        }
    }
}
