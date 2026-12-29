//! `k8s_helm`: Helm's releases by their records' labels. The record is a Secret that holds
//! what the release was installed with, so none is opened for an agent, on no cluster.

use overterm_bridge::{Call, ToolError};
use overterm_kube_detail::helm::reads::{Found, Reads};
use overterm_kube_detail::helm::{Release, Storage};
use overterm_kube_rows::kind::Kind;

use crate::Agents;
use crate::place::{name, number, text};
use crate::text::{finished, plural, stamp};

const USUAL: usize = 100;
const MOST: usize = 500;
/// So many of a release's revisions are told.
const REVISIONS: usize = 20;

impl Agents {
    pub(crate) fn helm(&self, call: &Call) -> Result<String, ToolError> {
        let place = self.place(call)?;
        let wanted = text(call, "release").map(|it| name(it, "a release's")).transpose()?;
        let most = number(call, "limit", USUAL, (1, MOST));
        let client = place.client();
        let reads = client.releases(Reads::new(place.scope.clone()), || {});
        let found = place.runs(call, reads, |it| it.found().cloned())?;
        if found.releases.is_empty() && found.refused.is_none() && !found.notes.is_empty() {
            return Err(ToolError::refused(crate::text::scrubbed(&found.notes.join(" "))));
        }
        let mut lines = vec![
            place.header(Some(&Kind::new("", "v1", "secrets", true))),
            "Listed for this answer, from Helm's records' labels (metadata only).".into(),
        ];
        let Some(wanted) = wanted else {
            lines.extend(listed(found, most));
            return Ok(finished(&lines.join("\n")));
        };
        let its: Vec<_> =
            found.releases.iter().filter(|it| it.latest().release == wanted).collect();
        let release = match &*its {
            [] => {
                lines.push(format!("No release “{wanted}” listed here."));
                lines.extend(found.refused.into_iter().chain(found.notes));
                return Ok(finished(&lines.join("\n")));
            }
            [release] => release,
            several => {
                let names: Vec<_> = several.iter().map(|it| &*it.latest().namespace).collect();
                let why = format!(
                    "“{wanted}” is a release in {}: name its “namespace”.",
                    names.join(", ")
                );
                return Err(ToolError::arguments(why));
            }
        };
        lines.extend(history(release));
        Ok(finished(&lines.join("\n")))
    }
}

fn listed(found: Found, most: usize) -> Vec<String> {
    let Found { mut releases, refused, notes } = found;
    let mut lines: Vec<_> = refused.into_iter().chain(notes).collect();
    releases.sort_by(|a, b| {
        let of = |it: &Release| (it.latest().namespace.clone(), it.latest().release.clone());
        b.is_failing().cmp(&a.is_failing()).then_with(|| of(a).cmp(&of(b)))
    });
    lines.push(match releases.len() {
        0 => "No Helm release listed.".into(),
        count => format!("{}, failing first:", plural(count, "Helm release")),
    });
    for release in releases.iter().take(most) {
        let it = release.latest();
        let mut line = format!(
            "- {} in {}: revision {}, {}",
            it.release, it.namespace, it.revision, it.status
        );
        if let Some(updated) = it.updated {
            line = format!("{line}, updated {}", stamp(updated));
        }
        if it.storage != Storage::Secrets {
            line = format!("{line} (kept in {}s)", it.storage.said());
        }
        lines.push(line);
    }
    if releases.len() > most {
        lines.push(format!("… {} more left out (limit).", releases.len() - most));
    }
    lines
}

fn history(release: &Release) -> Vec<String> {
    let it = release.latest();
    let mut lines = vec![
        format!(
            "Release {} in {}: revision {}, {}.",
            it.release, it.namespace, it.revision, it.status
        ),
        "What it was installed with isn't read: that is in a Secret. The user has it on the \
         Kubernetes page's Helm section, or by helm in a terminal."
            .into(),
        "History, newest first:".into(),
    ];
    for record in release.history.iter().take(REVISIONS) {
        let updated = record.updated.map(|it| format!(", {}", stamp(it))).unwrap_or_default();
        lines.push(format!("- v{} {}{updated}", record.revision, record.status));
    }
    if release.history.len() > REVISIONS {
        lines.push(format!("… {} older revisions.", release.history.len() - REVISIONS));
    }
    lines
}
