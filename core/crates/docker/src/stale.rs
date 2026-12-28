//! A service built from the checkout whose running image is older than the
//! code it was built from (DOCK-N2): its image's Created against the commits
//! and uncommitted files under its build context; skipped where the source is
//! mounted in or Watch keeps it in step. Said "probably": a commit may not
//! touch what the image holds. Swift's `ComposeStaleImage`.

/// Commits read back at most: "N or more" past it.
pub const MAX_COMMITS: i64 = 100;

/// `folders` that are `root` or inside it (Swift's `WorktreeLeftovers.within`).
fn within(root: &str, folder: &str) -> bool {
    let root = root.strip_suffix('/').unwrap_or(root);
    folder == root || folder.strip_prefix(root).is_some_and(|it| it.starts_with('/'))
}

/// Whether a service needs no look: Watch syncs or rebuilds it, or a bind
/// mount brings the context's files (or a folder around them) in.
pub fn skipped(context: &str, watched: bool, bind_sources: &[String]) -> bool {
    if watched {
        return true;
    }
    bind_sources.iter().any(|source| {
        let source =
            if source.starts_with("/host_mnt/") { &source["/host_mnt".len()..] } else { source };
        within(context, source) || within(source, context)
    })
}

fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.split(['\n', '\r', '\u{0B}', '\u{0C}', '\u{85}', '\u{2028}', '\u{2029}'])
        .filter(|it| !it.is_empty())
}

/// Swift's `Int(text)`.
fn int(text: &str) -> Option<i64> {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    if digits.is_empty() || !digits.bytes().all(|it| it.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

/// `git log --format=%ct` → each commit's time.
pub fn commit_times(output: &str) -> Vec<i64> {
    lines(output).filter_map(|it| int(it.trim_matches([' ', '\t']))).collect()
}

/// `git status --porcelain` → each path changed, relative to the
/// repository's top (a rename's new name).
pub fn paths(output: &str) -> Vec<String> {
    lines(output)
        .filter_map(|line| {
            let mut characters = line.chars();
            if line.chars().count() <= 3 {
                return None;
            }
            characters.by_ref().take(3).for_each(drop);
            let mut path = characters.as_str();
            if let Some(at) = path.find(" -> ") {
                path = &path[at + 4..];
            }
            if path.len() >= 2 && path.starts_with('"') && path.ends_with('"') {
                path = &path[1..path.len() - 1];
            }
            Some(path.to_owned())
        })
        .collect()
}

/// The changes newer than the image: commits made after it, files changed
/// and not committed whose time is after it.
pub fn changes(commit_times: &[i64], dirty_times: &[i64], created: i64) -> i64 {
    let newer = |times: &[i64]| times.iter().filter(|it| **it > created).count();
    i64::try_from(newer(commit_times) + newer(dirty_times)).unwrap_or(i64::MAX)
}

/// `web's image is probably older than 3 changes here`; None for none.
pub fn said(service: &str, changes: i64) -> Option<String> {
    if changes <= 0 {
        return None;
    }
    let count = if changes >= MAX_COMMITS {
        format!("{MAX_COMMITS} or more changes")
    } else if changes == 1 {
        "1 change".to_owned()
    } else {
        format!("{changes} changes")
    };
    Some(format!("{service}'s image is probably older than {count} here"))
}

/// The commits and the uncommitted files under `context` newer than
/// `created`, as git says them through `git` (its arguments run in a folder;
/// None where it failed). 0 where git can't say: not a repository, no folder.
/// Never more than 500 files' times are read.
pub fn read(
    context: &std::path::Path,
    created: i64,
    git: impl Fn(&std::path::Path, &[&str]) -> Option<String>,
) -> i64 {
    if !context.is_dir() {
        return 0;
    }
    let most = MAX_COMMITS.to_string();
    let Some(log) = git(context, &["log", "--format=%ct", "-n", &most, "HEAD", "--", "."]) else {
        return 0;
    };
    let mut dirty = Vec::new();
    if let (Some(top), Some(status)) = (
        git(context, &["rev-parse", "--show-toplevel"]),
        git(context, &["status", "--porcelain", "--", "."]),
    ) {
        let root = std::path::PathBuf::from(top.trim());
        for path in paths(&status).into_iter().take(500) {
            let modified = std::fs::metadata(root.join(&path)).and_then(|it| it.modified()).ok();
            let seconds = modified
                .and_then(|it| it.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|it| i64::try_from(it.as_secs()).unwrap_or(i64::MAX));
            // A deleted file is a change with no time: counted.
            dirty.push(seconds.unwrap_or(i64::MAX));
        }
    }
    changes(&commit_times(&log), &dirty, created)
}
