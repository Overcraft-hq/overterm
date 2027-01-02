//! All of it as one list: Argo CD's and Flux's objects, those of which only a
//! row's cells are known so far, and the apps that only marks tell of.
//!
//! What a row says it says by itself: nothing is looked up when it is drawn, and
//! two rows of the same words are equal.

use std::cmp::{Ordering, Reverse};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;

use overterm_kube_rows::row::{Id, RowId};
use overterm_kube_rows::rows::{Listed, Rows};
use overterm_kube_rows::scope::Scope;

use crate::app::{App, AppKey};
use crate::apps::Apps;
use crate::beside::{Beside, Marks};
use crate::groups::Belongs;
use crate::image;
use crate::ladder::{Peers, State};
use crate::message;
use crate::object::{Key, Object, Role, Tool};
use crate::owner::Mark;
use crate::plain::plain;
use crate::repository::Repository;
use crate::revision;
use crate::summary::{self, Judged};

/// What a row is of.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Of {
    Object(Key),
    /// One of Argo CD's that has no object here.
    App(AppKey),
}

impl Of {
    pub fn object(&self) -> Option<&Key> {
        match self {
            Self::Object(key) => Some(key),
            Self::App(_) => None,
        }
    }

    pub fn app(&self) -> Option<&AppKey> {
        match self {
            Self::Object(_) => None,
            Self::App(key) => Some(key),
        }
    }

    pub fn tool(&self) -> Tool {
        self.object().map_or(Tool::ArgoCd, |key| key.role.tool())
    }

    /// `Ks`: as short as a column of a list has room for.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Object(key) => key.role.short(),
            Self::App(_) => "Marks",
        }
    }

    /// An app's is the one its Application is in, where its marks say it.
    pub fn namespace(&self) -> Option<&str> {
        match self {
            Self::Object(key) => key.namespace.as_deref(),
            Self::App(key) => key.app.namespace.as_deref(),
        }
    }

    pub fn name(&self) -> &str {
        match self {
            Self::Object(key) => &key.name,
            Self::App(key) => &key.app.name,
        }
    }

    fn installation(&self) -> Option<&str> {
        self.app()?.installation.as_deref()
    }
}

impl Role {
    fn short(self) -> &'static str {
        match self {
            Self::Application => "App",
            Self::ApplicationSet => "AppSet",
            Self::Kustomization => "Ks",
            Self::HelmRelease => "HR",
            Self::GitRepository => "Git",
            Self::OciRepository => "OCI",
            Self::HelmRepository => "HelmRepo",
            Self::HelmChart => "Chart",
            Self::Bucket => "Bucket",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub of: Of,
    /// Where it is listed.
    pub state: State,
    /// What is written for that: Argo CD says `Unknown` of an app that is listed
    /// by the worst that is known of it.
    pub word: String,
    /// Why, in one line.
    pub why: String,
    pub tags: Vec<String>,
    /// `→ shop` where it deploys to by its own word, `shop +2` where what it
    /// deployed is, `⇢ https://…` for another cluster.
    pub into: String,
    /// What it deploys now.
    pub revision: String,
    /// From where. An app that only marks tell of has its image here.
    pub source: String,
    /// Since when it is so, else when it was made.
    pub since: Option<i64>,
    /// Whether the object itself was read, and not only its row.
    pub is_read: bool,
    /// Whether something of it is known from rows alone that may hide more.
    pub is_from_rows: bool,
    /// Whether it is Argo CD's only perhaps: a label says so that charts have too.
    pub is_probable: bool,
    /// Of an app that only marks tell of.
    pub images: Vec<String>,
    /// How an app stands that has no Application, among those that have one.
    pub beside: Option<Beside>,
    pub(crate) belongs: Belongs,
}

/// Of everything that was read, what there is to show.
#[derive(Clone, Copy, Debug)]
pub struct Read<'a> {
    pub objects: &'a [Judged<'a>],
    /// The lists that came, each of one kind. What isn't in its kind's is gone; a
    /// kind without a list keeps what was read of it.
    pub lists: &'a [(Role, &'a Rows)],
    /// Those that can't be read one by one: they may not be, or are too large.
    pub refused: &'a HashSet<Key>,
    /// Those whose marks were looked for in the same scope.
    pub apps: &'a Apps,
    pub marks: &'a Marks,
    pub scope: &'a Scope,
    pub now: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Section {
    /// What needs a person first, and of those what needs one longest.
    pub rows: Vec<Row>,
    /// Those of which nobody can tell yet whether they deploy into the scope.
    pub unplaced: Vec<Row>,
    /// Apps that may have an Application where none could be read: counted, and not
    /// shown.
    pub unsure: usize,
    /// How many live in each namespace, in the scope or not, and whose they are.
    places: BTreeMap<String, (usize, Tool)>,
}

