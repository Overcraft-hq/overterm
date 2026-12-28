//! The objects of one kind, as a server has them: it holds the truth, answers what
//! is asked of it, and does wrong when it is told to.

use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::{Value, json};

use crate::table::{definitions, table};

/// One kind's objects, by namespace and name, each with the status it has.
#[derive(Default)]
pub struct Lists {
    objects: BTreeMap<Place, String>,
    /// Every change there was: its place in here, from 1, is the version.
    log: Vec<Change>,
    /// What is older than this version is forgotten.
    oldest: usize,
    /// Rows to a page, whatever is asked for.
    pub page: usize,
    pub streams: Streams,
    /// Whether an empty list that streams says its columns.
    pub hides_columns: bool,
    /// Its lists have no version, as those of measurements.
    pub is_unversioned: bool,
    /// The namespaces that may not be listed; `None` is the whole cluster.
    pub refuses: Vec<Option<String>>,
    pub refuses_watches: bool,
    /// Its kind has a column more. A watch keeps those it began with.
    pub is_wide: bool,
    /// Its rows have all the columns that a server gives pods, for what is measured.
    pub is_whole: bool,
}

type Place = (String, String);

#[derive(Clone)]
struct Change {
    place: Place,
    /// `None`: it is gone.
    status: Option<String>,
    /// What it was, if it was there.
    before: Option<String>,
}

/// What it makes of a list that streams.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Streams {
    Serves,
    #[default]
    Refuses,
    /// Sends the objects, and never says that these were all.
    NeverEnds,
    /// Takes the request, and says nothing.
    IsSilent,
}

/// What an answer is.
pub enum Answer {
    Whole(u16, Vec<u8>),
    Watch(Watch),
}

/// A watch as the server has it.
pub struct Watch {
    namespace: Option<String>,
    phase: Option<String>,
    /// How far it has told.
    version: usize,
    /// Whether it said the columns.
    has_said: bool,
    first: First,
    shape: Shape,
    pub seconds: u64,
}

/// Which columns its rows have.
#[derive(Clone, Copy)]
enum Shape {
    Few,
    Wide,
    Whole,
}

impl Watch {
    /// One of a connection that is gone.
    pub fn nobody() -> Self {
        Self {
            namespace: None,
            phase: None,
            version: usize::MAX,
            has_said: false,
            first: First::Never,
            shape: Shape::Few,
            seconds: 0,
        }
    }

    pub fn is_nobody(&self) -> bool {
        self.version == usize::MAX
    }
}

#[derive(PartialEq)]
enum First {
    /// There is none, or it is over.
    Told,
    Due {
        ends: bool,
    },
    Never,
}

/// A path taken apart.
pub struct Asked {
    pub namespace: Option<String>,
    pub query: BTreeMap<String, String>,
}

impl Asked {
    pub fn of(path: &str) -> Self {
        let (path, query) = path.split_once('?').unwrap_or((path, ""));
        let namespace = path.split_once("/namespaces/").map(|(_, rest)| rest);
        let namespace =
            namespace.and_then(|rest| rest.split_once('/')).map(|(name, _)| name.into());
        let query = query.split('&').filter_map(|item| item.split_once('='));
        Self { namespace, query: query.map(|(name, value)| (name.into(), value.into())).collect() }
    }

    pub fn is_watch(&self) -> bool {
        self.query.contains_key("watch")
    }

    pub fn is_stream(&self) -> bool {
        self.query.contains_key("sendInitialEvents")
    }

    /// Of the field selectors the one for a pod's phase; it takes the others for none.
    fn phase(&self) -> Option<&str> {
        self.query.get("fieldSelector")?.strip_prefix("status.phase%3D")
    }

    pub fn version(&self) -> Option<&str> {
        self.query.get("resourceVersion").map(String::as_str)
    }
}

pub fn refusal(code: u16, reason: &str) -> Vec<u8> {
    let message = format!("made up: {reason}");
    json!({"kind": "Status", "status": "Failure", "code": code, "reason": reason, "message": message})
        .to_string()
        .into_bytes()
}

/// The phase of a pod whose status is this: one that crashes again and again is Running.
fn phase_of(status: &str) -> &str {
    let is_phase = matches!(status, "Pending" | "Succeeded" | "Failed" | "Unknown");
    if is_phase { status } else { "Running" }
}

impl Lists {
    pub fn new() -> Self {
        Self { page: 500, ..Self::default() }
    }

