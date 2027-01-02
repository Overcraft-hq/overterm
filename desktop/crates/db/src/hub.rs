//! The app's databases: the saved connections, and a session for each that
//! has been opened — one for all the windows. Nothing is opened, no thread
//! started and no secret read before a window shows the page and the person
//! asks for a connection.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use gpui::{App, AppContext as _, Context, Entity, EntityId, Task};
use overterm_database::connection::{Connection, Kind};
use overterm_database::found::FoundDatabase;
use overterm_database::guess::Guess;
use overterm_database::history::{Kept, Recorded};
use overterm_database::observability::LokiLine;
use overterm_database::result::DatabaseError;
use overterm_database::store::{SecretKind, Store, StoreError};
use overterm_database::tunnel::{Listed, Ssh, Tunnels};
use overterm_database_drivers::{BIGQUERY_API, Drivers, Secrets};
use overterm_database_http::aws::{AwsCli, AwsProfiles};
use overterm_database_http::bigquery::Gcloud;
use overterm_database_http::observability::Observability;
use overterm_net::Net;
use overterm_platform::process::{Processes, Runner};
use overterm_platform::secrets::Secret;
use overterm_platform::{Folder, Platform};
use zeroize::Zeroizing;

use crate::session::{Session, opened};

/// How long a connection is waited for that another page asks something of.
const PATIENCE: Duration = Duration::from_secs(120);

/// What the app's databases are made from.
#[derive(Clone)]
pub struct Ground {
    pub platform: Platform,
    pub processes: Processes,
}

impl Ground {
    /// `connections.json`, where Swift's app keeps it.
    pub fn file(&self) -> PathBuf {
        self.platform.folders().path(Folder::Support).join("Database").join("connections.json")
    }

    /// Every driver's network, runtime and programs; an isolated run asks no
    /// CLI for credentials.
    fn drivers(&self) -> std::io::Result<(Drivers, tokio::runtime::Runtime)> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("overterm-database")
            .enable_all()
            .build()?;
        let platform = &self.platform;
        let home = platform.folders().path(Folder::Home).to_owned();
        let scripts = platform.folders().path(Folder::Runtime).to_owned();
        let environment = platform.environment();
        let isolated = platform.is_isolated();
        let runner = Runner::new(&self.processes, 2);
        let cli = (!isolated).then(|| AwsCli {
            runner: runner.clone(),
            environment: environment.clone(),
            program: None,
        });
        let gcloud = (!isolated).then(|| Gcloud {
            runner,
            environment: environment.clone(),
            home: home.clone(),
            program: None,
        });
        let drivers = Drivers {
            net: Net::new()?,
            runtime: runtime.handle().clone(),
            processes: self.processes.clone(),
            home: home.clone(),
            ssh: Ssh::new(environment, home.clone(), scripts, None, "ot-run"),
            tunnels: Tunnels::default(),
            aws: Arc::new(AwsProfiles::new(home, cli)),
            gcloud,
            bigquery_api: BIGQUERY_API.into(),
            gcs_api: overterm_database_http::storage::GCS_API.into(),
            dns: overterm_database_mongo::dns::system(),
        };
        Ok((drivers, runtime))
    }
}

/// The drivers, and the runtime the socket drivers run on.
struct Made {
    drivers: Drivers,
    _runtime: Option<tokio::runtime::Runtime>,
}

/// The app's databases.
pub struct Databases {
    store: Arc<Mutex<Store>>,
    ground: Option<Ground>,
    made: Option<Made>,
    /// Why the drivers couldn't be made.
    pub cannot: Option<String>,
    sessions: HashMap<String, Entity<Session>>,
    /// The pages on screen.
    shown: HashSet<EntityId>,
    /// Where the consoles' texts are kept; none: in memory only.
    pub consoles: Option<PathBuf>,
    /// What the settings say of running.
    pub wishes: crate::console::Wishes,
    /// What the consoles ran, and the queries kept by name.
    pub kept: Kept,
    /// Where `kept` is read from when a page first shows.
    kept_from: Option<PathBuf>,
    /// Who finds the databases running beside the saved ones: the app's
    /// Docker, while a page shows and `database.discover` is on.
    finds: Option<Finds>,
    finding: bool,
    /// Who knows where a connection answers now that was made by a forward.
    reaches: Option<Reaches>,
    /// What was found, as its finder listed it last (Found Here).
    pub found: Vec<FoundDatabase>,
    /// What a download is shown in its folder with, and a secret copied by.
    platform: Option<Platform>,
}

