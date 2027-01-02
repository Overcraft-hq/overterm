//! What is bound to a checkout as lines: its workloads, their pods, and what couldn't be read
//! of either. Made of the lists that are followed, and of nothing else.

use overterm_kube_gitops::binding::Binding;
use overterm_kube_gitops::checkout::bound::Seen;
use overterm_kube_gitops::health::Kind;
use overterm_kube_rows::follow::Follow;
use overterm_kube_rows::health::Tone;
use overterm_kube_rows::overview::{Overview, Part, Warning};
use overterm_kube_rows::rows::Listed;

/// So many pods are shown; the page has them all.
pub const PODS: usize = 50;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// `Deployment`, `Pod`.
    pub kind: String,
    pub name: String,
    /// `2/2`, what is wrong in a word, and the image's tag.
    pub said: String,
    pub tone: Option<Tone>,
    /// A workload's, as they are written.
    pub images: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lines {
    pub workloads: Vec<Line>,
    pub pods: Vec<Line>,
    /// So many more are on the page.
    pub more: usize,
    /// A list that couldn't be read, or isn't followed: why. The others show.
    pub problems: Vec<String>,
    /// The first lists are still to come.
    pub is_reading: bool,
    /// What warned in the namespace in the last hour, the newest first.
    pub warnings: Vec<Warning>,
    /// Why nobody knows of any.
    pub unwarned: Option<String>,
    /// The bound workloads that aren't there.
    pub missing: Vec<String>,
}

fn cell<'a>(row: Listed<'a>, title: &str) -> Option<&'a str> {
    let at = row.list().columns().find(title)?;
    Some(row.row().cell(at).text).filter(|it| !it.is_empty())
}

/// `web:v1.4`, and `v1.4` of that; of one that is told by what is in it, nothing.
fn tag(image: &str) -> Option<&str> {
    let (image, _) = image.split_once('@').unwrap_or((image, ""));
    let (_, tag) = image.rsplit('/').next()?.split_once(':')?;
    Some(tag)
}

fn workload(kind: &Kind, row: Listed) -> Line {
    let counted = match kind {
        Kind::DaemonSet => cell(row, "Ready").zip(cell(row, "Desired")),
        _ => cell(row, "Ready").and_then(|it| it.split_once('/')),
    };
    let is_whole = counted.is_some_and(|(ready, all)| ready == all);
    let tone = row.tone().or_else(|| {
        let (_, all) = counted?;
        Some(match () {
            () if all == "0" => Tone::Done,
            () if is_whole => Tone::Good,
            () => Tone::Waiting,
        })
    });
    let status = row.status();
    let word = Some(status.trim()).filter(|it| !it.is_empty() && *it != "Available");
    let images = cell(row, "Images").unwrap_or_default();
    let parts = [
        // "Unavailable 1/2" says it already.
        counted
            .map(|(ready, all)| format!("{ready}/{all}"))
            .filter(|it| !word.is_some_and(|word| word.ends_with(it.as_str()))),
        word.map(ToOwned::to_owned),
        images.split(',').next().and_then(tag).map(ToOwned::to_owned),
    ];
    Line {
        kind: kind.name().to_owned(),
        name: row.id().name.to_owned(),
        said: parts.into_iter().flatten().collect::<Vec<_>>().join(" · "),
        tone,
        images: images.split(',').map(|it| it.trim().to_owned()).collect(),
    }
}

fn pod(row: Listed) -> Line {
    let of = row.pod();
    let ready = of.and_then(|it| it.ready).map(|(ready, all)| format!("{ready}/{all}"));
    let restarts = of.and_then(|it| it.restarts).filter(|it| *it > 0);
    let restarts = restarts.map(|it| format!("{it} restart{}", if it == 1 { "" } else { "s" }));
    let status = Some(row.status().into_owned()).filter(|it| !it.is_empty() && it != "Running");
    let parts = [ready, status, restarts];
    Line {
        kind: "Pod".into(),
        name: row.id().name.to_owned(),
        said: parts.into_iter().flatten().collect::<Vec<_>>().join(" · "),
        tone: row.tone(),
        images: Vec::new(),
    }
}

/// Why a list has nothing to show, or isn't followed.
fn problem(what: &str, follow: &Follow) -> Option<String> {
    let list = follow.list();
    let refused = list.refused().next().map(|it| &it.1.message);
    let why = refused.or(follow.stopped().map(|it| &it.message))?;
    Some(format!("{what} can't be listed: {why}"))
}

impl Lines {
    pub fn workloads(&mut self, kind: &Kind, follow: &Follow, of: &Binding) {
        self.problems.extend(problem(&kind.plural(), follow));
        let Some(rows) = follow.list().rows() else {
            self.is_reading |=
                follow.list().refused().next().is_none() && follow.stopped().is_none();
            return;
        };
        let its = rows.iter().filter(|it| of.has(kind, it.id().name));
        self.workloads.extend(its.map(|it| workload(kind, it)));
        self.workloads.sort_by(|a, b| {
            let of = |it: &Line| (it.tone != Some(Tone::Failed), it.name.clone());
            of(a).cmp(&of(b))
        });
        let short = overterm_kube_gitops::binding::workload(kind, "x");
        let short = short.as_deref().and_then(|it| it.strip_suffix('x')).unwrap_or_default();
        let named = of.workloads.iter().filter_map(|it| Some((it, it.strip_prefix(short)?)));
        let gone = named.filter(|(_, name)| !rows.iter().any(|it| it.id().name == *name));
        self.missing.extend(gone.map(|it| it.0.clone()));
    }

    /// Those that fail first.
    pub fn pods(&mut self, follow: &Follow, of: &Binding) {
        self.problems.extend(problem("Pods", follow));
        let Some(rows) = follow.list().rows() else { return };
        let its = rows.iter().filter(|it| of.may_have_pod(it.id().name));
        let mut all: Vec<Line> = its.map(pod).collect();
        all.sort_by(|a, b| {
            let of = |it: &Line| (it.tone != Some(Tone::Failed), it.name.clone());
            of(a).cmp(&of(b))
        });
        self.more = all.len().saturating_sub(PODS);
        all.truncate(PODS);
        self.pods = all;
    }
}

impl Lines {
    pub fn warnings(&mut self, follow: &Follow, now: i64) {
        self.unwarned = problem("Warnings", follow);
        let Some(rows) = follow.list().rows() else {
            let reads = || "Reading…".to_owned();
            self.unwarned.get_or_insert_with(reads);
            return;
        };
        self.warnings = Overview::of([(Part::Warnings, rows)], now).warnings;
    }
}

/// The bound ones with their marks, for who asks who deploys them.
pub fn seen(kind: &Kind, follow: &Follow, of: &Binding) -> Vec<Seen> {
    let Some(rows) = follow.list().rows() else { return Vec::new() };
    let its = rows.iter().filter(|it| of.has(kind, it.id().name));
    its.filter_map(|it| Seen::of_row(kind, it.row(), rows.columns())).collect()
}

#[cfg(test)]
mod tests {
    use super::tag;

    #[test]
    fn an_images_tag_is_after_its_name() {
        assert_eq!(tag("git.acme.example:5000/shop/web:v1.4"), Some("v1.4"));
        assert_eq!(tag("git.acme.example:5000/shop/web"), None);
        assert_eq!(tag("shop/web:v2@sha256:0a1b"), Some("v2"));
        assert_eq!(tag("shop/web@sha256:0a1b"), None);
    }
}
