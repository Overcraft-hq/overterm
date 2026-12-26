//! The files a server wants to hear of: what it registered, which folders
//! that means watching, and which changes it is then told.
//!
//! That we watch for it changes what a server does. gopls then watches its
//! modules' files and without it nothing; rust-analyzer stops its own
//! watcher; clangd asks for nothing.
//!
//! Paths have `/` between their names here ([`slashed`]).

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use overterm_platform::watch::Item;
use serde_json::Value;

use crate::glob::{self, Glob, below};
use crate::uri;

pub(crate) const METHOD: &str = "workspace/didChangeWatchedFiles";

/// Folders watched besides the root. A server that names more, or the whole
/// disk, doesn't get it.
const MOST_FOLDERS: usize = 16;
/// Patterns kept of one server.
const MOST_WATCHERS: usize = 2_000;

/// The protocol's `FileChangeType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Created = 1,
    Changed = 2,
    Deleted = 3,
}

impl Kind {
    /// In its `WatchKind`.
    fn bit(self) -> u64 {
        1 << (self as u64 - 1)
    }
}

#[derive(Debug, Clone)]
struct Watcher {
    glob: Glob,
    /// The pattern is of what is below this folder, a real path.
    base: Option<String>,
    kinds: u64,
    /// The folder as the server wrote it, where the real path is another
    /// (`/tmp` is `/private/tmp`): it is told of it by its own name.
    written: Option<String>,
}

impl Watcher {
    fn new(asked: &Value, real: &impl Fn(&str) -> String) -> Option<Self> {
        let kinds = asked["kind"].as_u64().unwrap_or(7);
        let written = |folder: &str, real: &str| (folder != real).then(|| folder.to_owned());
        let pattern = &asked["globPattern"];
        if let Some(pattern) = pattern.as_str() {
            let Some(folder) = glob::folder(pattern).filter(|&folder| folder != "/") else {
                return Some(Self { glob: Glob::new(pattern)?, base: None, kinds, written: None });
            };
            let there = real(folder);
            let glob = Glob::new(&format!("{there}{}", &pattern[folder.len()..]))?;
            return Some(Self { glob, base: None, kinds, written: written(folder, &there) });
        }
        // A folder's name, or a workspace folder that has one.
        let base = &pattern["baseUri"];
        let base = slashed(&uri::path(base.as_str().or(base["uri"].as_str())?)?)?;
        let there = real(&base);
        let glob = Glob::new(pattern["pattern"].as_str()?)?;
        Some(Self { glob, kinds, written: written(&base, &there), base: Some(there) })
    }

    fn folder(&self) -> Option<&str> {
        self.base.as_deref().or_else(|| glob::folder(self.glob.pattern()))
    }

    fn matches(&self, path: &str, root: &str) -> bool {
        if let Some(base) = &self.base {
            return below(path, base).is_some_and(|rest| self.glob.matches(rest));
        }
        self.glob.matches(path)
            || !glob::is_full(self.glob.pattern())
                && below(path, root).is_some_and(|rest| self.glob.matches(rest))
    }
}

/// By the registrations' names.
#[derive(Debug, Clone, Default)]
pub(crate) struct Watched(BTreeMap<String, Vec<Watcher>>);

impl Watched {
    /// Keeps what a `client/registerCapability` says of watched files; `real`
    /// gives a folder's real path, as changes are told with. Whether there was
    /// any.
    pub(crate) fn register(&mut self, params: &Value, real: impl Fn(&str) -> String) -> bool {
        let mut has_changed = false;
        for (id, options) in named(&params["registrations"]) {
            self.0.remove(id);
            let room = MOST_WATCHERS.saturating_sub(self.watchers().count());
            let asked = options["registerOptions"]["watchers"].as_array().into_iter().flatten();
            let watchers = asked.filter_map(|asked| Watcher::new(asked, &real)).take(room);
            let watchers: Vec<_> = watchers.collect();
            self.0.insert(id.to_owned(), watchers);
            has_changed = true;
        }
        has_changed
    }

    /// The specification spells it `unregisterations`; servers also as it
    /// should be.
    pub(crate) fn unregister(&mut self, params: &Value) -> bool {
        let names = named(&params["unregisterations"]).chain(named(&params["unregistrations"]));
        names.fold(false, |has_changed, (id, _)| self.0.remove(id).is_some() || has_changed)
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.watchers().next().is_none()
    }