/// Who finds databases (Swift's `DatabaseModel.discovery`), set by the app:
/// told when a page wants the list read and when none does; asked for a
/// found one's connection, filled in from its inspect, or why there is none.
#[derive(Clone)]
pub struct Finds {
    pub shows: Shows,
    pub opens: Opens,
}

/// Whether a page wants the list read now.
pub type Shows = Rc<dyn Fn(bool, &mut App)>;
/// A found one's connection by its id, or why there is none.
pub type Opens = Rc<dyn Fn(String, &mut App) -> Task<Result<Guess, String>>>;

/// The connection with the address it has now, or why it has none; `None` where its own holds.
/// Whether a person asks comes along: what has to be started for it, only they start.
pub type Reaches =
    Rc<dyn Fn(&Connection, bool, &mut App) -> Option<Task<Result<Connection, String>>>>;

/// A secret typed in the form, for Save; `None` keeps what is saved.
pub type Typed = Vec<(SecretKind, Option<Zeroizing<String>>)>;

impl Databases {
    /// Over the store in its place. Nothing else is made yet.
    pub fn new(ground: Ground, cx: &mut App) -> Entity<Self> {
        let app_id = ground.platform.app().id;
        let store = Store::open(ground.file(), ground.platform.secrets(), app_id);
        let consoles = ground.file().with_file_name("Consoles");
        let kept_from = ground.file().parent().map(PathBuf::from);
        cx.new(|_| {
            let mut this = Self::with(store, Some(ground), None);
            this.consoles = Some(consoles);
            this.kept_from = kept_from;
            this
        })
    }

    /// Over a store and drivers made elsewhere: a test's.
    pub fn over(store: Store, drivers: Drivers, cx: &mut App) -> Entity<Self> {
        cx.new(|_| Self::with(store, None, Some(Made { drivers, _runtime: None })))
    }

    fn with(store: Store, ground: Option<Ground>, made: Option<Made>) -> Self {
        let platform = ground.as_ref().map(|it| it.platform.clone());
        Self {
            platform,
            store: Arc::new(Mutex::new(store)),
            ground,
            made,
            cannot: None,
            sessions: HashMap::new(),
            shown: HashSet::new(),
            consoles: None,
            wishes: crate::console::Wishes::default(),
            kept: Kept::in_memory(),
            kept_from: None,
            finds: None,
            finding: false,
            reaches: None,
            found: Vec::new(),
        }
    }

    /// The platform the app's databases are made over; none in a test's
    /// [`Databases::over`] unless it sets one ([`Databases::set_platform`]).
    pub fn platform(&self) -> Option<Platform> {
        self.platform.clone()
    }

    /// A test's platform, isolated: what it reveals and copies is its own.
    pub fn set_platform(&mut self, platform: Platform) {
        self.platform = Some(platform);
    }

    /// The person's home, once the drivers are made.
    pub fn home(&self) -> Option<PathBuf> {
        self.made.as_ref().map(|it| it.drivers.home.clone())
    }

    pub fn store(&self) -> std::sync::MutexGuard<'_, Store> {
        self.store.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn store_handle(&self) -> Arc<Mutex<Store>> {
        self.store.clone()
    }

    pub fn connections(&self) -> Vec<Connection> {
        self.store().connections().to_vec()
    }

    pub fn connection(&self, id: &str) -> Option<Connection> {
        self.store().connection(id).cloned()
    }

    /// What the panel says of the file: entries it couldn't read.
    pub fn note(&self) -> Option<String> {
        self.store().note()
    }

    /// Which secrets the keychain holds for it, for the form's words. Asked
    /// only when the form opens.
    pub fn saved(&self, id: &str) -> crate::form::Saved {
        let store = self.store();
        let has = |kind| matches!(store.secret(kind, id), Ok(Some(_)));
        crate::form::Saved {
            password: has(SecretKind::Password),
            ssh: has(SecretKind::Ssh),
            service_account: has(SecretKind::ServiceAccount),
            registry: has(SecretKind::Registry),
        }
    }

    /// A page shows or hides. The sessions stay open either way: a console
    /// may be running.
    pub fn show(&mut self, page: EntityId, shown: bool, cx: &mut Context<Self>) {
        if shown {
            // The history and saved queries are read when a page first shows.
            if let Some(folder) = self.kept_from.take() {
                self.kept = Kept::open(&folder);
            }
            self.shown.insert(page);
        } else {
            self.shown.remove(&page);
        }
        self.discover(cx);
    }

    /// What the settings say now.
    pub fn set(&mut self, wishes: crate::console::Wishes, cx: &mut Context<Self>) {
        self.wishes = wishes;
        self.discover(cx);
        cx.notify();
    }

