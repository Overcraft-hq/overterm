//! The app's Scout scans, by image ID: one at a time per image, several
//! images at once. Each only when the person asks — Scout sends the image's
//! packages to Docker's service, signed in as them — and kept in memory for
//! the app's run: every window shows the same, and a rebuilt image (another
//! ID) starts unscanned. What runs a scan is the app's; this is the book of
//! them. Swift's `DockerScoutScans` but its tasks.

use std::collections::BTreeMap;

use jiff::Timestamp;

use crate::models::ImageSummary;
use crate::scout::{Failure, Report};

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Scanning { since: Timestamp, progress: Option<String> },
    Done { report: Report, at: Timestamp },
    Failed { failure: Failure, at: Timestamp },
}

impl State {
    pub fn report(&self) -> Option<&Report> {
        match self {
            State::Done { report, .. } => Some(report),
            _ => None,
        }
    }

    pub fn is_scanning(&self) -> bool {
        matches!(self, State::Scanning { .. })
    }

    /// When it started, or ended.
    pub fn at(&self) -> Timestamp {
        match self {
            State::Scanning { since, .. } => *since,
            State::Done { at, .. } | State::Failed { at, .. } => *at,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Scan {
    pub image_id: String,
    /// The name it was scanned by.
    pub image: String,
    pub state: State,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scans {
    scans: BTreeMap<String, Scan>,
}

impl Scans {
    pub fn of(&self, image_id: &str) -> Option<&Scan> {
        self.scans.get(image_id)
    }

    pub fn is_scanning(&self, image_id: &str) -> bool {
        self.of(image_id).is_some_and(|it| it.state.is_scanning())
    }

    /// The scan of what an agent names: the image a tag means now (any of
    /// its tags), an image's ID (short, with or without `sha256:`), or —
    /// when no image holds the name any more — the latest scan by it. A tag
    /// that moved means the new image, scanned or not.
    pub fn matching(&self, wanted: &str, images: &[ImageSummary]) -> Option<&Scan> {
        let wanted = wanted.trim_matches([' ', '\t']);
        if wanted.is_empty() {
            return None;
        }
        // A name without a tag is `:latest`, as Docker reads it (a
        // registry's port is not a tag).
        let tagged = wanted.rsplit('/').next().is_some_and(|it| it.contains(':'));
        let names: Vec<String> = if tagged {
            vec![wanted.to_owned()]
        } else {
            vec![wanted.to_owned(), format!("{wanted}:latest")]
        };
        if let Some(image) =
            images.iter().find(|it| it.tags().iter().any(|tag| names.contains(tag)))
        {
            return self.scans.get(&image.id);
        }
        let bare = wanted.strip_prefix("sha256:").unwrap_or(wanted);
        if bare.chars().count() >= 12
            && bare.chars().all(|it| it.is_ascii_hexdigit())
            && let Some(scan) = self
                .scans
                .values()
                .find(|it| it.image_id.replace("sha256:", "").starts_with(&bare.to_lowercase()))
        {
            return Some(scan);
        }
        self.scans.values().filter(|it| names.contains(&it.image)).max_by_key(|it| it.state.at())
    }

    /// A scan begins, unless one of it runs: whether it began.
    pub fn begin(&mut self, image_id: &str, name: &str, now: Timestamp) -> bool {
        if self.is_scanning(image_id) {
            return false;
        }
        let state = State::Scanning { since: now, progress: None };
        self.put(image_id, name, state);
        true
    }

    /// It couldn't run at all: why.
    pub fn refuse(&mut self, image_id: &str, name: &str, failure: Failure, now: Timestamp) {
        self.put(image_id, name, State::Failed { failure, at: now });
    }

    fn put(&mut self, image_id: &str, name: &str, state: State) {
        let scan = Scan { image_id: image_id.to_owned(), image: name.to_owned(), state };
        self.scans.insert(image_id.to_owned(), scan);
    }

    /// Its end: None (cancelled) forgets it.
    pub fn finish(
        &mut self,
        image_id: &str,
        name: &str,
        outcome: Option<Result<Report, Failure>>,
        now: Timestamp,
    ) {
        match outcome {
            None => {
                self.scans.remove(image_id);
            }
            Some(Ok(report)) => self.put(image_id, name, State::Done { report, at: now }),
            Some(Err(failure)) => self.put(image_id, name, State::Failed { failure, at: now }),
        }
    }

    /// Scout's latest line, while it scans: whether it changed anything.
    pub fn update(&mut self, image_id: &str, line: &str) -> bool {
        let Some(scan) = self.scans.get_mut(image_id) else { return false };
        let State::Scanning { progress, .. } = &mut scan.state else { return false };
        if progress.as_deref() == Some(line) {
            return false;
        }
        *progress = Some(line.to_owned());
        true
    }

    /// Forgotten: Cancel.
    pub fn forget(&mut self, image_id: &str) {
        self.scans.remove(image_id);
    }

    /// At quit: none scanning is kept.
    pub fn forget_running(&mut self) {
        self.scans.retain(|_, it| !it.state.is_scanning());
    }
}
