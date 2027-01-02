//! The saved connections: `connections.json` in the app's support folder, and
//! each one's secrets in the system's secret store, found by its id — never in
//! the file, a log or the history. Swift's `DatabaseStore`, reading and writing
//! the same file and the same keychain items.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use overterm_platform::secrets::{Secret, SecretError, SecretName, SecretStore};
use serde_json::{Map, Value};

use crate::connection::Connection;
use crate::json;

/// A connection's secret: its password, BigQuery's service account key, the
/// tunnel's, the Schema Registry's, Kafka's client key and its passphrase.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SecretKind {
    Password,
    ServiceAccount,
    Ssh,
    Registry,
    ClientKey,
    ClientPassphrase,
}

impl SecretKind {
    pub const ALL: [SecretKind; 6] = [
        SecretKind::Password,
        SecretKind::ServiceAccount,
        SecretKind::Ssh,
        SecretKind::Registry,
        SecretKind::ClientKey,
        SecretKind::ClientPassphrase,
    ];

    /// As the keychain's account names it, after the connection's id.
    pub fn raw(self) -> &'static str {
        match self {
            SecretKind::Password => "password",
            SecretKind::ServiceAccount => "serviceAccount",
            SecretKind::Ssh => "ssh",
            SecretKind::Registry => "registry",
            SecretKind::ClientKey => "clientKey",
            SecretKind::ClientPassphrase => "clientPassphrase",
        }
    }

    /// What the system's password app shows for it.
    pub fn label(self) -> &'static str {
        match self {
            SecretKind::Password => "Overterm database password",
            SecretKind::ServiceAccount => "Overterm BigQuery service account",
            SecretKind::Ssh => "Overterm database SSH tunnel",
            SecretKind::Registry => "Overterm Kafka Schema Registry",
            SecretKind::ClientKey => "Overterm Kafka client key",
            SecretKind::ClientPassphrase => "Overterm Kafka client key passphrase",
        }
    }
}

/// Why the store didn't do what it was asked.
#[derive(Debug)]
pub enum StoreError {
    /// The secret store refused: which secret, and its error.
    Secret(&'static str, SecretError),
    /// The file couldn't be read, and isn't written over: what the panel says.
    Locked(String),
    Io(io::Error),
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StoreError::Secret(kind, error) => {
                write!(f, "the password store wouldn't take the {kind}: {error}")
            }
            StoreError::Locked(note) => f.write_str(note),
            StoreError::Io(error) => {
                write!(f, "the saved connections couldn't be written: {error}")
            }
        }
    }
}

impl std::error::Error for StoreError {}

impl From<io::Error> for StoreError {
    fn from(error: io::Error) -> Self {
        StoreError::Io(error)
    }
}

/// The saved connections, as one window or all of them list them.
pub struct Store {
    file: PathBuf,
    secrets: Arc<dyn SecretStore>,
    service: String,
    connections: Vec<Connection>,
    /// Entries this version can't read, as the file has them: listed nowhere,
    /// written back untouched.
    unread: Vec<Value>,
    /// What became of a file none of which could be read.
    note: Option<String>,
    locked: bool,
}

impl Store {
    /// The store over `file`, its secrets in `secrets` under the service
    /// `<app id>.database`; the file read now.
    pub fn open(file: impl Into<PathBuf>, secrets: Arc<dyn SecretStore>, app_id: &str) -> Store {
        let mut store = Store {
            file: file.into(),
            secrets,
            service: format!("{app_id}.database"),
            connections: Vec::new(),
            unread: Vec::new(),
            note: None,
            locked: false,
        };
        store.load();
        store
    }

    pub fn file(&self) -> &Path {
        &self.file
    }

    pub fn connections(&self) -> &[Connection] {
        &self.connections
    }

    pub fn connection(&self, id: &str) -> Option<&Connection> {
        self.connections.iter().find(|it| it.id == id)
    }

    /// The one saved for the server `new` is of, with its user and database.
    /// The address alone isn't enough: two projects' databases take turns on
    /// one port, and the other's would open — nor is one that says it came
    /// from somewhere else.
    pub fn saved_like(&self, new: &Connection) -> Option<&Connection> {
        let login = || {
            self.connections.iter().filter(|it| it.user == new.user && it.database == new.database)
        };
        let same_origin = |it: &&Connection| {
            it.kind == new.kind
                && it.origin.as_ref().is_some_and(|it| it.is_same(new.origin.as_ref()))
        };
        login().find(same_origin).or_else(|| {
            login().find(|it| it.is_same_server(new) && !it.is_from_elsewhere(new.origin.as_ref()))
        })
    }

    pub fn unread_count(&self) -> usize {
        self.unread.len()
    }

    /// What the panel says above the list about the file; `None`: nothing.
    pub fn note(&self) -> Option<String> {
        self.note.clone().or_else(|| unread_note(self.unread.len()))
    }

    /// Reads the file again.
    pub fn load(&mut self) {
        let Ok(bytes) = fs::read(&self.file) else {
            return;
        };
        let entries = serde_json::from_slice::<Value>(&bytes).ok().and_then(|saved| {
            saved
                .as_object()
                .and_then(|it| it.get("connections"))
                .and_then(Value::as_array)
                .cloned()
        });
        let Some(entries) = entries else {
            // Nothing of it can be read: kept beside, never written over.
            match set_aside(&self.file) {
                Some(aside) => {
                    self.note = Some(format!(
                        "The saved connections couldn't be read: {} is kept as {}, and a new one is begun.",
                        name_of(&self.file),
                        name_of(&aside)
                    ))
                }
                None => {
                    self.locked = self.file.exists();
                    self.note = Some(format!(
                        "The saved connections couldn't be read, and none can be saved: {} is left as it is.",
                        self.file.display()
                    ));
                }
            }
            return;
        };
        self.connections.clear();
        self.unread.clear();
        for entry in entries {
            match Connection::read(&entry) {
                Ok(connection) => self.connections.push(connection),
                Err(_) => self.unread.push(entry),
            }
        }
    }