    /// Who finds databases, from the app.
    pub fn set_finds(&mut self, finds: Finds, cx: &mut Context<Self>) {
        self.finds = Some(finds);
        self.discover(cx);
    }

    /// Who knows where a pod's connection answers now, from the app.
    pub fn set_reaches(&mut self, reaches: Reaches) {
        self.reaches = Some(reaches);
    }

    pub(crate) fn reaches(&self) -> Option<Reaches> {
        self.reaches.clone()
    }

    /// What the finder lists now; nothing while nobody wants it.
    pub fn set_found(&mut self, found: Vec<FoundDatabase>, cx: &mut Context<Self>) {
        if self.finding && self.found != found {
            self.found = found;
            cx.notify();
        }
    }

    /// Finding goes on only while a page shows and the setting is on:
    /// hidden or off, nothing is asked for and nothing is listed.
    fn discover(&mut self, cx: &mut Context<Self>) {
        let wanted = self.is_shown() && self.wishes.discover && self.finds.is_some();
        if wanted == self.finding {
            return;
        }
        self.finding = wanted;
        if !wanted {
            self.found.clear();
        }
        if let Some(finds) = self.finds.clone() {
            (finds.shows)(wanted, cx);
        }
        cx.notify();
    }

    /// A found one's connection, filled in: its finder's.
    pub fn open_found(&self, id: &str, cx: &mut App) -> Task<Result<Guess, String>> {
        match self.finds.clone() {
            Some(finds) => (finds.opens)(id.to_owned(), cx),
            None => Task::ready(Err("Nothing finds databases here.".into())),
        }
    }

    pub fn is_shown(&self) -> bool {
        !self.shown.is_empty()
    }

    /// The drivers, made at the first that is asked for.
    pub(crate) fn drivers(&mut self) -> Result<Drivers, String> {
        if self.made.is_none() {
            let Some(ground) = &self.ground else { return Err("No drivers here.".into()) };
            match ground.drivers() {
                Ok((drivers, runtime)) => {
                    self.made = Some(Made { drivers, _runtime: Some(runtime) });
                }
                Err(error) => {
                    let said = format!("The databases couldn't start: {error}");
                    self.cannot = Some(said.clone());
                    return Err(said);
                }
            }
        }
        Ok(self.made.as_ref().map(|it| it.drivers.clone()).expect("made above"))
    }

    /// Its session, made (not opened) at the first that asks.
    pub fn session(&mut self, connection: &Connection, cx: &mut Context<Self>) -> Entity<Session> {
        if let Some(session) = self.sessions.get(&connection.id) {
            return session.clone();
        }
        let hub = cx.weak_entity();
        let store = self.store.clone();
        let session = cx.new(|_| Session::new(connection.clone(), hub, store));
        self.sessions.insert(connection.id.clone(), session.clone());
        cx.notify();
        session
    }

    /// A log query's lines on the saved Loki connection of this id, from `start` until `end`,
    /// which are seconds since 1970. It is connected first, and no statement of a console is
    /// held up by it.
    pub fn logs(
        hub: &Entity<Self>,
        id: &str,
        query: String,
        (start, end, limit): (f64, f64, usize),
        cx: &mut App,
    ) -> Task<Result<Vec<LokiLine>, String>> {
        let Some(connection) = hub.read(cx).connection(id) else {
            return Task::ready(Err("That connection is gone.".into()));
        };
        if connection.kind != Kind::Loki {
            let why = format!("“{}” isn't a Loki connection.", connection.name);
            return Task::ready(Err(why));
        }
        let session = hub.update(cx, |it, cx| it.session(&connection, cx));
        session.update(cx, |it, cx| it.open(cx));
        cx.spawn(async move |cx| {
            let opened = opened(&session, PATIENCE, cx).await?;
            let read = cx.background_spawn(async move {
                let driver = opened.driver.as_any();
                match driver.and_then(|it| it.downcast_ref::<Observability>()) {
                    Some(it) => it.logs(&query, start, end, limit).await,
                    None => Err(DatabaseError::failed("It isn't a Loki connection.")),
                }
            });
            read.await.map_err(|it| it.to_string())
        })
    }

    /// The session that is there, opened or not.
    pub fn session_of(&self, id: &str) -> Option<&Entity<Session>> {
        self.sessions.get(id)
    }

