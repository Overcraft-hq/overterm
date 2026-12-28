//! Where a saved connection came from: a compose service, a container, or what
//! a pod belongs to (`DatabaseOrigin`). Its address is looked up there at each
//! connect, for the port it was saved with moves: a container made again, a
//! stack brought up on free ports, a forward started again.
//!
//! `connections.json` keeps it as an optional field an older version passes
//! over: names alone, never a secret. One this version can't read is written
//! back as it was, and connects to the address saved.

use serde_json::{Map, Value};

use crate::connection::whole;

/// What a database's pod belongs to, as the file names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PodOwner {
    Deployment,
    Statefulset,
    Service,
    Pod,
}

impl PodOwner {
    pub const ALL: [PodOwner; 4] =
        [PodOwner::Deployment, PodOwner::Statefulset, PodOwner::Service, PodOwner::Pod];

    pub fn raw(self) -> &'static str {
        match self {
            PodOwner::Deployment => "deployment",
            PodOwner::Statefulset => "statefulset",
            PodOwner::Service => "service",
            PodOwner::Pod => "pod",
        }
    }

    pub fn from_raw(raw: &str) -> Option<PodOwner> {
        PodOwner::ALL.into_iter().find(|it| it.raw() == raw)
    }

    /// kubectl's short word for it: `deploy/`, `sts/`…
    fn word(self) -> &'static str {
        match self {
            PodOwner::Deployment => "deploy/",
            PodOwner::Statefulset => "sts/",
            PodOwner::Service => "svc/",
            PodOwner::Pod => "pod/",
        }
    }
}

/// What a database's pod belongs to, and the port it listens on there.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Pod {
    pub context: String,
    pub namespace: String,
    pub owner: PodOwner,
    pub name: String,
    /// A StatefulSet's: the pod it was made from, forwarded to while it is ready.
    pub pod: Option<String>,
    /// The pod's port, or the Service's.
    pub port: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Place {
    /// `folder`: the project's working folder (a checkout's key); empty when
    /// its labels say none.
    Compose {
        project: String,
        service: String,
        folder: String,
    },
    /// One of no compose project, by its name.
    Container {
        name: String,
    },
    Pod(Pod),
}

/// A connection's origin: what the file has, and what this version reads of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Origin {
    /// As the file has it, and as it is written back.
    written: Value,
    /// None: written by a newer version, or by hand, in a way this one can't read.
    place: Option<Place>,
    /// The remote engine's host a container is on; None for this computer's.
    engine: Option<String>,
}

impl Origin {
    pub fn new(place: Place, engine: Option<String>) -> Origin {
        let mut object = Map::new();
        let mut put = |key: &str, value: Value| {
            object.insert(key.to_owned(), value);
        };
        match &place {
            Place::Compose { project, service, folder } => {
                put("kind", "compose".into());
                put("project", project.as_str().into());
                put("service", service.as_str().into());
                if !folder.is_empty() {
                    put("folder", folder.as_str().into());
                }
            }
            Place::Container { name } => {
                put("kind", "container".into());
                put("name", name.as_str().into());
            }
            Place::Pod(pod) => {
                put("kind", "pod".into());
                put("context", pod.context.as_str().into());
                put("namespace", pod.namespace.as_str().into());
                put("owner", pod.owner.raw().into());
                put("name", pod.name.as_str().into());
                put("port", pod.port.into());
                if let Some(name) = &pod.pod {
                    put("pod", name.as_str().into());
                }
            }
        }
        if let Some(engine) = &engine {
            put("engine", engine.as_str().into());
        }
        Origin { written: Value::Object(object), place: Some(place), engine }
    }

    /// Whatever the file holds: always one, read where this version can.
    /// Kept as Swift's `JSONValue` keeps it: a whole number written as
    /// `5432.0` goes back as `5432`.
    pub fn read(written: &Value) -> Origin {
        let written = as_kept(written);
        let (place, engine) = read(&written);
        Origin { written, place, engine }
    }

    /// As it goes back into the file.
    pub fn written(&self) -> &Value {
        &self.written
    }

    pub fn place(&self) -> Option<&Place> {
        self.place.as_ref()
    }

    pub fn engine(&self) -> Option<&str> {
        self.engine.as_deref()
    }

    /// The same database: its project, service and folder, its container's
    /// name, or the pod's owner and port — whichever of the owner's pods.
    pub fn is_same(&self, other: Option<&Origin>) -> bool {
        let (Some(place), Some(other)) = (&self.place, other) else { return false };
        let Some(theirs) = &other.place else { return false };
        if let (Place::Pod(ours), Place::Pod(their)) = (place, theirs) {
            let ours = Pod { pod: None, ..ours.clone() };
            let their = Pod { pod: None, ..their.clone() };
            return ours == their;
        }
        place == theirs && self.engine == other.engine
    }

