//! A log line's `file:line` opened in the editor: the paths a line names, a
//! container's path mapped through its mounts, else looked for inside the
//! checkout — its tail tried at the checkout's top, then a bounded walk
//! *down* the checkout, never up out of it. Only a file inside the checkout
//! or a mount's folder is opened.
//!
//! Byte offsets throughout, where the Swift app counted UTF-16 units.

use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;
use unicode_segmentation::UnicodeSegmentation;

/// The most a line offers.
pub const PER_LINE: usize = 3;
/// The walk's bounds: entries looked at, and depth.
pub const SEARCH_LIMIT: usize = 20_000;
pub const SEARCH_DEPTH: usize = 12;
/// Folders the walk never enters: built, fetched, not the source.
pub const SKIPPED: [&str; 9] = [
    "node_modules",
    ".build",
    "DerivedData",
    "Pods",
    "vendor",
    "target",
    "dist",
    "build",
    "__pycache__",
];
/// Folders macOS shows as one file, whose insides the walk leaves alone (as
/// Foundation's enumerator does, skipping packages' descendants).
const PACKAGES: [&str; 11] = [
    "app",
    "appex",
    "bundle",
    "framework",
    "kext",
    "plugin",
    "xpc",
    "xcodeproj",
    "xcworkspace",
    "playground",
    "photoslibrary",
];

/// A folder a container mounted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mount {
    /// Inside the container.
    pub destination: String,
    /// On this computer.
    pub source: String,
}

impl Mount {
    pub fn new(destination: &str, source: &str) -> Mount {
        Mount { destination: destination.to_owned(), source: source.to_owned() }
    }
}

/// Where a log's paths are looked for: the checkout the log belongs to — a
/// compose project's working folder, a pod's bound checkout — and the
/// folders its container mounted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogLinkPlace {
    pub checkout: Option<String>,
    /// Whether `checkout` is one Overterm knows (a pod's bound checkout);
    /// else — a container's working-folder label, anybody's to set — it is
    /// looked in only where it is inside a git checkout (`usable_checkout`).
    pub checkout_known: bool,
    pub mounts: Vec<Mount>,
}

impl LogLinkPlace {
    /// A mount's source as this computer's: Docker Desktop's
    /// `/host_mnt/Users/…` unwrapped; one that is `/`, a whole volume, the
    /// home folder or above is never a place to look. An empty checkout is
    /// none.
    pub fn new(
        checkout: Option<&str>,
        checkout_known: bool,
        mounts: Vec<Mount>,
        home: &str,
    ) -> LogLinkPlace {
        let mounts = mounts
            .into_iter()
            .filter_map(|mut mount| {
                if mount.source.starts_with("/host_mnt/") {
                    mount.source = mount.source["/host_mnt".len()..].to_owned();
                }
                let source = normalized(&mount.source);
                (mount.destination.starts_with('/')
                    && mount.source.starts_with('/')
                    && watchable(&source, home))
                .then_some(mount)
            })
            .collect();
        LogLinkPlace {
            checkout: checkout.filter(|checkout| !checkout.is_empty()).map(str::to_owned),
            checkout_known,
            mounts,
        }
    }

    /// Nothing to look in: no link is offered.
    pub fn is_empty(&self) -> bool {
        self.checkout.is_none() && self.mounts.is_empty()
    }
}

/// Whether a folder may be looked in at all: never `/`, a folder right under
/// it, a volume, the home folder or above.
pub fn watchable(folder: &str, home: &str) -> bool {
    let components = path_components(folder);
    if components.len() <= 2 || folder == home || home.starts_with(&format!("{folder}/")) {
        return false;
    }
    !(components.len() == 3 && components[1] == "Volumes")
}

/// NSString's `pathComponents`: `/` first for an absolute path, then each
/// name, and `/` last for a trailing slash.
fn path_components(path: &str) -> Vec<&str> {
    let mut out = Vec::new();
    if path.starts_with('/') {
        out.push("/");
    }
    out.extend(path.split('/').filter(|part| !part.is_empty()));
    if path.len() > 1 && path.ends_with('/') {
        out.push("/");
    }
    out
}