impl Section {
    pub fn of(read: &Read) -> Self {
        let lists: HashMap<Role, &Rows> = read.lists.iter().copied().collect();
        let is_there = |judged: &&Judged| {
            let key = &judged.object.key;
            let id = Id { namespace: key.namespace.as_deref(), name: &key.name };
            // Of a list that is cut nobody knows what was in the rest.
            let is_in = |rows: &&Rows| rows.is_cut() || rows.get(id).is_some();
            lists.get(&key.role).is_none_or(is_in)
        };
        let there: Vec<&Judged> = read.objects.iter().filter(is_there).collect();
        let objects = || there.iter().map(|judged| judged.object);
        let peers = Peers::of(objects());

        let mut places: BTreeMap<String, (usize, Tool)> = BTreeMap::new();
        for key in objects().map(|object| &object.key) {
            let namespace = key.namespace.clone().unwrap_or_default();
            let place = places.entry(namespace).or_insert((0, key.role.tool()));
            place.0 += 1;
            if key.role == Role::Application {
                place.1 = Tool::ArgoCd;
            }
        }

        let kept: HashSet<&Key> =
            summary::kept(objects(), read.scope).into_iter().map(|object| &object.key).collect();
        let shown = there.iter().filter(|judged| kept.contains(&judged.object.key));
        let mut rows: Vec<Row> = shown
            .map(|judged| {
                let is_refused = read.refused.contains(&judged.object.key);
                Row::of_object(judged, &peers, is_refused, read.now)
            })
            .collect();
        let mut unplaced = Vec::new();
        for (role, list) in read.lists {
            for listed in list.iter() {
                let id = listed.id();
                let key = Key::new(*role, id.namespace, id.name);
                if peers.get(&key).is_some() {
                    continue;
                }
                let is_in = read.scope.includes(id.namespace);
                let row = Row::of_cells(key, listed, read.refused);
                if is_in { &mut rows } else { &mut unplaced }.push(row);
            }
        }
        let mut unsure = 0;
        match read.marks {
            Marks::Nothing => {}
            Marks::All(_) => {
                let installations: HashSet<_> =
                    read.apps.iter().map(|app| &app.key.installation).collect();
                let are_several = installations.len() > 1;
                rows.extend(read.apps.iter().map(|app| Row::of_app(app, are_several, None)));
            }
            Marks::Beside(beside) => {
                for (key, how) in beside {
                    match (how, read.apps.get(key)) {
                        (Beside::Unread, _) => unsure += 1,
                        (_, Some(app)) => rows.push(Row::of_app(app, false, Some(how))),
                        (_, None) => {}
                    }
                }
            }
        }
        rows.sort_by(order);
        unplaced.sort_by(order);
        Self { rows, unplaced, unsure, places }
    }

    /// The apps that have no Application, where others have one.
    pub fn beside(&self) -> impl Iterator<Item = &Row> {
        self.rows.iter().filter(|row| row.beside.is_some())
    }

    /// What is said where nothing is in `scope`, and the namespace to look in
    /// instead. It is offered, for the scope is never made wider by itself.
    pub fn nothing(&self, scope: &Scope) -> (String, Option<&str>) {
        let names: Vec<&str> = scope.names().collect();
        let place = if names.is_empty() { "the cluster".into() } else { names.join(", ") };
        let nothing = format!("No GitOps object lives in or deploys into {place}.");
        let elsewhere = self
            .places
            .iter()
            .filter(|(namespace, _)| !namespace.is_empty() && !scope.includes(Some(namespace)));
        let Some((namespace, (_, tool))) =
            elsewhere.min_by_key(|(namespace, (count, _))| (Reverse(*count), *namespace))
        else {
            return (nothing, None);
        };
        let whose = match tool {
            Tool::ArgoCd => "Argo CD's Applications",
            Tool::Flux => "Flux's objects",
        };
        (format!("{nothing} {whose} are in {namespace}."), Some(namespace))
    }
}

fn order(a: &Row, b: &Row) -> Ordering {
    fn by(row: &Row) -> impl Ord {
        let of = &row.of;
        let role = of.object().map(|key| key.role);
        let since = row.since.unwrap_or(i64::MAX);
        (row.state, since, of.namespace(), of.name(), role, of.installation())
    }
    by(a).cmp(&by(b))
}

impl Row {
    fn of_object(judged: &Judged, peers: &Peers, is_refused: bool, now: i64) -> Self {
        let Judged { object, verdict } = judged;
        let mut why = verdict.why.clone();
        if is_refused {
            why = match &*why {
                "" => "couldn't read why".into(),
                why => format!("{why} · couldn't read it again"),
            };
        }
        Self {
            state: verdict.state,
            word: verdict.state.to_string(),
            why,
            tags: verdict.tags.iter().map(|tag| tag.said(now)).collect(),
            into: into(object),
            revision: object.revision(),
            source: source(object, peers),
            since: verdict.since.or(object.created),
            is_read: true,
            belongs: Belongs::of_object(object, peers),
            ..Self::new(Of::Object(object.key.clone()))
        }
    }