    /// The compose project's folder and service, for the checkout it is in —
    /// a remote engine's is no folder here.
    pub fn stack(&self) -> Option<(&str, &str)> {
        match &self.place {
            Some(Place::Compose { service, folder, .. })
                if self.engine.is_none() && !folder.is_empty() =>
            {
                Some((folder, service))
            }
            _ => None,
        }
    }

    /// Reached through a port-forward, which only the person starts.
    pub fn is_pod(&self) -> bool {
        matches!(self.place, Some(Place::Pod(_)))
    }

    /// Its name, as a row's help says it: "shop db", "deploy/db in shop · dev".
    pub fn said(&self) -> String {
        let there = self.engine.as_ref().map(|it| format!(" on {it}")).unwrap_or_default();
        match &self.place {
            Some(Place::Compose { project, service, .. }) => format!("{project} {service}{there}"),
            Some(Place::Container { name }) => format!("{name}{there}"),
            Some(Place::Pod(pod)) => {
                format!("{}{} in {} · {}", pod.owner.word(), pod.name, pod.namespace, pod.context)
            }
            None => "a place only a newer Overterm knows".to_owned(),
        }
    }

    /// What the form says of it.
    pub fn form_note(&self) -> String {
        let said = self.said();
        match &self.place {
            Some(Place::Pod(_)) => format!(
                "From {said}. Its port-forward is started again when you connect; another host or port here lets that go."
            ),
            None => format!("From {said}: it connects to the address here."),
            Some(_) => format!(
                "From {said}. Its port is looked up at each connect; another host or port here lets that go."
            ),
        }
    }
}

fn read(written: &Value) -> (Option<Place>, Option<String>) {
    let Some(object) = written.as_object() else { return (None, None) };
    let text = |key: &str| object.get(key).and_then(Value::as_str).filter(|it| !it.is_empty());
    let owned = |key: &str| text(key).map(str::to_owned);
    let place = match text("kind") {
        Some("compose") => match (owned("project"), owned("service")) {
            (Some(project), Some(service)) => Some(Place::Compose {
                project,
                service,
                folder: owned("folder").unwrap_or_default(),
            }),
            _ => None,
        },
        Some("container") => owned("name").map(|name| Place::Container { name }),
        Some("pod") => (|| {
            let context = owned("context")?;
            let namespace = owned("namespace")?;
            let owner = text("owner").and_then(PodOwner::from_raw)?;
            let name = owned("name")?;
            let port = object.get("port").and_then(whole).filter(|it| (1..=65535).contains(it))?;
            Some(Place::Pod(Pod { context, namespace, owner, name, pod: owned("pod"), port }))
        })(),
        _ => None,
    };
    (place, owned("engine"))
}

/// A value as `JSONValue` decodes it: a number that is a whole `Int` is one.
fn as_kept(value: &Value) -> Value {
    match value {
        Value::Number(number) if !number.is_i64() && !number.is_u64() => {
            whole(value).map(Value::from).unwrap_or_else(|| value.clone())
        }
        Value::Array(items) => Value::Array(items.iter().map(as_kept).collect()),
        Value::Object(object) => {
            Value::Object(object.iter().map(|(key, it)| (key.clone(), as_kept(it))).collect())
        }
        _ => value.clone(),
    }
}

/// Where an origin's database answers now.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct OriginAddress {
    pub host: String,
    pub port: i64,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn what_this_version_cant_read_is_kept_as_it_was() {
        let odd = json!({"kind": "vm", "name": "x", "zeta": [1, 2.5]});
        let origin = Origin::read(&odd);
        assert_eq!(origin.place(), None);
        assert_eq!(origin.written(), &odd);
        assert_eq!(origin.said(), "a place only a newer Overterm knows");
    }

    #[test]
    fn a_pod_is_the_same_whichever_of_its_owners_pods() {
        let pod = |name: Option<&str>| {
            Origin::new(
                Place::Pod(Pod {
                    context: "dev".into(),
                    namespace: "shop".into(),
                    owner: PodOwner::Statefulset,
                    name: "db".into(),
                    pod: name.map(str::to_owned),
                    port: 5432,
                }),
                None,
            )
        };
        assert!(pod(Some("db-0")).is_same(Some(&pod(Some("db-1")))));
        assert!(!pod(None).is_same(None));
    }
}
