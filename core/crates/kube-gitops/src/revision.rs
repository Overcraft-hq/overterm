//! Revisions as Argo CD and Flux write them, read for what is shown and for the
//! commit they name.
//!
//! | Written | Shown | Commit |
//! |---|---|---|
//! | `main@sha1:<40>`, `refs/heads/main@sha1:<40>`, `main/<40>` | `main@a77b0d1` | the 40 |
//! | `sha1:<40>`, `<40>` | `a77b0d1` | the 40 |
//! | `latest@sha256:<64>`, `sha256:<64>` | `sha256:1f2e3d4` | none |
//! | a chart's `1.2.3+<12>` | `1.2.3` | the 12, which may begin several |
//! | `1.2.3` | `1.2.3` | none |
//!
//! A commit is what the cluster says is one. Before git sees it, it goes through
//! [`crate::git::Commit`].

use crate::object::{Object, Role};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Revision {
    /// As it is shown: seven digits of a commit.
    pub shown: String,
    pub commit: Option<String>,
    /// Whether `commit` is only how it begins.
    pub is_prefix: bool,
    /// The branch or tag it came from.
    pub reference: Option<String>,
    /// `sha256:…`, which names what was fetched and no commit.
    pub digest: Option<String>,
}

impl Revision {
    pub fn of(text: &str) -> Self {
        let text = text.trim();
        let as_it_is = || Self { shown: text.into(), ..Self::default() };
        if let Some((reference, digest)) = text.rsplit_once('@')
            && let Some(found) = of_digest(digest)
        {
            return found.from(reference);
        }
        if let Some(found) = of_digest(text) {
            return found;
        }
        // As Flux wrote it before it wrote `main@sha1:…`.
        if let Some((reference, commit)) = text.rsplit_once('/')
            && is_hex(commit, 40)
        {
            return of_commit(commit).from(reference);
        }
        // A number may be a commit's first digits or a build's: 20241105.
        let is_number = text.bytes().all(|byte| byte.is_ascii_digit());
        if (7..=40).contains(&text.len()) && is_hex(text, text.len()) && !is_number {
            let whole = of_commit(text);
            return Self { commit: whole.commit.filter(|_| text.len() == 40), ..whole };
        }
        match text.split_once('+') {
            Some((version, build)) if is_hex(build, 12) => Self {
                shown: version.into(),
                commit: Some(build.to_ascii_lowercase()),
                is_prefix: true,
                ..Self::default()
            },
            Some((version, _)) => Self { shown: version.into(), ..Self::default() },
            None => as_it_is(),
        }
    }

    fn from(self, reference: &str) -> Self {
        let reference = ["refs/heads/", "refs/tags/"]
            .into_iter()
            .find_map(|before| reference.strip_prefix(before))
            .unwrap_or(reference);
        if reference.is_empty() {
            return self;
        }
        let shown = match self.commit {
            Some(_) => format!("{reference}@{}", self.shown),
            None => self.shown,
        };
        Self { shown, reference: Some(reference.into()), ..self }
    }
}

/// How a revision is shown.
pub fn shown(text: &str) -> String {
    Revision::of(text).shown
}

fn of_digest(text: &str) -> Option<Revision> {
    if let Some(commit) = text.strip_prefix("sha1:").filter(|digits| is_hex(digits, 40)) {
        return Some(of_commit(commit));
    }
    let digits = text.strip_prefix("sha256:").filter(|digits| is_hex(digits, 64))?;
    Some(Revision {
        shown: format!("sha256:{}", digits[..SHORT].to_ascii_lowercase()),
        digest: Some(text.to_ascii_lowercase()),
        ..Revision::default()
    })
}

fn of_commit(digits: &str) -> Revision {
    let digits = digits.to_ascii_lowercase();
    Revision { shown: digits[..SHORT].into(), commit: Some(digits), ..Revision::default() }
}

const SHORT: usize = 7;

