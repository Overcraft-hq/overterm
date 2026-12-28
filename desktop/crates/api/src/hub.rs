//! The app's API client: what the windows share — the environment picked for
//! each collection, the settings, the store an environment's secrets are kept
//! in. Nothing is read before a window shows the page; nothing of Overterm's is
//! written into a collection, nor anywhere else on disk for it.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{App, AppContext as _, Context, Entity, EntityId};
use overterm_api::collection::Collection;
use overterm_api::secrets::EnvironmentSecrets;
use overterm_platform::Platform;
use overterm_platform::secrets::SecretStore;

/// What the app's API client is made from.
#[derive(Clone)]
pub struct Ground {
    pub platform: Platform,
}

/// What Settings ▸ API Client says.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wishes {
    /// `api.enabled`.
    pub is_on: bool,
    /// `api.timeout`, in seconds.
    pub timeout: f64,
    /// `api.followRedirects`.
    pub follow_redirects: bool,
    /// `api.verifyTLS`.
    pub verify_tls: bool,
}

impl Default for Wishes {
    fn default() -> Self {
        Self { is_on: true, timeout: 30.0, follow_redirects: true, verify_tls: true }
    }
}

pub struct Apis {
    /// For a request's file: its watchers, its home.
    pub platform: Platform,
    pub secrets: Arc<EnvironmentSecrets>,
    pub wishes: Wishes,
    /// The environment picked for a collection, by its root: for the session,
    /// never in the collection's files.
    picked: HashMap<PathBuf, Option<String>>,
    /// The pages on screen.
    shown: HashSet<EntityId>,
}

impl Apis {
    pub fn new(ground: Ground, cx: &mut App) -> Entity<Self> {
        let secrets = ground.platform.secrets();
        Self::over(ground.platform, secrets, cx)
    }

    /// Over a store of secrets made elsewhere: a test's, in memory.
    pub fn over(platform: Platform, secrets: Arc<dyn SecretStore>, cx: &mut App) -> Entity<Self> {
        let app_id = platform.app().id;
        let secrets = Arc::new(EnvironmentSecrets::open(secrets, app_id));
        cx.new(|_| Self {
            platform,
            secrets,
            wishes: Wishes::default(),
            picked: HashMap::new(),
            shown: HashSet::new(),
        })
    }

    pub fn set(&mut self, wishes: Wishes, cx: &mut Context<Self>) {
        if self.wishes != wishes {
            self.wishes = wishes;
            cx.notify();
        }
    }

    pub(crate) fn show(&mut self, page: EntityId, is_shown: bool) {
        if is_shown {
            self.shown.insert(page);
        } else {
            self.shown.remove(&page);
        }
    }

    pub fn is_shown(&self) -> bool {
        !self.shown.is_empty()
    }

    /// The environment Send uses for `collection`: the one picked, while the
    /// collection still has it (Swift's `pickedEnvironment`).
    pub fn environment(&self, collection: &Collection) -> Option<String> {
        let name = self.picked.get(&collection.root)?.as_ref()?;
        collection.environments.iter().any(|it| it.name == *name).then(|| name.clone())
    }

    pub fn pick(&mut self, root: &Path, name: Option<String>, cx: &mut Context<Self>) {
        self.picked.insert(root.to_owned(), name);
        cx.notify();
    }
}
