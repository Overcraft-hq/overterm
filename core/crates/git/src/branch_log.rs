//! A branch's commits since it left its base (Swift's `BranchLog`): what the
//! Commits list shows. The fields are NUL-separated, each commit led by an
//! empty field, and no path is empty, so a commit's files end where the next
//! commit starts — even at a path that looks like a hash.

use std::collections::{BTreeMap, HashSet};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchCommit {
    pub sha: String,
    pub short: String,
    /// git's relative date ("2 hours ago").
    pub date: String,
    pub subject: String,
    /// The message after the subject; empty when there is none.
    pub body: String,
    /// The paths it touched (a rename's new path). None for a merge.
    pub files: Vec<String>,
}

/// The branch's commits after `merge_base`, newest first, at most `limit`.
pub fn arguments(merge_base: &str, limit: usize) -> Vec<String> {
    vec![
        "log".to_owned(),
        "-z".to_owned(),
        "--name-only".to_owned(),
        "--no-show-signature".to_owned(),
        format!("--max-count={limit}"),
        "--format=%x00%H%x00%h%x00%ar%x00%s%x00%b".to_owned(),
        format!("{merge_base}..HEAD"),
    ]
}

/// What [`arguments`] prints: per commit an empty field, the hash, the short
/// hash, the date, the subject, the body; then the files, the first after a
/// newline.
pub fn parse(output: &str) -> Vec<BranchCommit> {
    let fields: Vec<&str> = output.split('\0').collect();
    let mut commits = Vec::new();
    let mut i = 0;
    while i + 5 < fields.len() {
        if !fields[i].is_empty() {
            i += 1;
            continue;
        }
        let header = &fields[i + 1..=i + 5];
        i += 6;
        let mut files: Vec<String> = Vec::new();
        while i < fields.len() && !fields[i].is_empty() {
            let field = fields[i];
            let path =
                if files.is_empty() { field.strip_prefix('\n').unwrap_or(field) } else { field };
            files.push(path.to_owned());
            i += 1;
        }
        commits.push(BranchCommit {
            sha: header[0].to_owned(),
            short: header[1].to_owned(),
            date: header[2].to_owned(),
            subject: header[3].to_owned(),
            body: header[4].trim().to_owned(),
            files,
        });
    }
    commits
}

/// The commits that touched each path, in `commits`' order (newest first).
pub fn by_file(commits: &[BranchCommit]) -> BTreeMap<String, Vec<BranchCommit>> {
    let mut by_file: BTreeMap<String, Vec<BranchCommit>> = BTreeMap::new();
    for commit in commits {
        let paths: HashSet<&String> = commit.files.iter().collect();
        for path in paths {
            by_file.entry(path.clone()).or_default().push(commit.clone());
        }
    }
    by_file
}