    /// Of an object that wasn't read yet: what its row says and no more.
    fn of_cells(key: Key, listed: Listed, refused: &HashSet<Key>) -> Self {
        let raw = |name: &str| {
            let at = listed.list().columns().find(name);
            at.map_or("", |at| listed.row().cell(at).text)
        };
        let cell = |name: &str| plain(raw(name)).trim().to_owned();
        // As it came, for it is by its lines that a manifest in it is seen.
        let (state, said) = by_cells(key.role, &cell, raw("Status"));
        let what = if refused.contains(&key) { "· couldn't read why" } else { "…" };
        let address = cell("URL");
        let belongs = Belongs::of_cells(&key, &address);
        Self {
            state,
            word: state.to_string(),
            why: format!("{said} {what}"),
            revision: message::line(&revision::shown(&cell("Revision"))),
            source: message::line(&place(&address)),
            since: listed.born(),
            belongs,
            ..Self::new(Of::Object(key))
        }
    }

    fn of_app(app: &App, are_several: bool, beside: Option<&Beside>) -> Self {
        let counts = app.counts();
        let counts: Vec<String> =
            counts.iter().map(|(kind, count)| format!("{count} {}", kind.short())).collect();
        let mut tags = Vec::new();
        if !counts.is_empty() {
            tags.push(counts.join(" · "));
        }
        match (app.mark, app.by_label()) {
            (Mark::AppInstance, _) => tags.push(format!("probably: {CHARTS_LABEL}")),
            (Mark::ArgoInstance, _) => tags.push("label only".into()),
            (_, 0) => {}
            (_, count) => tags.push(format!("{count} label only")),
        }
        match (beside, &app.key.installation) {
            (Some(beside), _) => tags.extend(tag(beside, &app.key)),
            (None, Some(installation)) if are_several => {
                tags.push(format!("installation {installation}"));
            }
            _ => {}
        }
        let images = app.images();
        let source = images.first().map(|image| and_more(&image::short(image), images.len()));
        let namespaces = app.namespaces();
        let first = namespaces.first().map(|first| and_more(first, namespaces.len()));
        Self {
            state: app.health.state,
            word: app.health.word(),
            why: message::line(&app.health.why),
            tags,
            into: first.unwrap_or_default(),
            source: source.unwrap_or_default(),
            since: app.health.since.map(|since| since.at),
            is_read: true,
            is_from_rows: app.health.is_from_rows,
            is_probable: app.mark == Mark::AppInstance,
            images: images.into_iter().map(Into::into).collect(),
            beside: beside.cloned(),
            belongs: Belongs::of_app(app),
            ..Self::new(Of::App(app.key.clone()))
        }
    }

    fn new(of: Of) -> Self {
        Self {
            of,
            state: State::Unknown,
            word: String::new(),
            why: String::new(),
            tags: Vec::new(),
            into: String::new(),
            revision: String::new(),
            source: String::new(),
            since: None,
            is_read: false,
            is_from_rows: false,
            is_probable: false,
            images: Vec::new(),
            beside: None,
            belongs: Belongs::default(),
        }
    }
}

pub(crate) const CHARTS_LABEL: &str = "app.kubernetes.io/instance";

fn tag(beside: &Beside, app: &AppKey) -> Option<String> {
    Some(match beside {
        Beside::Missing => "not in this cluster".into(),
        Beside::Maybe(id) => format!("may be {}", said(id)),
        Beside::OtherInstallation => format!("installation {}", app.installation.as_ref()?),
        Beside::Unread => return None,
    })
}

pub(crate) fn said(id: &RowId) -> String {
    id.as_ref().to_string()
}

/// `shop +2`.
fn and_more(first: &str, count: usize) -> String {
    if count > 1 { format!("{first} +{}", count - 1) } else { first.into() }
}

/// How an object is by its row, and never more than that says: whether an
/// Application that is out of sync syncs itself isn't in it.
fn by_cells(role: Role, cell: &dyn Fn(&str) -> String, status: &str) -> (State, String) {
    let or = |said: String, instead: &str| if said.is_empty() { instead.into() } else { said };
    const NOTHING: &str = "no status yet";
    let state = state_by(role, cell);
    if role == Role::Application {
        let (sync, health) = (cell("Sync Status"), cell("Health Status"));
        let words = [&*sync, &*health].into_iter().filter(|word| !word.is_empty());
        let said = message::line(&words.collect::<Vec<_>>().join(", "));
        return (state, or(said, NOTHING));
    }
    let said = message::line(&message::kept(status));
    let instead = match state {
        State::Ready => "Ready",
        State::Failed => "not Ready",
        State::Progressing => "reconciling",
        _ => NOTHING,
    };
    (state, or(said, instead))
}