    fn shape(&self) -> Shape {
        match (self.is_whole, self.is_wide) {
            (true, _) => Shape::Whole,
            (_, true) => Shape::Wide,
            _ => Shape::Few,
        }
    }

    fn version(&self) -> usize {
        // Not 0: that is another thing to a server.
        self.log.len() + 1
    }

    pub fn put(&mut self, namespace: &str, name: &str, status: &str) {
        let place = (namespace.to_owned(), name.to_owned());
        let before = self.objects.insert(place.clone(), status.to_owned());
        self.log.push(Change { place, status: Some(status.to_owned()), before });
    }

    pub fn delete(&mut self, namespace: &str, name: &str) {
        let place = (namespace.to_owned(), name.to_owned());
        if let Some(before) = self.objects.remove(&place) {
            self.log.push(Change { place, status: None, before: Some(before) });
        }
    }

    /// What was is forgotten: a version from before is too old.
    pub fn forget(&mut self) {
        self.oldest = self.version();
    }

    /// `namespace/name status` of each object in `namespaces`, or in all.
    pub fn truth(&self, namespaces: &[&str]) -> Vec<String> {
        let is_in = |place: &Place| namespaces.is_empty() || namespaces.contains(&&*place.0);
        let here = self.objects.iter().filter(|(place, _)| is_in(place));
        here.map(|((namespace, name), status)| format!("{namespace}/{name} {status}")).collect()
    }

    /// The objects as they were at `version`.
    fn at(&self, version: usize) -> BTreeMap<Place, String> {
        let mut objects = self.objects.clone();
        for change in self.log[version - 1..].iter().rev() {
            match &change.before {
                Some(status) => objects.insert(change.place.clone(), status.clone()),
                None => objects.remove(&change.place),
            };
        }
        objects
    }

    pub fn answer(&self, path: &str) -> Answer {
        let asked = Asked::of(path);
        if self.refuses.contains(&asked.namespace) || (asked.is_watch() && self.refuses_watches) {
            return Answer::Whole(403, refusal(403, "Forbidden"));
        }
        let gone = || Answer::Whole(410, refusal(410, "Expired"));
        if !asked.is_watch() {
            return self
                .page(&asked)
                .map_or_else(gone, |page| Answer::Whole(200, page.to_string().into()));
        }
        let first = match self.streams {
            _ if !asked.is_stream() => First::Told,
            Streams::Refuses => return Answer::Whole(422, refusal(422, "Invalid")),
            Streams::Serves => First::Due { ends: true },
            Streams::NeverEnds => First::Due { ends: false },
            Streams::IsSilent => First::Never,
        };
        let version = match asked.version() {
            Some(version) => version.parse().expect("a version it gave"),
            None if first == First::Told => panic!("a watch from nowhere: {path}"),
            None => self.version(),
        };
        if version < self.oldest {
            return gone();
        }
        let seconds = asked.query["timeoutSeconds"].parse().expect("a number");
        Answer::Watch(Watch {
            phase: asked.phase().map(Into::into),
            namespace: asked.namespace,
            version,
            has_said: false,
            first,
            shape: self.shape(),
            seconds,
        })
    }

    /// `None`: its place, or its version, is forgotten.
    fn page(&self, asked: &Asked) -> Option<Value> {
        let place = asked
            .query
            .get("continue")
            .map(|place| place.split_once('-').expect("a place it gave"));
        let (version, from) = place.map_or((self.version(), 0), |(version, from)| {
            (version.parse().expect("a version"), from.parse().expect("a place"))
        });
        if version < self.oldest {
            return None;
        }
        let objects = self.at(version);
        let here: Vec<_> = objects
            .iter()
            .filter(|((namespace, _), status)| {
                asked.namespace.as_ref().is_none_or(|asked| asked == namespace)
                    && asked.phase().is_none_or(|asked| asked == phase_of(status))
            })
            .collect();
        let rows: Vec<Value> = here
            .iter()
            .skip(from)
            .take(self.page)
            .map(|((_, name), status)| cells(self.shape(), name, status))
            .collect();
        let mut page = table(columns(self.shape()), &rows);
        for (at, ((namespace, _), _)) in here.iter().skip(from).take(self.page).enumerate() {
            page["rows"][at]["object"] = json!({"metadata": {"namespace": namespace}});
        }
        page["metadata"] = json!({"resourceVersion": version.to_string()});
        if self.is_unversioned {
            page["metadata"] = json!({});
        }
        if from + self.page < here.len() {
            page["metadata"]["continue"] = json!(format!("{version}-{}", from + self.page));
        }
        Some(page)
    }