/// A line's match: where it is in the line, and its `path:line`.
struct Match {
    start: usize,
    end: usize,
    token: String,
}

/// Python's traceback — `File "/app/x.py", line 42` — and
/// `path:line(:column)`, a name with an extension, not inside a word or a
/// URL's authority (`https://acme.test:8443`).
fn matches(line: &str) -> Vec<Match> {
    static PYTHON: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"File "([^"\n]+)", line (\d+)"#).expect("a pattern"));
    static PATH: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"((?:~|\.{1,2})?/?(?:[\w@+.-]+/)*[\w@+-][\w@+.-]*\.[A-Za-z][A-Za-z0-9]{0,9}):(\d+)(?::\d+)?")
            .expect("a pattern")
    });
    static BEFORE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"[\w/.~@:-]\z").expect("a pattern"));
    let mut found = Vec::new();
    for found_match in PYTHON.captures_iter(line) {
        let whole = found_match.get(0).expect("the match");
        found.push(Match {
            start: whole.start(),
            end: whole.end(),
            token: format!("{}:{}", &found_match[1], &found_match[2]),
        });
    }
    // The path's pattern starts nowhere right after a word's character, a
    // slash, a dot, a tilde, an @, a colon or a dash: tried again one
    // character on when it does, as a lookbehind would.
    let mut at = 0;
    while at <= line.len() {
        let Some(captures) = PATH.captures_at(line, at) else { break };
        let whole = captures.get(0).expect("the match");
        if BEFORE.is_match(&line[..whole.start()]) {
            at = whole.start() + line[whole.start()..].chars().next().map_or(1, char::len_utf8);
            continue;
        }
        found.push(Match {
            start: whole.start(),
            end: whole.end(),
            token: format!("{}:{}", &captures[1], &captures[2]),
        });
        at = whole.end().max(whole.start() + 1);
    }
    found.sort_by_key(|found| found.start);
    found
}

/// The `path:line` texts a line names, in order, each once, `PER_LINE` at
/// most.
pub fn tokens(line: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for found in matches(line) {
        if !out.contains(&found.token) {
            out.push(found.token);
        }
    }
    out.truncate(PER_LINE);
    out
}

/// The token under a byte offset of `line`: the one whose match covers it,
/// its end included.
pub fn token_at(offset: usize, line: &str) -> Option<String> {
    matches(line)
        .into_iter()
        .find(|found| offset >= found.start && offset <= found.end)
        .map(|found| found.token)
}

/// NSString's `appendingPathComponent`: one slash between, runs of slashes
/// made one, none at the end.
fn appending(base: &str, component: &str) -> String {
    let joined = if base.is_empty() { component.to_owned() } else { format!("{base}/{component}") };
    let mut out = String::with_capacity(joined.len());
    for c in joined.chars() {
        if c == '/' && out.ends_with('/') {
            continue;
        }
        out.push(c);
    }
    if out.len() > 1 && out.ends_with('/') {
        out.pop();
    }
    out
}

/// A container's absolute path on this computer: through the mount whose
/// destination is its longest prefix (the first of the longest).
pub fn mapped(path: &str, mounts: &[Mount]) -> Option<String> {
    if !path.starts_with('/') {
        return None;
    }
    let mut best: Option<(&Mount, usize)> = None;
    for mount in mounts {
        let prefix = if mount.destination == "/" {
            "/".to_owned()
        } else {
            format!("{}/", mount.destination)
        };
        if path != mount.destination && !path.starts_with(&prefix) {
            continue;
        }
        let length = mount.destination.graphemes(true).count();
        if best.is_none_or(|(_, longest)| length > longest) {
            best = Some((mount, length));
        }
    }
    let (best, _) = best?;
    let rest = &path[if best.destination == "/" { 1 } else { best.destination.len() }..];
    let trimmed = rest.strip_prefix('/').unwrap_or(rest);
    Some(if trimmed.is_empty() { best.source.clone() } else { appending(&best.source, trimmed) })
}

