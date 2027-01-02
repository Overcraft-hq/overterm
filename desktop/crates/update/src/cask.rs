//! Whether the running Mac app is the one a Homebrew cask manages (Swift's
//! `UpdateChecker.caskroom`, `isCaskApp`; SET-U12). The Swift app's cask is
//! `overterm`; the preview's is a cask of its own, so that neither upgrade
//! touches the other (docs/rust.md, Updates).

/// A cask, and the app it puts in Applications.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cask {
    /// Homebrew's name for it.
    pub name: &'static str,
    /// The bundle's folder name.
    pub app: &'static str,
}

/// The shipped Swift app's.
pub const OVERTERM: Cask = Cask { name: "overterm", app: "Overterm.app" };
/// The Rust preview's, beside it.
pub const PREVIEW: Cask = Cask { name: "overterm-preview", app: "Overterm Preview.app" };

impl Cask {
    /// The line that updates it — typed into a tab, never run.
    pub fn upgrade(&self) -> String {
        format!("brew upgrade --cask {}", self.name)
    }

    /// Where Homebrew keeps it, the first that `exists`: Apple silicon's
    /// prefix, then Intel's. None: not installed by the cask.
    pub fn caskroom(&self, exists: impl Fn(&str) -> bool) -> Option<String> {
        [
            format!("/opt/homebrew/Caskroom/{}", self.name),
            format!("/usr/local/Caskroom/{}", self.name),
        ]
        .into_iter()
        .find(|it| exists(it))
    }

    /// Whether `bundle`, the running app's path, is the one the cask manages:
    /// moved to /Applications (or ~/Applications) under its name, or linked
    /// from `caskroom`. A copy run from anywhere else isn't.
    pub fn is_cask_app(&self, bundle: &str, caskroom: &str, home: &str) -> bool {
        let home = home.trim_end_matches('/');
        let places =
            [format!("/Applications/{}", self.app), format!("{home}/Applications/{}", self.app)];
        places.iter().any(|it| it == bundle) || bundle.starts_with(&format!("{caskroom}/"))
    }
}