    /// Adds it or puts it in the place of the one of its id, its secrets to the
    /// keychain first. An open session of it is closed: it would go on to the
    /// old address.
    pub fn save(
        &mut self,
        connection: Connection,
        typed: Typed,
        cx: &mut Context<Self>,
    ) -> Result<(), StoreError> {
        let secrets: Vec<(SecretKind, Option<Secret>)> = typed
            .into_iter()
            .filter_map(|(kind, text)| {
                // Empty keeps what is saved: nothing is written for it.
                let text = text.filter(|it| !it.is_empty())?;
                Some((kind, Some(Secret::from(text.to_string()))))
            })
            .collect();
        let given: Vec<(SecretKind, Option<&Secret>)> =
            secrets.iter().map(|(kind, secret)| (*kind, secret.as_ref())).collect();
        self.store().save(connection.clone(), &given)?;
        if let Some(session) = self.sessions.remove(&connection.id) {
            session.update(cx, |it, cx| it.close(cx));
        }
        cx.notify();
        Ok(())
    }

    /// What ran on a connection, kept — its secrets masked first.
    pub fn record(&mut self, recorded: Recorded<'_>, cx: &mut Context<Self>) {
        // An agent's, before any page showed: the history is read first.
        if let Some(folder) = self.kept_from.take() {
            self.kept = Kept::open(&folder);
        }
        self.kept.record(crate::sheet::new_id(), recorded);
        cx.notify();
    }

    /// A query kept under its name on the connection; one of the same name
    /// replaced.
    pub fn save_query(&mut self, name: &str, text: &str, connection: &str, cx: &mut Context<Self>) {
        self.kept.save(crate::sheet::new_id(), name, text, connection);
        cx.notify();
    }

    pub fn rename_query(&mut self, id: &str, name: &str, cx: &mut Context<Self>) {
        self.kept.rename(id, name);
        cx.notify();
    }

    pub fn remove_query(&mut self, id: &str, cx: &mut Context<Self>) {
        self.kept.remove(id);
        cx.notify();
    }

    /// What the panel says of the history's and saved queries' files.
    pub fn kept_notes(&self) -> Vec<String> {
        self.kept.notes()
    }

    /// Takes it out of the list, then its secrets; its session is closed, its
    /// saved queries go with it.
    pub fn delete(&mut self, id: &str, cx: &mut Context<Self>) -> Result<(), StoreError> {
        self.store().delete(id)?;
        self.kept.forget(id);
        if let Some(session) = self.sessions.remove(id) {
            session.update(cx, |it, cx| it.close(cx));
        }
        cx.notify();
        Ok(())
    }

    /// The ssh tunnels that are open, by their near ends.
    pub fn tunnels(&self) -> Vec<Listed> {
        self.made.as_ref().map(|it| it.drivers.tunnels.listed()).unwrap_or_default()
    }

    /// Closes the connection whose ssh that process is: names aren't unique, and one that
    /// was renamed while open keeps its tunnel's.
    pub fn disconnect_tunnel(&mut self, pid: u32, cx: &mut Context<Self>) -> Result<(), String> {
        let found = self.tunnels().into_iter().find(|it| it.pid == pid);
        let found = found.ok_or("The tunnel closed meanwhile: nothing was done.")?;
        if !self.sessions.contains_key(&found.connection) {
            return Err(format!("No connection has the tunnel “{}” now.", found.name));
        }
        self.disconnect(&found.connection, cx);
        Ok(())
    }

    /// Closes its session; the list keeps it.
    pub fn disconnect(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(session) = self.sessions.remove(id) {
            session.update(cx, |it, cx| it.close(cx));
        }
        cx.notify();
    }
}

/// What a connection's secrets are now in the keychain, read off the
/// interface's thread.
pub(crate) fn secrets_of(store: &Mutex<Store>, id: &str) -> Result<Secrets, String> {
    let store = store.lock().unwrap_or_else(PoisonError::into_inner);
    let read = |kind: SecretKind| -> Result<Option<Zeroizing<String>>, String> {
        match store.secret(kind, id) {
            Ok(Some(secret)) => {
                let text = secret.expose_text().ok_or("A saved secret isn't text.")?;
                Ok(Some(Zeroizing::new(text.to_owned())))
            }
            Ok(None) => Ok(None),
            Err(error) => Err(format!("The {} couldn't be read: {error}", kind.raw())),
        }
    };
    Ok(Secrets {
        password: read(SecretKind::Password)?,
        service_account: read(SecretKind::ServiceAccount)?,
        ssh: read(SecretKind::Ssh)?,
        client_key: read(SecretKind::ClientKey)?,
        client_passphrase: read(SecretKind::ClientPassphrase)?,
        registry: read(SecretKind::Registry)?,
    })
}
