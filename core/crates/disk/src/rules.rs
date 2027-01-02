//! What a folder of a checkout is: whether it comes back, and by what.
//!
//! A name says little: `build` is anything. A rule asks for its marker beside
//! it (`package.json`, `Cargo.toml`), and Git for the rest: what it tracks is
//! source, and only what it ignores is what the rule says.

use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Class {
    /// A build makes it again.
    Build,
    /// An install does, with the network.
    Dependencies,
    Cache,
    /// Kept nowhere else.
    State,
    /// Git has it.
    Source,
    NotRecognised,
}

impl Class {
    /// In the order they are listed, before their sizes.
    pub const ALL: [Self; 6] = [
        Self::Build,
        Self::Dependencies,
        Self::Cache,
        Self::State,
        Self::Source,
        Self::NotRecognised,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::Build => "Build output",
            Self::Dependencies => "Dependencies",
            Self::Cache => "Cache",
            Self::State => "State",
            Self::Source => "Source",
            Self::NotRecognised => "Not recognised",
        }
    }

    /// The word it is kept and filtered by.
    pub fn key(self) -> &'static str {
        match self {
            Self::Build => "build",
            Self::Dependencies => "dependencies",
            Self::Cache => "cache",
            Self::State => "state",
            Self::Source => "source",
            Self::NotRecognised => "notRecognised",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|class| class.key() == key)
    }

    /// What it comes back by, where no rule says more.
    pub fn comes_back(self) -> &'static str {
        match self {
            Self::Build => "a build",
            Self::Dependencies => "the install command — it needs the network",
            Self::Cache => "the tool, as it needs it",
            Self::State => "never — it is kept nowhere else",
            Self::Source => "git",
            Self::NotRecognised => "not said",
        }
    }
}

