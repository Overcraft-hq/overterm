//! Where each tool keeps its cache, as it does when nobody told it otherwise
//! ([`Places`](super::Places) has the rest).
//!
//! The lists for Linux and Windows are a proposal: [`super::catalog`] doesn't
//! use them until they are agreed to.

use super::places::TERRAFORM;
use crate::system::Os;

/// How a tool's cache is cleaned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    /// By its own command; before it the one that only lists, if it has one.
    Types(&'static str, Option<&'static str>),
    /// The folder goes to the trash.
    Whole,
    /// These folders in it go.
    Parts(&'static [&'static str]),
    /// The same, and only the browsers in it where the person chose the folder: other
    /// things may lie there too.
    Browsers,
    /// All that is in it goes, and it stays.
    Inside,
    /// Not here: why.
    Not(&'static str),
}

/// A tool, and its folder in the home on each system, where it has one there.
#[derive(Debug, Clone, Copy)]
pub struct Tool {
    pub id: &'static str,
    pub name: &'static str,
    mac: Option<&'static str>,
    linux: Option<&'static str>,
    windows: Option<&'static str>,
    pub how: How,
    pub note: &'static str,
    pub is_strong: bool,
    pub takes_all: bool,
}

impl Tool {
    /// It has no place that is its own.
    pub fn is_only_named(&self) -> bool {
        self.mac.is_none() && self.linux.is_none() && self.windows.is_none()
    }

    pub fn path(&self, os: Os) -> Option<&'static str> {
        match os {
            Os::Mac => self.mac,
            Os::Linux => self.linux,
            Os::Windows => self.windows,
        }
    }
}

const fn tool(id: &'static str, name: &'static str, how: How, note: &'static str) -> Tool {
    let (mac, linux, windows) = (None, None, None);
    Tool { id, name, mac, linux, windows, how, note, is_strong: false, takes_all: true }
}

impl Tool {
    const fn at(self, mac: &'static str, linux: &'static str, windows: &'static str) -> Self {
        Self { mac: Some(mac), linux: Some(linux), windows: Some(windows), ..self }
    }

    const fn everywhere(self, path: &'static str) -> Self {
        self.at(path, path, path)
    }

    const fn strong(self) -> Self {
        Self { is_strong: true, ..self }
    }
}

const MODELS: &str = ".cache/huggingface/hub";
pub(super) const YARN: &str = "yarn";

const AGAIN: &str = "dependencies download again on the next build";

