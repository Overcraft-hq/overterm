//! What is said of a download and of a newer bundle (Swift's
//! `UpdateChecker.refusal`, `downloadedText`, `installedWords`).

use crate::version::is_newer;

/// What a downloaded file's SHA-256 said against the release's (SET-G3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DownloadCheck {
    /// The same: opened.
    Matched,
    /// The release publishes none: opened, said unchecked.
    Unpublished,
    /// Another: removed, never opened.
    Mismatched { found: String },
    /// The file couldn't be read: removed, never opened.
    Unreadable,
}

/// Why a check refuses the download; none when it may be opened.
pub fn refusal(check: &DownloadCheck, name: &str) -> Option<String> {
    match check {
        DownloadCheck::Matched | DownloadCheck::Unpublished => None,
        DownloadCheck::Mismatched { .. } => Some(format!(
            "{name}'s SHA-256 isn't the one the release publishes, so it was removed, not opened. Try again, or download it from the release page."
        )),
        DownloadCheck::Unreadable => Some(format!(
            "{name} couldn't be read to check its SHA-256, so it was removed, not opened."
        )),
    }
}

/// What About says of a DMG opened: checked or not, then what to do.
pub fn downloaded_text(name: &str, check: Option<&DownloadCheck>) -> String {
    let checked = match check {
        Some(DownloadCheck::Matched) => Some("its SHA-256 matches the release's"),
        Some(DownloadCheck::Unpublished) => {
            Some("the release publishes no SHA-256, so it wasn't checked")
        }
        _ => None,
    };
    let what = checked.map(|it| format!(" ({it})")).unwrap_or_default();
    format!("Opened {name}{what} — quit Overterm, then drag the new one to Applications.")
}

/// What a bundle says it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Build {
    pub version: String,
    /// The commit count.
    pub number: String,
    pub commit: String,
}

/// The newer app put in the running one's place, in the chip's words
/// ("2.0.3", "A new build of 2.0.2"): a later version, or another, later
/// build of the same one. An older one is nobody's update.
pub fn installed_words(running: &Build, disk: &Build) -> Option<String> {
    if is_newer(&disk.version, &running.version) {
        return Some(disk.version.clone());
    }
    if disk.version != running.version || disk.commit == running.commit {
        return None;
    }
    let new: i64 = disk.number.parse().ok()?;
    let old: i64 = running.number.parse().ok()?;
    (new >= old).then(|| format!("A new build of {}", disk.version))
}