/// What must be there for a rule to hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Marker {
    /// Beside the folder.
    Beside(&'static str),
    /// Something beside it whose name ends so.
    BesideEnding(&'static str),
    Inside(&'static str),
    /// Beside it, or in any folder up to the checkout's top.
    UpTo(&'static str),
    /// The folder that it is in has this name.
    ParentNamed(&'static str),
}

/// A name, its marker, and what the folder then is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rule {
    /// `cmake-build-*` is the start of one.
    pub name: &'static str,
    /// Any of them is enough.
    pub markers: &'static [Marker],
    pub class: Class,
    pub comes_back: &'static str,
}

impl Rule {
    pub fn is_named(&self, folder: &str) -> bool {
        match self.name.strip_suffix('*') {
            Some(start) => folder.starts_with(start),
            None => folder == self.name,
        }
    }

    /// Whether only the name says so: Git not asked.
    fn is_met(&self, facts: &Facts<'_>) -> bool {
        // Terraform's two are what they are in `.terraform`, and only there.
        if matches!(self.name, "providers" | "modules") && !facts.is_in_terraform {
            return false;
        }
        self.markers.iter().any(|marker| match *marker {
            Marker::Beside(name) => facts.beside.contains(name),
            Marker::BesideEnding(end) => {
                facts.beside.iter().any(|name| name.len() > end.len() && name.ends_with(end))
            }
            Marker::Inside(name) => facts.inside.contains(name),
            Marker::UpTo(name) => {
                facts.beside.contains(name) || facts.above.iter().any(|names| names.contains(name))
            }
            Marker::ParentNamed(name) => facts.parent == name,
        })
    }
}

const fn rule(
    name: &'static str,
    markers: &'static [Marker],
    class: Class,
    comes_back: &'static str,
) -> Rule {
    Rule { name, markers, class, comes_back }
}

use Class::{Build, Cache, Dependencies};
use Marker::{Beside, BesideEnding, Inside, ParentNamed, UpTo};

const NODE: &[Marker] = &[Beside("package.json")];
const PYTHON: &[Marker] =
    &[UpTo("pyproject.toml"), UpTo("setup.py"), UpTo("setup.cfg"), UpTo("requirements.txt")];
const GRADLE: &[Marker] = &[Beside("build.gradle"), Beside("build.gradle.kts")];
const VENV: &str = "the virtual environment made again (it needs the network)";
const TERRAFORM: &str = "terraform init (it needs the network)";

/// The first that is met counts.
pub const RULES: &[Rule] = &[
    rule(".build", &[Beside("Package.swift")], Build, "swift build"),
    rule("target", &[Beside("Cargo.toml")], Build, "cargo build"),
    rule("target", &[Beside("pom.xml")], Build, "mvn package"),
    rule(
        "DerivedData",
        &[BesideEnding(".xcodeproj"), BesideEnding(".xcworkspace"), ParentNamed("ios")],
        Build,
        "an Xcode build",
    ),
    rule(".next", NODE, Build, "next build"),
    rule(".nuxt", NODE, Build, "a Nuxt build"),
    rule(".output", NODE, Build, "a build"),
    rule(".svelte-kit", NODE, Build, "a SvelteKit build"),
    rule(".turbo", NODE, Build, "turbo"),
    rule(".parcel-cache", NODE, Build, "a Parcel build"),
    rule(".angular", NODE, Build, "ng build"),
    rule(".vite", NODE, Build, "a Vite build"),
    rule("storybook-static", NODE, Build, "build-storybook"),
    rule("dist", NODE, Build, "a build"),
    rule("build", NODE, Build, "a build"),
    rule("out", NODE, Build, "a build"),
    rule("__pycache__", PYTHON, Build, "Python, as it runs"),
    rule(".mypy_cache", PYTHON, Build, "mypy"),
    rule(".pytest_cache", PYTHON, Build, "pytest"),
    rule(".ruff_cache", PYTHON, Build, "ruff"),
    rule(".tox", PYTHON, Build, "tox"),
    rule(".nox", PYTHON, Build, "nox"),
    rule(
        ".gradle",
        &[
            Beside("build.gradle"),
            Beside("build.gradle.kts"),
            Beside("settings.gradle"),
            Beside("settings.gradle.kts"),
        ],
        Build,
        "gradle",
    ),
    rule("build", GRADLE, Build, "gradle build"),
    rule("zig-cache", &[Beside("build.zig")], Build, "zig build"),
    rule(".zig-cache", &[Beside("build.zig")], Build, "zig build"),
    rule("zig-out", &[Beside("build.zig")], Build, "zig build"),
    rule("_build", &[Beside("mix.exs")], Build, "mix compile"),
    rule(".dart_tool", &[Beside("pubspec.yaml")], Build, "dart pub get"),
    rule("cmake-build-*", &[Beside("CMakeLists.txt")], Build, "a CMake build"),
    rule("bin", &[BesideEnding(".csproj")], Build, "dotnet build"),
    rule("obj", &[BesideEnding(".csproj")], Build, "dotnet build"),
    rule(".stack-work", &[Beside("stack.yaml")], Build, "stack build"),
    rule("dist-newstyle", &[Beside("cabal.project"), BesideEnding(".cabal")], Build, "cabal build"),
    rule(
        "node_modules",
        NODE,
        Dependencies,
        "the package manager’s install (it needs the network)",
    ),
    rule("Pods", &[Beside("Podfile")], Dependencies, "pod install (it needs the network)"),
    rule(".venv", &[Inside("pyvenv.cfg")], Dependencies, VENV),
    rule("venv", &[Inside("pyvenv.cfg")], Dependencies, VENV),
    rule("deps", &[Beside("mix.exs")], Dependencies, "mix deps.get (it needs the network)"),
    rule("providers", &[BesideEnding(".tf")], Dependencies, TERRAFORM),
    rule("modules", &[BesideEnding(".tf")], Dependencies, TERRAFORM),
    rule(".swiftpm", &[Beside("Package.swift")], Cache, "SwiftPM"),
];

/// What a tool puts in a folder to say that it is a cache.
pub const CACHE_TAG: &str = "CACHEDIR.TAG";
const TAGGED: Rule = rule("*", &[Inside(CACHE_TAG)], Cache, "the tool that tagged it");
/// What a rule asks for inside a folder.
pub const ASKED_INSIDE: [&str; 2] = [CACHE_TAG, "pyvenv.cfg"];

pub type Names = HashSet<String>;

/// What is around a folder.
#[derive(Debug, Clone, Copy)]
pub struct Facts<'a> {
    pub name: &'a str,
    /// What lies in the folder that it is in.
    pub beside: &'a Names,
    pub parent: &'a str,
    /// Of [`ASKED_INSIDE`], what it has.
    pub inside: &'a Names,
    /// What lies in each folder above that one, up to the checkout's top.
    pub above: &'a [&'a Names],
    /// It lies directly in `.terraform`.
    pub is_in_terraform: bool,
}

/// The rule that a folder meets by its name and marker, before Git is asked.
/// The tag counts only where no name does: Cargo tags every `target`, and uv
/// every `.venv`, and those are what their own rules say.
pub fn rule_for(facts: &Facts<'_>) -> Option<&'static Rule> {
    let named = RULES.iter().find(|rule| rule.is_named(facts.name) && rule.is_met(facts));
    named.or_else(|| facts.inside.contains(CACHE_TAG).then_some(&TAGGED))
}

/// Kept nowhere else, but for the two in it that a rule knows.
pub const TERRAFORM_FOLDER: &str = ".terraform";

/// Any rule has this name: worth a look around it.
pub fn is_named(folder: &str) -> bool {
    RULES.iter().any(|rule| rule.is_named(folder))
}

/// What Git said of a folder that meets a rule.
pub fn decide(rule: &Rule, tracks_inside: bool, is_ignored: bool) -> Class {
    match (tracks_inside, is_ignored) {
        (true, _) => Class::Source,
        (false, true) => rule.class,
        (false, false) => Class::NotRecognised,
    }
}

/// Never offered, whatever a rule says: it is kept nowhere else.
pub fn is_state(folder: &str) -> bool {
    if matches!(folder, ".git" | ".terraform" | ".claude" | ".codex" | "data" | "pgdata") {
        return true;
    }
    let lower = folder.to_lowercase();
    lower.starts_with(".env") || lower.ends_with(".tfstate") || lower.contains(".sqlite")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(names: &str) -> Names {
        names.split(',').filter(|name| !name.is_empty()).map(str::to_owned).collect()
    }

    /// `folder | beside | inside | above, from the nearest | class`.
    #[test]
    fn a_name_needs_its_marker() {
        for line in include_str!("../tests/data/rules.txt").lines() {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let parts: Vec<&str> = line.split('|').map(str::trim).collect();
            let [folder, beside, inside, above, expected] = parts[..] else { panic!("{line}") };
            let (parent, name) = folder.rsplit_once('/').unwrap_or(("", folder));
            let (beside, inside) = (names(beside), names(inside));
            let above: Vec<Names> = above.split(';').map(names).collect();
            let facts = Facts {
                name,
                beside: &beside,
                parent,
                inside: &inside,
                above: &above.iter().collect::<Vec<_>>(),
                is_in_terraform: parent == ".terraform",
            };
            let found = rule_for(&facts).map_or("-", |rule| rule.class.key());
            assert_eq!(found, expected, "{line}");
        }
    }

    #[test]
    fn git_has_the_last_word() {
        let rule = RULES.iter().find(|rule| rule.name == "dist").unwrap();
        assert_eq!(decide(rule, true, true), Class::Source, "one file committed in it is enough");
        assert_eq!(decide(rule, false, true), Class::Build);
        assert_eq!(decide(rule, false, false), Class::NotRecognised, "a name alone says little");
    }

    #[test]
    fn what_is_kept_nowhere_else() {
        for state in [".git", ".env", ".env.local", ".ENV", "prod.tfstate", "a.sqlite3", "pgdata"] {
            assert!(is_state(state), "{state}");
        }
        for other in ["target", "environment", "gitignore", "database"] {
            assert!(!is_state(other), "{other}");
        }
    }

    #[test]
    fn a_class_has_one_word() {
        for class in Class::ALL {
            assert_eq!(Class::from_key(class.key()), Some(class));
        }
    }
}