/// Where `path` may be, in order, before any walk: mapped through the
/// mounts; itself when absolute; under the checkout; then its tails —
/// `/app/src/a.ts` as `src/a.ts` and `a.ts` at the checkout's top.
pub fn candidates(path: &str, place: &LogLinkPlace) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(mapped) = mapped(path, &place.mounts) {
        out.push(mapped);
    }
    if path.starts_with('/') {
        out.push(path.to_owned());
    }
    if let Some(checkout) = &place.checkout {
        let parts: Vec<&str> = path
            .split('/')
            .filter(|part| !part.is_empty() && !matches!(*part, "." | ".." | "~"))
            .collect();
        for start in 0..parts.len() {
            out.push(appending(checkout, &parts[start..].join("/")));
        }
    }
    let mut seen: Vec<String> = Vec::new();
    for candidate in out {
        let candidate = normalized(&candidate);
        if !seen.contains(&candidate) {
            seen.push(candidate);
        }
    }
    seen
}

/// Whether `file` is somewhere a link may open: inside the checkout or a
/// mount's folder — never `..` out of them, never the whole disk.
pub fn allowed(file: &str, place: &LogLinkPlace) -> bool {
    let path = normalized(file);
    place.checkout.iter().chain(place.mounts.iter().map(|mount| &mount.source)).any(|root| {
        let root = normalized(root);
        root != "/" && (path == root || path.starts_with(&format!("{root}/")))
    })
}

/// `.` and `..` taken out, and nothing else: no `/private` dropped, no link
/// followed.
pub fn normalized(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/').filter(|part| !part.is_empty()) {
        match part {
            "." => {}
            ".." => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    format!("{}{}", if path.starts_with('/') { "/" } else { "" }, parts.join("/"))
}

/// How many of `parts`' last components `path` ends with.
pub fn matching_tail(path: &str, parts: &[&str]) -> usize {
    let components: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    let mut count = 0;
    while count < parts.len()
        && count < components.len()
        && components[components.len() - 1 - count] == parts[parts.len() - 1 - count]
    {
        count += 1;
    }
    count
}

/// `path:12`, `path:12:5` and `path(12,5)` → the path and the line (`None`
/// when it is no number this side of 2^63).
pub fn split(text: &str) -> Option<(String, Option<i64>)> {
    static COLON: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^(.+?):(\d+)(?::\d+)?$").expect("a pattern"));
    static PARENS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^(.+?)\((\d+)(?:,\s*\d+)?\)$").expect("a pattern"));
    let found = COLON.captures(text).or_else(|| PARENS.captures(text))?;
    Some((found[1].to_owned(), found[2].parse().ok()))
}

/// A file a link opens, and the line to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileLink {
    /// Its real path, every link resolved.
    pub path: String,
    pub line: Option<i64>,
}

/// `token` as a file to open, or `None`: the candidates, then the walk. Only
/// a regular file whose real path is inside a root's real path — a link out
/// of the checkout is never followed out. Reads the disk: never on the
/// interface's thread. `home` is the person's home folder, for `~`.
pub fn resolve(token: &str, given: &LogLinkPlace, home: &str) -> Option<FileLink> {
    let (path, line) = split(token)?;
    let mut place = given.clone();
    place.checkout = usable_checkout(given, home);
    if place.is_empty() {
        return None;
    }
    let roots: Vec<String> = place
        .checkout
        .iter()
        .chain(place.mounts.iter().map(|mount| &mount.source))
        .filter_map(|root| real_path(root))
        .collect();
    let expanded = expanding_tilde(&path, home);
    for candidate in candidates(&expanded, &place) {
        if allowed(&candidate, &place)
            && let Some(real) = openable(&candidate, &roots)
        {
            return Some(FileLink { path: real, line });
        }
    }
    let found = search(&expanded, place.checkout.as_deref()?, SEARCH_LIMIT, SEARCH_DEPTH)?;
    Some(FileLink { path: openable(&found, &roots)?, line })
}

/// `~` and `~/…` under `home`; anything else as it is.
fn expanding_tilde(path: &str, home: &str) -> String {
    if path == "~" {
        home.to_owned()
    } else if let Some(rest) = path.strip_prefix("~/") {
        appending(home, rest)
    } else {
        path.to_owned()
    }
}

