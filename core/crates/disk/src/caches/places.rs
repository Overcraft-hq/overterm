//! Where a tool was told to keep its cache, by the environment that it is started with.
//!
//! On macOS only what isn't in a place of its own: the list there is of the places that
//! were agreed to. A folder that is named must be a whole path, and none that the home
//! folder is in.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use overterm_platform::process::Environment;

use super::under;
use crate::classify::is_plain;
use crate::system::Os;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Places {
    /// By the tool's name in [`TOOLS`](super::tools::TOOLS), `pnpm` and `mise`.
    named: BTreeMap<&'static str, PathBuf>,
    /// What the person set themselves of these, for the tool alone: other things may lie
    /// there too.
    own: Vec<&'static str>,
    /// Windows' `AppData/Local`, where that is elsewhere.
    local: Option<PathBuf>,
}

/// The terraform that the person starts and the app's share it.
pub(super) const TERRAFORM: &str = "terraform";

impl Places {
    pub fn of(os: Os, home: &Path, environment: &Environment) -> Self {
        let mut places = Self::default();
        let named = |name: &str| {
            let path = PathBuf::from(environment.get(name)?);
            (is_plain(&path) && !home.starts_with(&path)).then_some(path)
        };
        if let Some(path) = named("TF_PLUGIN_CACHE_DIR") {
            places.named.insert(TERRAFORM, path);
        }
        if os == Os::Mac {
            return places;
        }
        // First what all programs are told, then what each is.
        if os == Os::Linux {
            let shared = [("XDG_CACHE_HOME", CACHES), ("XDG_DATA_HOME", DATA)];
            for (name, tools) in shared {
                let Some(folder) = named(name) else { continue };
                for (tool, path) in tools {
                    places.named.insert(tool, under(&folder, path));
                }
            }
        } else {
            places.local = named("LOCALAPPDATA");
        }
        for (name, tool, path) in OWN {
            if let Some(folder) = named(name) {
                places.named.insert(tool, under(&folder, path));
                places.own.push(tool);
            }
        }
        // Several may be named: the first has the modules.
        let go = environment.get("GOMODCACHE").is_none().then(|| environment.get("GOPATH"));
        let go = go.flatten().and_then(|it| std::env::split_paths(it).next());
        if let Some(go) = go.filter(|it| is_plain(it)) {
            places.named.insert("go-mod", under(&go, "pkg/mod"));
        }
        places
    }

    /// Where the tool keeps it, which is `path` in the home folder by itself.
    pub(super) fn path(&self, tool: &str, home: &Path, path: Option<&str>) -> Option<PathBuf> {
        if let Some(named) = self.named.get(tool) {
            return Some(named.clone());
        }
        let path = path?;
        let local = self.local.as_deref().zip(path.strip_prefix("AppData/Local/"));
        Some(local.map_or_else(|| under(home, path), |(local, rest)| under(local, rest)))
    }

    /// The person chose the folder for it.
    pub(super) fn is_own(&self, tool: &str) -> bool {
        self.own.contains(&tool)
    }
}

const CACHES: &[(&str, &str)] = &[
    ("yarn", "yarn"),
    ("uv", "uv"),
    ("pip", "pip"),
    ("go-build", "go-build"),
    ("brew", "Homebrew"),
    ("playwright", "ms-playwright"),
    ("huggingface", "huggingface/hub"),
    ("lib-caches", ""),
];

const DATA: &[(&str, &str)] =
    &[("trash", "Trash"), ("pnpm", "pnpm/store"), ("mise", "mise/installs")];

/// The later wins where a tool has several.
const OWN: &[(&str, &str, &str)] = &[
    ("NPM_CONFIG_CACHE", "npm", "_cacache"),
    ("npm_config_cache", "npm", "_cacache"),
    ("YARN_CACHE_FOLDER", "yarn", ""),
    ("UV_CACHE_DIR", "uv", ""),
    ("PIP_CACHE_DIR", "pip", ""),
    ("GOCACHE", "go-build", ""),
    ("GOMODCACHE", "go-mod", ""),
    ("HOMEBREW_CACHE", "brew", ""),
    ("CARGO_HOME", "cargo", "registry"),
    ("GRADLE_USER_HOME", "gradle", "caches"),
    ("PUPPETEER_CACHE_DIR", "puppeteer", ""),
    ("PLAYWRIGHT_BROWSERS_PATH", "playwright", ""),
    ("HF_HOME", "huggingface", "hub"),
    ("HF_HUB_CACHE", "huggingface", ""),
    ("PNPM_HOME", "pnpm", "store"),
    ("MISE_DATA_DIR", "mise", "installs"),
    ("MISE_INSTALLS_DIR", "mise", ""),
];