pub const TOOLS: &[Tool] = &[
    tool(
        "npm",
        "npm cache",
        How::Types("npm cache clean --force", None),
        "npm heals its cache itself: clearing it only costs downloads",
    )
    .at(".npm/_cacache", ".npm/_cacache", "AppData/Local/npm-cache/_cacache"),
    Tool {
        mac: Some("Library/Caches/Yarn"),
        ..tool(YARN, "Yarn cache", How::Types("yarn cache clean", None), "")
    },
    // From Yarn 2 on the same command is the project's that it is typed in.
    Tool {
        linux: Some(".cache/yarn"),
        windows: Some("AppData/Local/Yarn/Cache"),
        ..tool(
            YARN,
            "Yarn 1 cache",
            How::Types("yarn cache clean", None),
            "Yarn 1’s alone: a later Yarn cleans the project’s that it runs in",
        )
    },
    tool("uv", "uv cache", How::Types("uv cache clean", None), "").at(
        ".cache/uv",
        ".cache/uv",
        "AppData/Local/uv/cache",
    ),
    Tool {
        mac: Some("Library/Caches/pip"),
        linux: Some(".cache/pip"),
        ..tool("pip", "pip cache", How::Types("pip3 cache purge", None), "")
    },
    Tool {
        windows: Some("AppData/Local/pip/Cache"),
        ..tool("pip", "pip cache", How::Types("pip cache purge", None), "")
    },
    tool(
        "go-build",
        "Go build cache",
        How::Types("go clean -cache", Some("go clean -n -cache")),
        "",
    )
    .at("Library/Caches/go-build", ".cache/go-build", "AppData/Local/go-build"),
    tool(
        "go-mod",
        "Go module cache",
        How::Types("go clean -modcache", Some("go clean -n -modcache")),
        "modules download again on the next build",
    )
    .everywhere("go/pkg/mod")
    .strong(),
    Tool {
        mac: Some("Library/Caches/Homebrew"),
        linux: Some(".cache/Homebrew"),
        takes_all: false,
        ..tool(
            "brew",
            "Homebrew cache",
            How::Types("brew cleanup -s", Some("brew cleanup -n -s")),
            "also removes old installed versions of every formula and cask — not counted here",
        )
        .strong()
    },
    // The index beside them stays: it is small, and slow to fetch.
    tool(
        "cargo",
        "Cargo registry",
        How::Parts(&["cache", "src"]),
        "crates download again on the next build",
    )
    .everywhere(".cargo/registry"),
    tool("gradle", "Gradle caches", How::Whole, AGAIN).everywhere(".gradle/caches"),
    tool(
        "puppeteer",
        "Puppeteer browsers",
        How::Browsers,
        "Chrome downloads again on the next install",
    )
    .everywhere(".cache/puppeteer"),
    tool("playwright", "Playwright browsers", How::Browsers, "again with npx playwright install")
        .at("Library/Caches/ms-playwright", ".cache/ms-playwright", "AppData/Local/ms-playwright"),
    Tool {
        mac: Some(MODELS),
        ..tool(
            "huggingface",
            "Hugging Face models",
            How::Whole,
            "models download again on their next use",
        )
        .strong()
    },
    // Its own command knows what nothing names any more.
    Tool {
        linux: Some(MODELS),
        windows: Some(MODELS),
        takes_all: false,
        ..tool(
            "huggingface",
            "Hugging Face models",
            How::Types("hf cache prune", Some("hf cache prune --dry-run")),
            "only revisions that no branch or tag names go; a whole model goes by hf cache rm",
        )
        .strong()
    },
    // Listed where the person's environment names one: there is no other to know of.
    tool(
        TERRAFORM,
        "Terraform providers",
        How::Not("roots link to it: delete it yourself, then init each root again"),
        "the plugin cache that TF_PLUGIN_CACHE_DIR names",
    ),
    Tool {
        mac: Some("Library/Developer/Xcode/DerivedData"),
        ..tool(
            "xcode-derived",
            "Xcode DerivedData",
            How::Inside,
            "projects build from scratch next time",
        )
    },
    Tool {
        mac: Some("Library/Caches"),
        ..tool(
            "lib-caches",
            "~/Library/Caches",
            How::Not("apps’ own: each app cleans its own"),
            "counts several caches above again",
        )
    },
    Tool {
        linux: Some(".cache"),
        ..tool(
            "lib-caches",
            "~/.cache",
            How::Not("apps’ own: each app cleans its own"),
            "counts several caches above again",
        )
    },
    Tool { mac: Some(".Trash"), ..tool("trash", "Trash", How::Not("emptied in Finder"), TRASH) },
    Tool {
        linux: Some(".local/share/Trash"),
        ..tool("trash", "Trash", How::Not("emptied in your file manager"), TRASH)
    },
];

const TRASH: &str = "what was moved there stays on disk until it is emptied";

pub fn pnpm_store(os: Os) -> &'static str {
    match os {
        Os::Mac => "Library/pnpm/store",
        Os::Linux => ".local/share/pnpm/store",
        Os::Windows => "AppData/Local/pnpm/store",
    }
}

pub fn mise_installs(os: Os) -> &'static str {
    match os {
        Os::Mac | Os::Linux => ".local/share/mise/installs",
        Os::Windows => "AppData/Local/mise/installs",
    }
}

/// What an installer's name ends with.
pub fn installers(os: Os) -> &'static [&'static str] {
    match os {
        Os::Mac => &["dmg", "pkg", "zip", "iso", "xip"],
        Os::Linux => &["deb", "rpm", "appimage", "zip", "iso"],
        Os::Windows => &["exe", "msi", "msix", "zip", "iso"],
    }
}