/// The checkout to look in: a known one as it is; a container's label never
/// `/`, a folder right under it, a volume, `~` or above, and only inside a
/// git checkout — its `.git` found walking up, never at the home folder (a
/// dotfiles repository there is no checkout of this log's) nor right under
/// `/`. Reads the disk.
pub fn usable_checkout(place: &LogLinkPlace, home: &str) -> Option<String> {
    let checkout = place.checkout.as_ref()?;
    let real = real_path(checkout)?;
    let real_home = real_path(home).unwrap_or_else(|| home.to_owned());
    if !watchable(&real, &real_home) {
        return None;
    }
    if place.checkout_known {
        return Some(checkout.clone());
    }
    let mut folder = real;
    // Bounded, and stopped before `/`: never a walk up that can't end.
    for _ in 0..64 {
        if path_components(&folder).len() <= 2
            || folder == real_home
            || real_home.starts_with(&format!("{folder}/"))
        {
            return None;
        }
        if fs::symlink_metadata(Path::new(&folder).join(".git")).is_ok() {
            return Some(checkout.clone());
        }
        folder = match folder.rfind('/') {
            Some(0) => "/".to_owned(),
            Some(slash) => folder[..slash].to_owned(),
            None => return None,
        };
    }
    None
}

/// `path`'s real path when it is a regular file inside one of `roots` (real
/// paths too).
fn openable(path: &str, roots: &[String]) -> Option<String> {
    let real = real_path(path)?;
    let inside = roots
        .iter()
        .any(|root| root != "/" && (real == *root || real.starts_with(&format!("{root}/"))));
    (inside && fs::metadata(&real).is_ok_and(|meta| meta.is_file())).then_some(real)
}

/// `realpath(3)`: `None` when it doesn't exist.
pub fn real_path(path: &str) -> Option<String> {
    fs::canonicalize(path).ok().and_then(|real| real.to_str().map(str::to_owned))
}

/// The file under `checkout` whose path ends with the most of `path`'s
/// components — its name at least — walking down only, hidden names and
/// `SKIPPED` left out, bounded by `limit` entries and `depth`; ties to the
/// shorter path, then the first found (names in order).
pub fn search(path: &str, checkout: &str, limit: usize, depth: usize) -> Option<String> {
    let parts: Vec<&str> =
        path.split('/').filter(|part| !part.is_empty() && *part != "." && *part != "..").collect();
    let name = *parts.last()?;
    let root = normalized(checkout);
    let mut seen = 0;
    let mut best: Option<(usize, String)> = None;
    // Depth first, each folder's names in order (popped from the end):
    // path, a folder, a regular file, its level under the checkout.
    let list = |folder: &str, level: usize| -> Vec<(String, bool, bool, usize)> {
        let Ok(entries) = fs::read_dir(folder) else { return Vec::new() };
        let mut out: Vec<(String, bool, bool, usize)> = entries
            .filter_map(Result::ok)
            .filter_map(|entry| {
                let file_name = entry.file_name().into_string().ok()?;
                if file_name.starts_with('.') {
                    return None;
                }
                let kind = entry.file_type().ok()?;
                Some((format!("{folder}/{file_name}"), kind.is_dir(), kind.is_file(), level + 1))
            })
            .collect();
        out.sort_by(|a, b| b.0.cmp(&a.0));
        out
    };
    let mut pending = vec![list(&root, 0)];
    while let Some(entries) = pending.last_mut() {
        let Some((entry, is_dir, is_file, level)) = entries.pop() else {
            pending.pop();
            continue;
        };
        seen += 1;
        if seen > limit {
            break;
        }
        let entry_name = entry.rsplit('/').next().unwrap_or("");
        if is_dir {
            let package = entry_name
                .rsplit_once('.')
                .is_some_and(|(_, extension)| PACKAGES.contains(&extension));
            if !SKIPPED.contains(&entry_name) && level < depth && !package {
                pending.push(list(&entry, level));
            }
            continue;
        }
        if entry_name != name || !is_file {
            continue;
        }
        let score = matching_tail(&entry, &parts);
        if let Some((best_score, best_path)) = &best
            && (score < *best_score || (score == *best_score && entry.len() >= best_path.len()))
        {
            continue;
        }
        best = Some((score, entry));
    }
    best.map(|(_, path)| path)
}
