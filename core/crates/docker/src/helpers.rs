//! The containers Overterm makes for itself (Swift's `DockerHelpers`): a
//! volume's helpers, both the one a file is read through (never started) and
//! the one a Files tab lists with (running) — so none outlives what made it:
//! one holds its volume, which `docker volume rm` and a prune then refuse.
//!
//! Each is labelled `overterm.helper=1`, which keeps it out of every list
//! ([`ContainerSummary::is_helper`]), `overterm.run` with the run that made
//! it and `overterm.volume` with the volume it holds. Known two ways: what
//! this run made, recorded here as each is made, and what the engine lists
//! with the label — one a crash or a force quit left, or a version before
//! this one, that nothing recorded. Nothing without the label is ever
//! touched here.
//!
//! No async runtime: a removal runs on a thread of its own, blocking on the
//! engine; whoever asks for it waits for it, a second asker for the first's
//! (the engine refuses a second at once, 409, while the first still kills
//! the container, which still holds its volume).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use futures::executor::block_on;
use serde_json::json;

use crate::engine::{DockerError, Engine};
use crate::models::{ContainerState, ContainerSummary};
use crate::volume_files::MOUNT;

/// What marks a container as Overterm's own: `overterm.helper=1`.
pub const LABEL: &str = "overterm.helper";
/// The run that made it.
pub const RUN_LABEL: &str = "overterm.run";
/// The volume it holds (not said by helpers from before 1.5).
pub const VOLUME_LABEL: &str = "overterm.volume";
/// How old a helper of another run is before it is taken for left behind,
/// in seconds: younger, another Overterm on the same engine may still be
/// reading through it.
pub const LEFT_AFTER: i64 = 600;
/// How long a removal on its way elsewhere is waited for.
pub const REMOVAL_PATIENCE: Duration = Duration::from_secs(5);

/// A new run's mark: a random UUID, lowercased, as Swift's `UUID()` says it.
pub fn new_run() -> String {
    let bytes = random::<16>();
    let mut bytes = bytes;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..])
}

/// `N` random bytes; the clock and the process if the system has none to
/// give (a name, not a secret).
fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0; N];
    if getrandom::fill(&mut bytes).is_err() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |it| it.as_nanos());
        let seed = nanos ^ (u128::from(std::process::id()) << 64);
        for (at, byte) in bytes.iter_mut().enumerate() {
            *byte = seed.to_le_bytes()[at % 16].wrapping_add(u8::try_from(at % 256).unwrap_or(0));
        }
    }
    bytes
}

/// A helper's name: `overterm-helper-` or `overterm-files-`, then 8 hex.
pub fn name(kind: &str) -> String {
    let hex: String = random::<4>().iter().map(|byte| format!("{byte:02x}")).collect();
    format!("overterm-{kind}-{hex}")
}

/// What every helper is labelled: Overterm's, `run`'s, and the volume it
/// holds.
pub fn labels(run: &str, volume: &str) -> BTreeMap<String, String> {
    [(LABEL, "1"), (RUN_LABEL, run), (VOLUME_LABEL, volume)]
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value.to_owned()))
        .collect()
}

/// What a run other than `run` left and that doesn't run: one never started
/// (an export's, a save's) holds its volume for good, and no list shows it.
/// Not one another Overterm on the same engine may be reading through
/// still: made over ten minutes before `now` (seconds since 1970). Their
/// IDs, in the list's order. Pure.
pub fn left_behind(helpers: &[ContainerSummary], run: &str, now: i64) -> Vec<String> {
    let before = now - LEFT_AFTER;
    helpers
        .iter()
        .filter(|it| {
            it.is_helper()
                && it.label(RUN_LABEL).map(String::as_str) != Some(run)
                && it.container_state() != ContainerState::Running
                && it.created < before
        })
        .map(|it| it.id.clone())
        .collect()
}

fn seconds_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |it| i64::try_from(it.as_secs()).unwrap_or(i64::MAX))
}

struct Live {
    engine: Engine,
    volume: String,
}

#[derive(Default)]
struct State {
    /// This run's, by ID, until removed.
    live: HashMap<String, Live>,
    /// Removals on their way, by ID.
    removals: HashSet<String>,
}

struct Inner {
    run: String,
    patience: Duration,
    state: Mutex<State>,
    /// Woken as a removal ends.
    ended: Condvar,
}

/// This run's helpers. Cheap to clone; every clone is the same record — one
/// for the app.
#[derive(Clone)]
pub struct Helpers {
    inner: Arc<Inner>,
}

impl Default for Helpers {
    fn default() -> Helpers {
        Helpers::new()
    }
}

impl Helpers {
    /// A run of its own, marked by [`new_run`].
    pub fn new() -> Helpers {
        Helpers::with_run(new_run())
    }