fn state_by(role: Role, cell: &dyn Fn(&str) -> String) -> State {
    if role == Role::Application {
        return match (&*cell("Sync Status"), &*cell("Health Status")) {
            (_, "Degraded") => State::Failed,
            ("Synced", "Healthy" | "Suspended") => State::Ready,
            (_, "Progressing" | "Missing") => State::Progressing,
            _ => State::Unknown,
        };
    }
    match &*cell("Ready") {
        "True" => State::Ready,
        "False" => State::Failed,
        "Unknown" => State::Progressing,
        _ => State::Unknown,
    }
}

/// How `listed` is, as far as its cells say.
pub(crate) fn state_by_cells(role: Role, listed: Listed) -> State {
    let columns = listed.list().columns();
    state_by(role, &|name| {
        let at = columns.find(name);
        at.map_or("", |at| listed.row().cell(at).text).trim().to_owned()
    })
}

fn into(object: &Object) -> String {
    if let Some(server) = object.elsewhere() {
        return format!("⇢ {server}");
    }
    if let Some(namespace) = object.destination.as_ref().and_then(|to| to.namespace.as_ref()) {
        return format!("→ {namespace}");
    }
    let namespaces = object.managed.as_ref().map(|managed| &managed.namespaces);
    let first = namespaces.and_then(|all| Some(and_more(all.first()?, all.len())));
    first.unwrap_or_default()
}

/// A repository without its host, and any other address as it is.
fn place(address: &str) -> String {
    Repository::of(address).map_or_else(|| address.into(), |repository| repository.path().into())
}

/// Where it is deployed from, for one of Flux's as far as that was read.
fn source(object: &Object, peers: &Peers) -> String {
    let own = object.sources.first();
    let url = |object: &Object| {
        let url = object.sources.first().map(|source| place(&source.url));
        url.filter(|url| !url.is_empty())
    };
    let follows = |object: &Object| {
        object.flux().and_then(|flux| flux.follows.as_ref()).map(|follows| format!("@{follows}"))
    };
    let named = |key: &Key| format!("{} {}", key.role.kind().to_lowercase(), key.name);
    let words =
        |words: [Option<String>; 3]| words.into_iter().flatten().collect::<Vec<_>>().join(" ");
    let flux = object.flux();
    match object.key.role {
        Role::Application if object.sources.len() > 1 => {
            format!("{} sources", object.sources.len())
        }
        Role::Application => own.map(ToString::to_string).unwrap_or_default(),
        Role::ApplicationSet => String::new(),
        Role::Kustomization => {
            let path = own.and_then(|source| source.path.clone());
            let Some(key) = flux.and_then(|flux| flux.source.as_ref()) else {
                return path.unwrap_or_default();
            };
            match peers.get(key).and_then(|peer| Some((url(peer)?, follows(peer)))) {
                Some((url, follows)) => words([Some(url), path, follows]),
                None => words([Some(named(key)), path, None]),
            }
        }
        Role::HelmRelease => match (own, flux.and_then(|flux| flux.chart.as_ref())) {
            (Some(chart), _) => chart.to_string(),
            (None, Some(key)) => peers.get(key).and_then(url).unwrap_or_else(|| named(key)),
            (None, None) => String::new(),
        },
        Role::HelmChart => {
            let from = flux.and_then(|flux| flux.source.as_ref());
            from.map(|key| format!("from {}", named(key))).unwrap_or_default()
        }
        _ => match url(object) {
            Some(url) => words([Some(url), follows(object), None]),
            None => String::new(),
        },
    }
}

/// How many are in one state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chip {
    pub state: State,
    pub count: usize,
    /// Of those that are well, how many only by what rows say.
    pub from_rows: usize,
}

/// Each state that any of `rows` is in, what needs a person first.
pub fn chips<'a>(rows: impl IntoIterator<Item = &'a Row>) -> Vec<Chip> {
    let mut counts: BTreeMap<State, (usize, usize)> = BTreeMap::new();
    for row in rows {
        let (count, from_rows) = counts.entry(row.state).or_default();
        *count += 1;
        *from_rows += usize::from(row.is_from_rows && row.state == State::Ready);
    }
    let chip = |(state, (count, from_rows))| Chip { state, count, from_rows };
    counts.into_iter().map(chip).collect()
}

/// `2 failing`, `878 ready (31 from rows only)`.
impl fmt::Display for Chip {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let word = match self.state {
            State::Failed => "failing".into(),
            state => state.to_string().to_lowercase(),
        };
        write!(f, "{} {word}", self.count)?;
        if self.from_rows > 0 {
            write!(f, " ({} from rows only)", self.from_rows)?;
        }
        Ok(())
    }
}
