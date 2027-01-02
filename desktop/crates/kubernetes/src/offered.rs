//! What a forward of a checkout's set can be made into while it runs: a database's the form of
//! a connection, anything else's address a variable of the checkout's API environment. Nothing
//! is kept or written before the person says so there, and no password is known here.

use std::path::PathBuf;

use overterm_database::connection::{Connection, Kind};
use overterm_database::guess::{Guess, UNSAVED_ID};
use overterm_database::origin::PodOwner;
use overterm_kube::forward::{Target, To};
use overterm_kube_detail::database::{LOOPBACK, origin};

use crate::clusters::Clusters;
use crate::forwards::{Forward, Goes, State};
use crate::panel::Typed;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Offer {
    Connection(Box<Connection>),
    Variable { name: String, value: String },
}

impl Offer {
    /// What names its button, the words on it, and what it does.
    pub fn said(&self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Connection(_) => (
                "connects by",
                "New Database Connection…",
                "Fills in the form of a connection on the Databases page; nothing is saved before \
                 you do",
            ),
            Self::Variable { .. } => (
                "variable of",
                "Add to API Environment…",
                "Asks whether its address goes into the environment of this checkout's API \
                 collection",
            ),
        }
    }

    pub fn typed(self, checkout: PathBuf) -> Typed {
        match self {
            Self::Connection(connection) => Typed::Database(Box::new(Guess {
                connection: *connection,
                password: None,
                note: None,
            })),
            Self::Variable { name, value } => Typed::Variable { checkout, name, value },
        }
    }
}

/// `None`: it doesn't listen, or the page it would lead to is off.
pub(crate) fn offers(it: &Forward, all: &Clusters) -> Option<Offer> {
    if !matches!(it.state, State::Goes(_)) {
        return None;
    }
    let (goes, options) = (&it.kept.goes, all.options());
    let is_opened = it.kept.others.get("forDatabase").and_then(|it| it.as_bool()) == Some(true);
    let kind = [Some(goes.remote), it.pod_port()].into_iter().flatten().find_map(kind_of);
    if let Some(kind) = kind.or(is_opened.then_some(Kind::Postgres)) {
        let made = || Offer::Connection(Box::new(connection(kind, &it.kept.context, goes)));
        return options.has_databases.then(made);
    }
    let is_another = |other: &&Forward| {
        let theirs = &other.kept;
        other.id != it.id && theirs.context == it.kept.context && theirs.goes.target == goes.target
    };
    let is_twice = all.forwards().iter().any(|it| is_another(&it));
    let name = || variable(&goes.target, is_twice.then_some(goes.remote));
    options.has_apis.then(|| Offer::Variable { name: name(), value: goes.url() })
}

/// The database that speaks by a well-known port.
fn kind_of(port: u16) -> Option<Kind> {
    Some(match port {
        5432 => Kind::Postgres,
        3306 => Kind::Mysql,
        6379 => Kind::Redis,
        27_017 => Kind::Mongodb,
        8123 => Kind::Clickhouse,
        1521 => Kind::Oracle,
        9200 => Kind::Elasticsearch,
        9092 => Kind::Kafka,
        7474 => Kind::Neo4j,
        8086 => Kind::Influxdb,
        _ => return None,
    })
}

fn connection(kind: Kind, context: &str, goes: &Goes) -> Connection {
    let Target { to, namespace, name } = &goes.target;
    let owner = match to {
        To::Pod => PodOwner::Pod,
        To::Service => PodOwner::Service,
        To::Deployment => PodOwner::Deployment,
        To::StatefulSet => PodOwner::Statefulset,
    };
    let mut it = Connection::new(UNSAVED_ID, format!("{name} · {context}"), kind);
    it.host = LOOPBACK.into();
    it.port = Some(goes.local.into());
    it.origin = Some(origin(context, namespace, (owner, name), None, goes.remote.into()));
    it
}

/// `api-gateway` → `apiGatewayUrl`; with a port, `apiGateway8080Url`.
fn variable(target: &Target, port: Option<u16>) -> String {
    let words = target.name.split(|it: char| !it.is_alphanumeric()).filter(|it| !it.is_empty());
    let mut name = String::new();
    for word in words {
        let mut letters = word.chars();
        match letters.next().filter(|_| !name.is_empty()) {
            Some(first) => {
                name.extend(first.to_uppercase());
                name.push_str(&letters.as_str().to_lowercase());
            }
            None => name.push_str(&word.to_lowercase()),
        }
    }
    if name.chars().next().is_none_or(char::is_numeric) {
        name.insert_str(0, "service");
    }
    let port = port.map(|it| it.to_string()).unwrap_or_default();
    format!("{name}{port}Url")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_variable_is_named_after_what_is_forwarded_to() {
        let named = |name: &str, port| {
            let (namespace, name) = ("shop".to_owned(), name.to_owned());
            variable(&Target { to: To::Service, namespace, name }, port)
        };
        assert_eq!(named("web", None), "webUrl");
        assert_eq!(named("api-gateway", None), "apiGatewayUrl");
        assert_eq!(named("api-gateway", Some(8080)), "apiGateway8080Url");
        assert_eq!(named("7zip", None), "service7zipUrl");
    }
}
