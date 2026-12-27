//! One commit, opened (Swift's `CommitShow`, `CommitDetail`): its message
//! and what it changed. Three small reads rather than one clever one — the
//! header in the log's format, the file list and the numbers, the last two
//! read by [`status`](crate::status).

use crate::log::{self, Commit, FORMAT};
use crate::status::{self, ChangedFile};

/// The commit's own fields, in the log's format so one reader does both.
pub fn header_arguments(sha: &str) -> Vec<String> {
    words(&["show", "--no-patch", "--no-show-signature", "-z", "--decorate=full", FORMAT, sha])
}

/// A merge shows nothing by default — there is no one diff. Every read is
/// against the first parent, which is what "what did this merge bring in"
/// means to a person.
pub fn files_arguments(sha: &str) -> Vec<String> {
    words(&[
        "show",
        "--format=",
        "--name-status",
        "-z",
        "-M",
        "-m",
        "--first-parent",
        "--no-show-signature",
        sha,
    ])
}

pub fn numstat_arguments(sha: &str) -> Vec<String> {
    words(&[
        "show",
        "--format=",
        "--numstat",
        "-z",
        "-M",
        "-m",
        "--first-parent",
        "--no-show-signature",
        sha,
    ])
}

/// One file's diff in this commit, as the changes pane's own diffs arrive;
/// a rename's source too.
pub fn diff_arguments(sha: &str, path: &str, original: Option<&str>) -> Vec<String> {
    let mut arguments = words(&[
        "show",
        "--no-color",
        "--format=",
        "-M",
        "-m",
        "--first-parent",
        "--no-show-signature",
        sha,
        "--",
    ]);
    arguments.extend(original.map(str::to_owned));
    arguments.push(path.to_owned());
    arguments
}

fn words(words: &[&str]) -> Vec<String> {
    words.iter().map(|it| (*it).to_owned()).collect()
}

/// One commit, opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitDetail {
    pub commit: Commit,
    pub files: Vec<ChangedFile>,
}

impl CommitDetail {
    /// What the three reads printed, together; none when the header names
    /// no commit.
    pub fn read(header: &str, files: &str, numstat: &str) -> Option<CommitDetail> {
        let commit = log::parse(header).into_iter().next()?;
        let mut files = status::name_status(files);
        let counts = status::numstat(numstat);
        for file in &mut files {
            let (added, removed) = counts.get(&file.path).copied().unwrap_or((None, None));
            file.added = added;
            file.removed = removed;
        }
        Some(CommitDetail { commit, files })
    }

    pub fn added(&self) -> i64 {
        self.files.iter().map(|it| it.added.unwrap_or(0)).sum()
    }

    pub fn removed(&self) -> i64 {
        self.files.iter().map(|it| it.removed.unwrap_or(0)).sum()
    }
}