fn is_hex(text: &str, long: usize) -> bool {
    text.len() == long && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// Several, as an Application with several sources has them.
pub(crate) fn all_shown(revisions: &[String]) -> String {
    let shown: Vec<String> =
        revisions.iter().map(|revision| shown(revision)).filter(|text| !text.is_empty()).collect();
    shown.join(" · ")
}

impl Object {
    /// What it deploys now, as a list shows it: `5d0c1e2 → 77e1a02` where git has
    /// another. Empty where nothing is known.
    pub fn revision(&self) -> String {
        let of = |revision: Option<&String>| revision.map(|text| shown(text)).unwrap_or_default();
        let revisions = &self.revisions;
        match self.key.role {
            Role::Application => {
                let (live, wanted) = (all_shown(&revisions.applied), all_shown(&revisions.wanted));
                let is_behind = self.application().and_then(|app| app.sync.as_deref());
                match is_behind == Some("OutOfSync") && !wanted.is_empty() && wanted != live {
                    true if live.is_empty() => format!("→ {wanted}"),
                    true => format!("{live} → {wanted}"),
                    false if live.is_empty() => wanted,
                    false => live,
                }
            }
            Role::ApplicationSet => String::new(),
            Role::Kustomization => of(revisions.applied.first()),
            Role::HelmRelease => {
                let release = revisions.release.as_ref();
                let deployed = release.and_then(|release| release.chart_version.clone());
                deployed.unwrap_or_else(|| of(revisions.attempted.as_ref()))
            }
            _ => {
                let artifact = self.flux().and_then(|flux| flux.artifact.as_ref());
                of(artifact.and_then(|artifact| artifact.revision.as_ref()))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const COMMIT: &str = "a77b0d1e2f3a4b5c6d7e8f9a0b1c2d3e4f5a6b7c";

    #[test]
    fn revisions_are_shown_short_and_name_a_commit() {
        let digest = "1f2e3d4c".repeat(8);
        for (written, shown, commit) in [
            (format!("main@sha1:{COMMIT}"), "main@a77b0d1", Some(COMMIT)),
            (format!("refs/heads/main@sha1:{COMMIT}"), "main@a77b0d1", Some(COMMIT)),
            (format!("refs/tags/v1.2.3@sha1:{COMMIT}"), "v1.2.3@a77b0d1", Some(COMMIT)),
            (format!("fix/orders@sha1:{COMMIT}"), "fix/orders@a77b0d1", Some(COMMIT)),
            (format!("main/{COMMIT}"), "main@a77b0d1", Some(COMMIT)),
            (format!("fix/orders/{COMMIT}"), "fix/orders@a77b0d1", Some(COMMIT)),
            (format!("sha1:{COMMIT}"), "a77b0d1", Some(COMMIT)),
            (format!("@sha1:{COMMIT}"), "a77b0d1", Some(COMMIT)),
            (format!("latest@sha256:{digest}"), "sha256:1f2e3d4", None),
            (format!("sha256:{digest}"), "sha256:1f2e3d4", None),
            ("1.2.3".into(), "1.2.3", None),
            (format!(" {COMMIT} "), "a77b0d1", Some(COMMIT)),
            (COMMIT.to_uppercase(), "a77b0d1", Some(COMMIT)),
            ("a77b0d1".into(), "a77b0d1", None),
            ("a77b0d1e".into(), "a77b0d1", None),
            ("20241105".into(), "20241105", None),
            ("a77b0d".into(), "a77b0d", None),
            ("1.2.3+build.7".into(), "1.2.3", None),
            ("main@sha1:short".into(), "main@sha1:short", None),
            ("me@acme".into(), "me@acme", None),
            ("".into(), "", None),
            ("żółwżółwżółw".into(), "żółwżółwżółw", None),
        ] {
            let read = Revision::of(&written);
            assert_eq!((&*read.shown, read.commit.as_deref()), (shown, commit), "{written}");
            assert!(!read.is_prefix);
        }
        let of = |text: &str| Revision::of(text);
        assert_eq!(
            of(&format!("refs/heads/main@sha1:{COMMIT}")).reference.as_deref(),
            Some("main")
        );
        let latest = of(&format!("latest@sha256:{digest}"));
        assert_eq!(latest.digest, Some(format!("sha256:{digest}")));
        assert_eq!(latest.reference.as_deref(), Some("latest"));
    }

    #[test]
    fn a_charts_build_is_how_a_commit_begins() {
        let built = Revision::of("1.2.3+A77B0D1E2F3A");
        assert_eq!((&*built.shown, built.commit.as_deref()), ("1.2.3", Some("a77b0d1e2f3a")));
        assert!(built.is_prefix);
    }
}