    fn name(&self, kind: SecretKind, id: &str) -> SecretName {
        SecretName::new(self.service.clone(), format!("{}|{}", id.to_uppercase(), kind.raw()))
    }

    /// A connection's secret; `None` when none is saved. A store that
    /// couldn't hand it over is an error, never "no password".
    pub fn secret(&self, kind: SecretKind, id: &str) -> Result<Option<Secret>, SecretError> {
        self.secrets.read(&self.name(kind, id))
    }

    /// Saves it, or removes it when it is empty.
    pub fn set_secret(
        &self,
        kind: SecretKind,
        id: &str,
        secret: Option<&Secret>,
    ) -> Result<(), StoreError> {
        let name = self.name(kind, id);
        match secret {
            Some(secret) if !secret.is_empty() => self.secrets.write(&name, kind.label(), secret),
            _ => self.secrets.remove(&name),
        }
        .map_err(|error| StoreError::Secret(kind.raw(), error))
    }

    /// Adds it or puts it in the place of the one with its id; the secrets
    /// given go to the secret store first — a connection saved without the
    /// password it was given would fail later with only the server's word.
    pub fn save(
        &mut self,
        connection: Connection,
        secrets: &[(SecretKind, Option<&Secret>)],
    ) -> Result<(), StoreError> {
        for (kind, secret) in secrets {
            self.set_secret(*kind, &connection.id, *secret)?;
        }
        match self.connections.iter_mut().find(|it| it.id == connection.id) {
            Some(saved) => *saved = connection,
            None => self.connections.push(connection),
        }
        self.write()
    }

    /// Removes it from the list, then its secrets.
    pub fn delete(&mut self, id: &str) -> Result<(), StoreError> {
        self.connections.retain(|it| it.id != id);
        self.write()?;
        for kind in SecretKind::ALL {
            self.set_secret(kind, id, None)?;
        }
        Ok(())
    }

    /// Puts the whole list in this order (the panel's moves), and writes it.
    pub fn reorder(&mut self, connections: Vec<Connection>) -> Result<(), StoreError> {
        self.connections = connections;
        self.write()
    }

    /// One connection as `JSONEncoder` writes it alone.
    pub fn entry_text(connection: &Connection) -> String {
        json::encoder_pretty(&connection.written())
    }

    /// The file's text as it would be written now.
    pub fn text(&self) -> String {
        let written: Vec<Value> = self.connections.iter().map(Connection::written).collect();
        let mut saved = Map::new();
        saved.insert("version".into(), Value::from(1));
        if self.unread.is_empty() {
            saved.insert("connections".into(), Value::Array(written));
            return json::encoder_pretty(&Value::Object(saved));
        }
        saved.insert(
            "connections".into(),
            Value::Array(written.into_iter().chain(self.unread.iter().cloned()).collect()),
        );
        json::serialization_pretty(&Value::Object(saved))
    }

    fn write(&self) -> Result<(), StoreError> {
        if self.locked {
            return Err(StoreError::Locked(self.note.clone().unwrap_or_else(|| {
                format!("{} couldn't be read, and isn't written over.", name_of(&self.file))
            })));
        }
        if let Some(folder) = self.file.parent() {
            fs::create_dir_all(folder)?;
        }
        let aside = self.file.with_extension("json.writing");
        fs::write(&aside, self.text())?;
        fs::rename(&aside, &self.file)?;
        Ok(())
    }
}

/// What the panel says about the entries it can't list; `None` with none.
pub fn unread_note(count: usize) -> Option<String> {
    if count == 0 {
        return None;
    }
    let (subject, object, kept) = if count == 1 {
        ("1 connection isn't shown".to_string(), "it", "it is.")
    } else {
        (format!("{count} connections aren't shown"), "them", "they are.")
    };
    Some(format!(
        "{subject}: this version of Overterm can't read {object}. Kept in the file as {kept}"
    ))
}

fn name_of(path: &Path) -> String {
    path.file_name().map(|it| it.to_string_lossy().into_owned()).unwrap_or_default()
}

/// `connections.json` → `connections.unreadable-2026-09-27-143005.json` beside
/// it, `…-2.json` when that one is taken. Where it went, or `None`.
fn set_aside(file: &Path) -> Option<PathBuf> {
    let folder = file.parent()?;
    let stem = file.file_stem()?.to_string_lossy();
    let extension =
        file.extension().map(|it| it.to_string_lossy().into_owned()).unwrap_or_default();
    let stamp = jiff::Timestamp::now()
        .to_zoned_datetime(jiff::tz::TimeZone::system())
        .strftime("%Y-%m-%d-%H%M%S")
        .to_string();
    let base = format!("{stem}.unreadable-{stamp}");
    let path = |name: &str| {
        if extension.is_empty() {
            folder.join(name)
        } else {
            folder.join(format!("{name}.{extension}"))
        }
    };
    // Bounded: a hundred in one second is no hand edit.
    let name = std::iter::once(base.clone())
        .chain((2..=100).map(|n| format!("{base}-{n}")))
        .find(|it| !path(it).exists())
        .unwrap_or(base);
    let aside = path(&name);
    fs::rename(file, &aside).ok()?;
    Some(aside)
}