    fn watchers(&self) -> impl Iterator<Item = &Watcher> {
        self.0.values().flatten()
    }

    /// What to watch: the root, and what was named outside it. Never all of a
    /// disk nor the home folder, not as the root either: a file opened from
    /// the home folder has it for its root, and `**` there is every file the
    /// person has.
    pub(crate) fn folders(&self, root: &str, home: &str) -> Vec<String> {
        if self.is_empty() {
            return Vec::new();
        }
        let has_root = may_watch(root, home);
        let mut others: Vec<&str> = Vec::new();
        for folder in self.watchers().filter_map(Watcher::folder) {
            let is_above = below(root, folder).is_some();
            let is_inside = has_root && (folder == root || below(folder, root).is_some());
            if may_watch(folder, home) && !is_above && !is_inside && !others.contains(&folder) {
                others.push(folder);
                if others.len() == MOST_FOLDERS {
                    break;
                }
            }
        }
        others.sort_unstable();
        let is_outer = |folder: &&&str| !others.iter().any(|other| below(folder, other).is_some());
        let outer = others.iter().filter(is_outer).copied();
        has_root.then_some(root).into_iter().chain(outer).map(str::to_owned).collect()
    }

    /// What to tell of these changes: a path once, by what is there now.
    pub(crate) fn changes(
        &self,
        items: &[Item],
        root: &str,
        is_there: impl Fn(&Path) -> bool,
    ) -> Vec<(String, Kind)> {
        let mut changes: Vec<(String, Kind)> = Vec::new();
        let mut places: HashMap<String, usize> = HashMap::new();
        for item in items {
            let has_changed = item.created || item.removed || item.modified || item.renamed;
            let Some(path) = slashed(&item.path).filter(|path| has_changed && !is_left_out(path))
            else {
                continue;
            };
            let kind = match is_there(&item.path) {
                true if item.created || item.renamed => Kind::Created,
                true => Kind::Changed,
                false => Kind::Deleted,
            };
            // `**/` is a pattern of folders.
            let folder = item.is_folder.then(|| format!("{path}/"));
            let is_asked_for = self.watchers().any(|watcher| {
                watcher.kinds & kind.bit() != 0
                    && (watcher.matches(&path, root)
                        || folder.as_ref().is_some_and(|folder| watcher.matches(folder, root)))
            });
            if !is_asked_for {
                continue;
            }
            match places.get(&path) {
                Some(&at) => changes[at].1 = kind,
                None => {
                    places.insert(path.clone(), changes.len());
                    changes.push((path, kind));
                }
            }
        }
        changes
    }

    /// A real path as the server knows it: by its own name for the longest
    /// folder that holds it. `root` is the root's real path, `written` as it
    /// was given to the server.
    pub(crate) fn as_written(&self, path: &str, root: &str, written: &str) -> String {
        let folders = self
            .watchers()
            .filter_map(|watcher| Some((watcher.folder()?, watcher.written.as_deref()?)));
        folders
            .chain([(root, written)])
            .filter_map(|(real, written)| {
                let rest = if path == real { "" } else { below(path, real)? };
                let slash = if rest.is_empty() { "" } else { "/" };
                Some((real.len(), format!("{written}{slash}{rest}")))
            })
            .max_by_key(|(length, _)| *length)
            .map_or_else(|| path.to_owned(), |(_, path)| path)
    }
}

fn named(list: &Value) -> impl Iterator<Item = (&str, &Value)> {
    let list = list.as_array().into_iter().flatten();
    list.filter(|one| one["method"] == METHOD).filter_map(|one| Some((one["id"].as_str()?, one)))
}

/// Not a disk, a folder right in it (`/Users`) or another disk
/// (`/Volumes/x`), and not the home folder or one above it.
fn may_watch(folder: &str, home: &str) -> bool {
    let names: Vec<&str> = folder.split('/').skip(1).filter(|name| !name.is_empty()).collect();
    // On Windows work is often right in the disk: `C:\src`.
    let least = if cfg!(windows) { 1 } else { 2 };
    names.len() >= least
        && !(names.len() == 2 && names[0] == "Volumes")
        && folder != home
        && below(home, folder).is_none()
}