    /// What a watch has to say now, a line to an event.
    pub fn tell(&self, watch: &mut Watch) -> Vec<u8> {
        let mut said = Vec::new();
        let phase = watch.phase.clone();
        let is_its = |status: &String| phase.as_ref().is_none_or(|it| it == phase_of(status));
        match watch.first {
            First::Never => return said,
            First::Told => {}
            First::Due { ends } => {
                let whole = Asked { namespace: watch.namespace.clone(), query: BTreeMap::new() };
                watch.version = self.version();
                for ((namespace, name), status) in &self.objects {
                    if whole.namespace.as_ref().is_none_or(|whole| whole == namespace)
                        && is_its(status)
                    {
                        let place = (namespace.clone(), name.clone());
                        said.extend(event(watch, "ADDED", watch.version, &place, status));
                    }
                }
                watch.first = if ends { First::Told } else { First::Never };
                if ends {
                    said.extend(self.bookmark(watch, true));
                }
            }
        }
        while watch.version < self.version() {
            let change = &self.log[watch.version - 1];
            watch.version += 1;
            if watch.namespace.as_ref().is_some_and(|namespace| *namespace != change.place.0) {
                continue;
            }
            // What no longer fits what was asked for is gone, to whoever asked.
            let [before, after] =
                [&change.before, &change.status].map(|it| it.as_ref().filter(|it| is_its(it)));
            let (what, status) = match (before, after) {
                (None, Some(status)) => ("ADDED", status),
                (Some(_), Some(status)) => ("MODIFIED", status),
                (Some(status), None) => ("DELETED", status),
                (None, None) => continue,
            };
            said.extend(event(watch, what, watch.version, &change.place, status));
        }
        said
    }

    /// That nothing more happened until now.
    pub fn bookmark(&self, watch: &mut Watch, ends: bool) -> Vec<u8> {
        let annotations =
            if ends { json!({"k8s.io/initial-events-end": "true"}) } else { json!({}) };
        let mut object = table(first_columns(watch), &[json!([""])]);
        if self.hides_columns {
            object["columnDefinitions"] = Value::Null;
        }
        object["metadata"]["resourceVersion"] = json!(watch.version.to_string());
        object["rows"][0]["object"] = json!({"metadata": {"annotations": annotations}});
        line(&json!({"type": "BOOKMARK", "object": object}))
    }
}

fn columns(shape: Shape) -> Value {
    definitions(match shape {
        Shape::Few => &["Name", "Status"],
        Shape::Wide => &["Name", "Ready", "Status"],
        Shape::Whole => &[
            "Name",
            "Ready",
            "Status",
            "Restarts",
            "Age",
            "IP",
            "Node",
            "Nominated Node",
            "Readiness Gates",
        ],
    })
}

fn cells(shape: Shape, name: &str, status: &str) -> Value {
    match shape {
        Shape::Few => json!([name, status]),
        Shape::Wide => json!([name, "1/1", status]),
        Shape::Whole => {
            let ready = if status == "Running" { "1/1" } else { "0/1" };
            let node = format!("node-{}.shop.acme.example", name.len() % 7);
            json!([name, ready, status, 0, "3d4h", "10.42.17.203", node, "<none>", "<none>"])
        }
    }
}

/// The columns come with the first event only.
fn first_columns(watch: &mut Watch) -> Value {
    let has_said = std::mem::replace(&mut watch.has_said, true);
    if has_said { Value::Null } else { columns(watch.shape) }
}

fn event(watch: &mut Watch, what: &str, version: usize, place: &Place, status: &str) -> Vec<u8> {
    let mut object = table(first_columns(watch), &[cells(watch.shape, &place.1, status)]);
    object["metadata"]["resourceVersion"] = json!(version.to_string());
    object["rows"][0]["object"] = json!({"metadata": {"namespace": place.0}});
    line(&json!({"type": what, "object": object}))
}

pub fn failure(code: u16, reason: &str) -> Vec<u8> {
    let status: Value = serde_json::from_slice(&refusal(code, reason)).expect("JSON");
    line(&json!({"type": "ERROR", "object": status}))
}

fn line(event: &Value) -> Vec<u8> {
    format!("{event}\n").into_bytes()
}

/// `count` milliseconds.
pub fn ms(count: u64) -> Duration {
    Duration::from_millis(count)
}