    /// A run marked `run`; a removal on its way elsewhere waited for
    /// [`REMOVAL_PATIENCE`].
    pub fn with_run(run: String) -> Helpers {
        Helpers::with_patience(run, REMOVAL_PATIENCE)
    }

    /// The same, a removal elsewhere waited for `patience` (a test's
    /// milliseconds).
    pub fn with_patience(run: String, patience: Duration) -> Helpers {
        Helpers {
            inner: Arc::new(Inner {
                run,
                patience,
                state: Mutex::default(),
                ended: Condvar::new(),
            }),
        }
    }

    /// This run's mark (`overterm.run`).
    pub fn run(&self) -> &str {
        &self.inner.run
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.inner.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `id`, holding `volume`, made on `engine`: removed at quit if nothing
    /// removes it before.
    pub fn made(&self, id: &str, volume: &str, engine: &Engine) {
        self.state()
            .live
            .insert(id.to_owned(), Live { engine: engine.clone(), volume: volume.to_owned() });
    }

    /// This run's not yet removed.
    pub fn count(&self) -> usize {
        self.state().live.len()
    }

    /// Those made on `engine` and not yet removed, sorted.
    pub fn ids(&self, engine: &Engine) -> Vec<String> {
        let mut ids: Vec<String> = self
            .state()
            .live
            .iter()
            .filter(|(_, live)| live.engine.same(engine))
            .map(|(id, _)| id.clone())
            .collect();
        ids.sort();
        ids
    }

    /// The removal of `id` on its way, begun unless one already is.
    fn begin(&self, id: &str, engine: &Engine) {
        if !self.state().removals.insert(id.to_owned()) {
            return;
        }
        let (helpers, id, engine) = (self.clone(), id.to_owned(), engine.clone());
        thread::spawn(move || {
            block_on(engine.delete_helper(&id, helpers.inner.patience));
            let mut state = helpers.state();
            state.live.remove(&id);
            state.removals.remove(&id);
            drop(state);
            helpers.inner.ended.notify_all();
        });
    }

    /// Waits till none of `ids` is being removed, or `deadline` passes;
    /// whether they all were.
    fn wait(&self, ids: &[String], deadline: Option<Instant>) -> bool {
        let mut state = self.state();
        loop {
            if !ids.iter().any(|id| state.removals.contains(id)) {
                return true;
            }
            state = match deadline {
                None => self.inner.ended.wait(state).unwrap_or_else(PoisonError::into_inner),
                Some(deadline) => {
                    let now = Instant::now();
                    if now >= deadline {
                        return false;
                    }
                    self.inner
                        .ended
                        .wait_timeout(state, deadline - now)
                        .unwrap_or_else(PoisonError::into_inner)
                        .0
                }
            };
        }
    }

    /// Removed, once however many ask: returns when the engine no longer has
    /// it ([`Engine::delete_helper`]). Blocks.
    pub fn remove(&self, id: &str, engine: &Engine) {
        self.begin(id, engine);
        self.wait(&[id.to_owned()], None);
    }

    /// Every helper holding `volume`, removed before it is: Remove and Clean
    /// Up would be refused while one is there. This run's, and what `engine`
    /// lists that mounts it — by the mount, as a helper from before
    /// `overterm.volume` doesn't say it. Blocks.
    pub fn remove_mounting(&self, volume: &str, engine: Option<&Engine>) {
        let mut holding: Vec<(String, Engine)> = self
            .state()
            .live
            .iter()
            .filter(|(_, live)| live.volume == volume)
            .map(|(id, live)| (id.clone(), live.engine.clone()))
            .collect();
        if let Some(engine) = engine
            && let Ok(listed) = block_on(engine.helpers())
        {
            for helper in listed {
                let mounts = helper
                    .mounts
                    .iter()
                    .flatten()
                    .any(|mount| mount.name.as_deref() == Some(volume));
                if mounts && !holding.iter().any(|(id, _)| *id == helper.id) {
                    holding.push((helper.id, engine.clone()));
                }
            }
        }
        for (id, engine) in &holding {
            self.begin(id, engine);
        }
        let ids: Vec<String> = holding.into_iter().map(|(id, _)| id).collect();
        self.wait(&ids, None);
    }

    /// What a run before this one left ([`left_behind`]) among `helpers`, as
    /// `engine` first lists them once it connects: removed, nobody waiting.
    /// Their IDs.
    pub fn sweep(&self, helpers: &[ContainerSummary], engine: &Engine) -> Vec<String> {
        let ids = left_behind(helpers, &self.inner.run, seconds_now());
        for id in &ids {
            self.begin(id, engine);
        }
        ids
    }

    /// At quit: what is left removed, waiting at most `waiting` — a remote
    /// engine's forward is still open (its ssh closed after). Whether all
    /// went in time.
    pub fn remove_all(&self, waiting: Duration) -> bool {
        let helpers: Vec<(String, Engine)> =
            self.state().live.iter().map(|(id, live)| (id.clone(), live.engine.clone())).collect();
        if helpers.is_empty() {
            return true;
        }
        for (id, engine) in &helpers {
            self.begin(id, engine);
        }
        let ids: Vec<String> = helpers.into_iter().map(|(id, _)| id).collect();
        self.wait(&ids, Some(Instant::now() + waiting))
    }

    /// A container made and never started, `volume` at [`MOUNT`] — enough
    /// for the archive endpoint to read and write the volume: nothing runs,
    /// so any image on the engine will do. Only for a volume there is;
    /// labelled, recorded, and removed by the caller ([`Helpers::remove`]).
    /// Its ID. Blocks.
    pub fn make(&self, engine: &Engine, volume: &str, image: &str) -> Result<String, DockerError> {
        block_on(engine.require_volume(volume))?;
        let body = json!({
            "Image": image, "Cmd": ["true"], "Labels": labels(&self.inner.run, volume),
            "HostConfig": {"Binds": [format!("{volume}:{MOUNT}")]},
        });
        let id = block_on(engine.create_helper(&name("helper"), &body))?;
        self.made(&id, volume, engine);
        Ok(id)
    }

    /// `body` with a helper that never starts ([`Helpers::make`]), removed
    /// after, whatever `body` did — gone when this returns.
    pub fn with<T>(
        &self,
        engine: &Engine,
        volume: &str,
        image: &str,
        body: impl FnOnce(&str) -> Result<T, DockerError>,
    ) -> Result<T, DockerError> {
        let helper = self.make(engine, volume, image)?;
        let result = body(&helper);
        self.remove(&helper, engine);
        result
    }

    /// A volume's Files tab's helper: one that runs, so `exec` can list its
    /// folders — `sh` from `image`, as root (a volume's files are a
    /// database's, 999's), with no network, for `lifetime` seconds, then
    /// gone by itself (AutoRemove) should nobody remove it. The image's own
    /// entrypoint is replaced, so none of its startup runs. Only for a volume
    /// there is. A start that fails (no `sh`, a platform this engine can't
    /// run, a volume that won't mount) leaves nothing. `extra` labels never
    /// replace the helper's own. Its ID. Blocks.
    pub fn make_files(
        &self,
        engine: &Engine,
        volume: &str,
        image: &str,
        lifetime: i64,
        extra: &BTreeMap<String, String>,
    ) -> Result<String, DockerError> {
        block_on(engine.require_volume(volume))?;
        let mut all = extra.clone();
        all.extend(labels(&self.inner.run, volume));
        // Entrypoint and User both said: with an entrypoint the image's
        // command isn't merged in, and an empty user would be the image's.
        let body = json!({
            "Image": image, "Entrypoint": ["sh", "-c", format!("exec sleep {lifetime}")],
            "User": "0:0", "WorkingDir": MOUNT, "Labels": all,
            "HostConfig": {
                "Binds": [format!("{volume}:{MOUNT}")], "AutoRemove": true, "NetworkMode": "none",
            },
        });
        let id = block_on(engine.create_helper(&name("files"), &body))?;
        self.made(&id, volume, engine);
        if let Err(error) = block_on(engine.start_helper(&id)) {
            self.remove(&id, engine);
            return Err(error);
        }
        Ok(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_is_a_version_4_uuid() {
        let run = new_run();
        assert_eq!(run.len(), 36);
        let parts: Vec<&str> = run.split('-').collect();
        assert_eq!(parts.iter().map(|it| it.len()).collect::<Vec<_>>(), [8, 4, 4, 4, 12]);
        assert!(parts[2].starts_with('4'), "{run}");
        assert!(matches!(parts[3].chars().next(), Some('8' | '9' | 'a' | 'b')), "{run}");
        assert!(run.chars().all(|it| it == '-' || it.is_ascii_hexdigit() && !it.is_uppercase()));
        assert_ne!(run, new_run());
    }

    #[test]
    fn a_name_is_its_kind_then_eight_hex() {
        let made = name("files");
        let hex = made.strip_prefix("overterm-files-").expect("the kind");
        assert_eq!(hex.len(), 8);
        assert!(hex.chars().all(|it| it.is_ascii_hexdigit()));
    }

    #[test]
    fn every_helper_says_whose_it_is_and_what_it_holds() {
        let labels = labels("r", "data");
        assert_eq!(labels.get(LABEL).map(String::as_str), Some("1"));
        assert_eq!(labels.get(RUN_LABEL).map(String::as_str), Some("r"));
        assert_eq!(labels.get(VOLUME_LABEL).map(String::as_str), Some("data"));
    }
}