/// What nobody is told of, as in VS Code: git's own store, and the inside of
/// a package in `node_modules` (the package's folder still is).
fn is_left_out(path: &str) -> bool {
    ["/.git/objects/", "/.git/subtree-cache/", "/.hg/store/"].iter().any(|part| path.contains(part))
        || path.split_once("/node_modules/").is_some_and(|(_, package)| package.contains('/'))
}

/// Whether nothing in this folder is told of, so it needn't be watched.
pub(crate) fn may_skip(folder: &Path) -> bool {
    slashed(folder).is_some_and(|folder| is_left_out(&(folder + "/.")))
}

/// With `/` between the names, and as Windows says it without `\\?\`.
/// Nothing for a path that isn't Unicode: a server can't be told of it.
pub(crate) fn slashed(path: &Path) -> Option<String> {
    let path = path.to_str()?;
    if !cfg!(windows) {
        return Some(path.to_owned());
    }
    let path = path.replace('\\', "/");
    let plain = match path.strip_prefix("//?/") {
        Some(rest) => rest.strip_prefix("UNC/").map_or(rest.to_owned(), |rest| format!("//{rest}")),
        None => path,
    };
    Some(plain)
}

/// The real path, every link on the way resolved; as given if it isn't there.
pub(crate) fn real(path: &str) -> String {
    Path::new(path).canonicalize().ok().and_then(|path| slashed(&path)).unwrap_or(path.to_owned())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const ROOT: &str = if cfg!(windows) { "C:/acme/repo" } else { "/acme/repo" };
    const HOME: &str = if cfg!(windows) { "C:/Users/acme" } else { "/Users/acme" };

    /// The tests' paths are written as macOS has them.
    fn here(path: &str) -> String {
        if cfg!(windows) && path.starts_with('/') { format!("C:{path}") } else { path.to_owned() }
    }

    fn there(path: &str) -> &str {
        path.strip_prefix("C:").unwrap_or(path)
    }

    /// One registration of these watchers.
    fn registered(watchers: Value) -> Watched {
        registered_at(watchers, |path| path.to_owned())
    }

    fn registered_at(mut watchers: Value, real: impl Fn(&str) -> String) -> Watched {
        for watcher in watchers.as_array_mut().unwrap() {
            let pattern = &mut watcher["globPattern"];
            if let Some(full) = pattern.as_str() {
                *pattern = here(full).into();
                continue;
            }
            let base = &mut pattern["baseUri"];
            let name = if base.is_object() { &mut base["uri"] } else { base };
            if let Some(folder) = name.as_str() {
                let folder = here(folder.trim_start_matches("file://"));
                let slash = if cfg!(windows) { "/" } else { "" };
                *name = format!("file://{slash}{folder}").into();
            }
        }
        let mut watched = Watched::default();
        let params = json!({"registrations": [
            {"id": "one", "method": METHOD, "registerOptions": {"watchers": watchers}},
        ]});
        assert!(watched.register(&params, real));
        watched
    }

    fn base(folder: &str, pattern: &str) -> Value {
        json!({"globPattern": {"baseUri": format!("file://{folder}"), "pattern": pattern}})
    }

    /// `+` made, `~` written, `-` gone, `>` renamed, `m` its attributes; a `/`
    /// at the end is a folder.
    fn item(told: &str) -> Item {
        let (marks, path) = told.split_once(' ').unwrap();
        let has = |mark: char| marks.contains(mark);
        Item {
            path: here(path.trim_end_matches('/')).into(),
            is_folder: path.ends_with('/'),
            created: has('+'),
            removed: has('-'),
            modified: has('~'),
            renamed: has('>'),
            metadata: has('m'),
        }
    }

    /// What is told of these; each is there unless it says it is gone.
    fn told(watched: &Watched, items: &[&str]) -> Vec<String> {
        let items: Vec<Item> = items.iter().map(|told| item(told)).collect();
        let is_there = |path: &Path| !items.iter().any(|item| item.path == path && item.removed);
        let changes = watched.changes(&items, ROOT, is_there);
        changes.iter().map(|(path, kind)| format!("{} {}", there(path), *kind as u8)).collect()
    }

    fn folders(watched: &Watched, root: &str) -> Vec<String> {
        let folders = watched.folders(&here(root), HOME);
        folders.iter().map(|folder| there(folder).to_owned()).collect()
    }

    // What each server registers: gopls' and sourcekit-lsp's as they sent
    // it, rust-analyzer's and pyright's as their code builds it, vtsls' as VS
    // Code asks for tsserver, terraform-ls' by what it needs to hear.

    #[test]
    fn gopls() {
        let watched = registered(json!([
            {"globPattern": "**/*.{mod,work}", "kind": 7},
            base("/acme/repo", "**/*.{go,mod,sum,work}"),
        ]));
        assert_eq!(folders(&watched, "/acme/repo"), ["/acme/repo"]);
        let items = [
            "+ /acme/repo/cmd/main.go",
            "~ /acme/repo/go.sum",
            "- /acme/repo/old.go",
            "~ /acme/repo/README.md",
            "+ /acme/repo/.git/objects/ab/cdef",
            "+~ /acme/repo/cmd/main.go",
        ];
        assert_eq!(
            told(&watched, &items),
            ["/acme/repo/cmd/main.go 1", "/acme/repo/go.sum 2", "/acme/repo/old.go 3"]
        );
    }

    #[test]
    fn a_full_pattern_is_of_the_real_folder() {
        let watched =
            registered_at(json!([{"globPattern": "/tmp/acme/go/**/*.{go,mod}"}]), |path| {
                path.replace("/tmp/", "/private/tmp/")
            });
        let changes = ["~ /private/tmp/acme/go/a.go", "~ /private/tmp/acme/a.go"];
        assert_eq!(told(&watched, &changes), ["/private/tmp/acme/go/a.go 2"]);
    }

    #[test]
    fn rust_analyzer() {
        let watched = registered(json!([
            base("/acme/repo", "**/*.rs"),
            base("/acme/repo", "**/Cargo.{toml,lock}"),
            base("/acme/repo", "**/rust-analyzer.toml"),
            {"globPattern": "/acme/shared-crate/Cargo.toml"},
            base("/acme/shared-crate", "**/*.rs"),
        ]));
        assert_eq!(folders(&watched, "/acme/repo"), ["/acme/repo", "/acme/shared-crate"]);
        let items = [
            "~ /acme/repo/src/lib.rs",
            "~ /acme/repo/Cargo.lock",
            "+ /acme/repo/target/debug/build.log",
            "- /acme/shared-crate/src/a.rs",
            "~ /acme/shared-crate/Cargo.toml",
        ];
        assert_eq!(
            told(&watched, &items),
            [
                "/acme/repo/src/lib.rs 2",
                "/acme/repo/Cargo.lock 2",
                "/acme/shared-crate/src/a.rs 3",
                "/acme/shared-crate/Cargo.toml 2",
            ]
        );
    }

    #[test]
    fn sourcekit_lsp() {
        let watched = registered(
            json!([{"globPattern": "**/*", "kind": 7}, {"globPattern": "**/*.swift", "kind": 2}]),
        );
        let items = [
            "~ /acme/repo/Sources/Acme/a.swift",
            "+ /acme/repo/Package.resolved",
            "~ /acme/repo/node_modules/left-pad/index.js",
            "+ /acme/repo/node_modules/left-pad/",
            "m /acme/repo/Sources/Acme/b.swift",
        ];
        assert_eq!(
            told(&watched, &items),
            [
                "/acme/repo/Sources/Acme/a.swift 2",
                "/acme/repo/Package.resolved 1",
                "/acme/repo/node_modules/left-pad 1",
            ]
        );
    }

    #[test]
    fn terraform_ls() {
        let folder = |pattern: &str, kind: u8| {
            json!({"kind": kind, "globPattern": {
                "baseUri": {"uri": "file:///acme/repo", "name": "repo"}, "pattern": pattern,
            }})
        };
        let watched = registered(json!([
            folder("**/*.{tf,tfvars,tf.json,tfvars.json}", 7),
            folder("**/.terraform/modules/modules.json", 7),
            folder("**/.terraform.lock.hcl", 7),
            folder("**/", 4),
        ]));
        let items = [
            "~ /acme/repo/envs/prod/main.tf",
            "+ /acme/repo/envs/prod/prod.tfvars",
            "+ /acme/repo/envs/prod/.terraform/modules/modules.json",
            "+ /acme/repo/envs/prod/.terraform/providers/x/terraform-provider-null",
            "~ /acme/repo/envs/prod/.terraform.lock.hcl",
            "- /acme/repo/modules/acme-net/",
        ];
        assert_eq!(
            told(&watched, &items),
            [
                "/acme/repo/envs/prod/main.tf 2",
                "/acme/repo/envs/prod/prod.tfvars 1",
                "/acme/repo/envs/prod/.terraform/modules/modules.json 1",
                "/acme/repo/envs/prod/.terraform.lock.hcl 2",
                "/acme/repo/modules/acme-net 3",
            ]
        );
        let deletes = registered(json!([{"globPattern": "**/*.tf", "kind": 4}]));
        assert_eq!(
            told(&deletes, &["~ /acme/repo/a.tf", "- /acme/repo/b.tf"]),
            ["/acme/repo/b.tf 3"]
        );
    }

    #[test]
    fn pyright() {
        let python = "/opt/homebrew/Cellar/python@3.13/3.13.1/lib/python3.13";
        let packages = "/opt/homebrew/lib/python3.13/site-packages";
        let own = "/Users/acme/Library/Python/3.13/lib/python/site-packages";
        let watched = registered(json!([
            {"globPattern": "**/pyrightconfig.json", "kind": 7},
            {"globPattern": "**", "kind": 7},
            base(python, "**"),
            base(packages, "**"),
            base(own, "**"),
        ]));
        assert_eq!(folders(&watched, "/acme/repo"), ["/acme/repo", own, python, packages]);
        let module = format!("{packages}/globex/__init__.py");
        assert_eq!(
            told(&watched, &["~ /acme/repo/acme/app.py", &format!("+ {module}")]),
            ["/acme/repo/acme/app.py 2".to_owned(), format!("{module} 1")]
        );
        // A file opened in the home folder: not all that is in it.
        assert_eq!(folders(&watched, "/Users/acme"), [own, python, packages]);
    }

    #[test]
    fn vtsls() {
        let library = "/Users/acme/Library/Application%20Support/Zed/vtsls/lib";
        let watched = registered(json!([
            base("/acme/repo", "tsconfig.json"),
            base("/acme/repo/src", "**"),
            base("/acme/repo/node_modules/@types", "**"),
            base("/acme/node_modules", "*"),
            base(library, "lib.es2022.d.ts"),
        ]));
        assert_eq!(
            folders(&watched, "/acme/repo"),
            ["/acme/repo", &library.replace("%20", " "), "/acme/node_modules"]
        );
        let items = [
            "~ /acme/repo/src/index.ts",
            "~ /acme/repo/README.md",
            "+ /acme/repo/node_modules/@types/node/index.d.ts",
            "+ /acme/node_modules/globex",
        ];
        assert_eq!(
            told(&watched, &items),
            ["/acme/repo/src/index.ts 2", "/acme/node_modules/globex 1"]
        );
    }

    #[test]
    fn clangd_registers_nothing_and_costs_nothing() {
        let mut watched = Watched::default();
        let other =
            json!({"registrations": [{"id": "1", "method": "textDocument/semanticTokens"}]});
        assert!(!watched.register(&other, real));
        for odd in [json!(null), json!({"registrations": 3}), json!({"registrations": [{}, 1]})] {
            assert!(!watched.register(&odd, real));
        }
        assert!(watched.is_empty() && folders(&watched, "/acme/repo").is_empty());
        assert!(told(&watched, &["~ /acme/repo/a.c"]).is_empty());
    }

    #[test]
    fn what_was_registered_goes_by_its_name() {
        let mut watched = Watched::default();
        let register = |id: &str, pattern: &str| {
            json!({"registrations": [{"id": id, "method": METHOD,
                "registerOptions": {"watchers": [{"globPattern": pattern}, {"globPattern": 4}]}}]})
        };
        let gone = |key: &str, id: &str| json!({key: [{"id": id, "method": METHOD}]});
        watched.register(&register("a", "**/*.go"), real);
        watched.register(&register("b", "**/*.rs"), real);
        let has = |watched: &Watched, path: &str| !told(watched, &[path]).is_empty();
        assert!(has(&watched, "~ /acme/repo/a.go") && has(&watched, "~ /acme/repo/a.rs"));
        assert!(watched.unregister(&gone("unregisterations", "a")));
        assert!(!has(&watched, "~ /acme/repo/a.go") && has(&watched, "~ /acme/repo/a.rs"));
        assert!(!watched.unregister(&gone("unregistrations", "a")));
        assert!(watched.unregister(&gone("unregistrations", "b")) && watched.is_empty());
        // Registered twice, the second is it; and there is a most.
        watched.register(&register("a", "**/*.go"), real);
        watched.register(&register("a", "**/*.rs"), real);
        assert!(!has(&watched, "~ /acme/repo/a.go") && has(&watched, "~ /acme/repo/a.rs"));
        for id in 0..MOST_WATCHERS + 10 {
            watched.register(&register(&format!("n{id}"), "*"), real);
        }
        assert_eq!(watched.watchers().count(), MOST_WATCHERS);
    }

    #[test]
    fn never_all_of_a_disk_nor_the_home_folder() {
        let watched = registered(json!([
            {"globPattern": "/**/*.go"},
            base("/", "**/*.go"),
            base("/Users", "**/*.go"),
            base("/Users/acme", "**/*.go"),
            base("/acme", "**/*.go"),
            base("/acme/repo/sub", "**/*.go"),
            base("/globex/lib", "**/*.go"),
            base("/globex/lib/inner", "**/*.go"),
            base("/Volumes/acme-disk", "**/*.go"),
        ]));
        assert_eq!(folders(&watched, "/acme/repo"), ["/acme/repo", "/globex/lib"]);
        for root in ["/", "/Users", "/Users/acme", "/Volumes/acme-disk"] {
            assert!(!folders(&watched, root).contains(&root.to_owned()), "{root}");
        }
        let everything = registered(json!([{"globPattern": "**"}]));
        assert!(folders(&everything, "/Users/acme").is_empty());
        assert_eq!(folders(&everything, "/Volumes/acme-disk/src"), ["/Volumes/acme-disk/src"]);
        assert_eq!(folders(&everything, "/Users/acme/src/app"), ["/Users/acme/src/app"]);
        let many = (0..40).map(|at| base(&format!("/globex/lib{at}"), "**")).collect();
        assert_eq!(folders(&registered(many), "/acme/repo").len(), 1 + MOST_FOLDERS);
    }

    #[test]
    fn a_server_is_told_by_its_own_names() {
        let watched = registered_at(
            json!([
                base("/tmp/acme-lib", "**/*.py"),
                {"globPattern": "/acme/linked-lib/**/*.py"},
                base("/acme/plain-lib/", "**/*.py"),
            ]),
            |path| match there(path) {
                "/tmp/acme-lib" => here("/private/tmp/acme-lib"),
                "/acme/linked-lib" => here("/globex/vendored-lib"),
                _ => path.to_owned(),
            },
        );
        let root = "/private/var/acme/repo";
        assert_eq!(
            folders(&watched, root),
            [root, "/acme/plain-lib", "/globex/vendored-lib", "/private/tmp/acme-lib"]
        );
        for (real, written) in [
            ("/private/tmp/acme-lib/acme/x.py", "/tmp/acme-lib/acme/x.py"),
            ("/private/tmp/acme-lib", "/tmp/acme-lib"),
            ("/globex/vendored-lib/y.py", "/acme/linked-lib/y.py"),
            ("/private/var/acme/repo/main.py", "/var/acme/repo/main.py"),
            ("/acme/plain-lib/z.py", "/acme/plain-lib/z.py"),
            ("/private/tmp/acme-lib-old/x.py", "/private/tmp/acme-lib-old/x.py"),
        ] {
            let told = watched.as_written(&here(real), &here(root), &here("/var/acme/repo"));
            assert_eq!(there(&told), written);
        }
    }

    #[test]
    fn what_nobody_needs_is_not_watched() {
        let skips = |path: &str| may_skip(Path::new(&here(path)));
        assert!(skips("/acme/repo/.git/objects") && skips("/acme/repo/.git/objects/12"));
        assert!(skips("/acme/repo/node_modules/left-pad"));
        assert!(!skips("/acme/repo/node_modules") && !skips("/acme/repo/.git"));
        assert!(!is_left_out("/acme/repo/.git/HEAD"));
    }
}
