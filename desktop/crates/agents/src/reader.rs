//! The agents' logs and opencode's database, read for what can be gone on with. Nothing
//! here writes to either.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use futures::executor::block_on;
use overterm_agents::card::Agent;
use overterm_agents::conversations::{Listed, Listing};
use overterm_database::driver::Driver as _;
use overterm_database_sqlite::{SqliteConfig, SqliteDriver};
use overterm_usage::conversations::Conversations;
use overterm_usage::doing::{Page, page};
use overterm_usage::opencode::{self, Kept};
use overterm_usage::places::Places;

/// One for the app: what was read of a log is kept, and the next time only what is new is
/// read. Clones are the same.
#[derive(Clone)]
pub struct Reader(Arc<Mutex<Inner>>);

struct Inner {
    find: Option<Box<dyn FnOnce() -> Places + Send>>,
    logs: Conversations,
    /// opencode's, whether it is there or not.
    database: PathBuf,
}

impl Reader {
    /// Nothing is read before somebody looks. `variable` has the names of other folders
    /// than those in `home`.
    pub fn new(
        home: PathBuf,
        variable: impl Fn(&str) -> Option<OsString> + Send + 'static,
    ) -> Self {
        let database = opencode::database(&home, &variable);
        let find = move || Places::find(&home, variable);
        let logs = Conversations::new(Places::default());
        Self(Arc::new(Mutex::new(Inner { find: Some(Box::new(find)), logs, database })))
    }

    /// The `most` newest that were started in one of `folders` or below it. For a thread
    /// that may wait.
    pub fn list(&self, folders: &[String], most: usize, stop: &AtomicBool) -> Listing {
        let mut inner = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(find) = inner.find.take() {
            inner.logs = Conversations::new(find());
        }
        let found = inner.logs.list(folders, most, stop);
        // Nobody waits for the answer any more.
        let is_over = stop.load(Ordering::Relaxed);
        let of_opencode = match is_over {
            true => Some(Default::default()),
            false => of_opencode(&inner.database, folders, most),
        };
        Listing::of(found, of_opencode, most)
    }
}

/// None: there is a database, and it couldn't be read.
fn of_opencode(file: &Path, folders: &[String], most: usize) -> Option<(Vec<Kept>, bool)> {
    if !file.try_exists().ok()? {
        return Some(Default::default());
    }
    let driver = SqliteDriver::new(SqliteConfig { path: file.to_owned(), read_only: true });
    block_on(driver.connect()).ok()?;
    let ask = |sql: &str, most: usize| Some(block_on(driver.execute(sql, most)).ok()?.rows);
    opencode::list(folders, most, ask)
}

/// Why a conversation can't be read here, before anybody tries.
pub(crate) fn unread(it: &Listed) -> Option<String> {
    let name = it.agent.name();
    let is_read = matches!(it.agent, Agent::Claude | Agent::Codex);
    (!is_read).then(|| {
        format!("{name}'s conversations aren't read here: only its title and what was asked last.")
    })
}

/// Its end, or what stands before `before`. For a thread that may wait. None: it was told
/// to stop.
pub(crate) fn read(
    it: &Listed,
    before: Option<u64>,
    stop: &AtomicBool,
) -> Result<Option<Page>, String> {
    if let Some(why) = unread(it) {
        return Err(why);
    }
    let agent = match it.agent {
        Agent::Codex => overterm_usage::Agent::Codex,
        _ => overterm_usage::Agent::Claude,
    };
    let log = it.log.as_deref().ok_or("It has no log.")?;
    page(agent, log, before, stop).map_err(|error| format!("Its log can't be read: {error}."))
}
