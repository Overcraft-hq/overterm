//! What is said over the section, and in its place where nothing is in it.
//!
//! Where only marks tell of Argo CD's apps, what isn't known has to be said:
//! that there are more, whose they are, and what an Application would say that
//! no mark does. That Argo CD runs in another cluster is said only where that is
//! what is seen.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use overterm_kube_rows::time;

use crate::apps::Apps;
use crate::beside::{Marks, Reason};
use crate::health::Kind;
use crate::hover;
use crate::object::{Role, Tool};
use crate::reading::{Reading, listed};
use crate::section::{CHARTS_LABEL, Section};

/// When the objects were read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum When {
    #[default]
    Never,
    /// It goes on.
    Now,
    At(i64),
}

/// What is known when it is said.
#[derive(Clone, Copy, Debug)]
pub struct Above<'a> {
    pub context: &'a str,
    /// The kinds the cluster has.
    pub served: &'a [Role],
    pub objects: When,
    pub apps: &'a Apps,
    pub marks: &'a Marks,
    pub reading: &'a Reading,
    /// When the marks were last read.
    pub marks_read: Option<i64>,
    pub section: &'a Section,
    pub now: i64,
}

impl Reason {
    /// Why no Application here says it, a sentence.
    pub fn said(self, context: &str) -> String {
        match self {
            Self::NotServed => "Argo CD runs in another cluster — not in your kubeconfig.".into(),
            Self::None => "Argo CD's Applications for these aren't in this cluster.".into(),
            Self::Undiscovered => format!(
                "Couldn't tell whether Argo CD runs in {context}: argoproj.io didn't answer \
                 discovery."
            ),
            Self::Refused => {
                format!("Argo CD's Applications can't be read in {context} (forbidden).")
            }
        }
    }
}

/// How an app is that only the label makes which charts have too.
pub(crate) const PROBABLY: &str = "only probably Argo CD's, grouped by app.kubernetes.io/instance \
                                   — a label Helm and kustomize set too.";

/// `1 app`, `12 apps`.
fn counted(count: usize, what: &str) -> String {
    format!("{count} {what}{}", if count == 1 { "" } else { "s" })
}

impl Above<'_> {
    fn count(&self) -> usize {
        self.apps.iter().count()
    }

    /// Whether what there is of Argo CD's carries only a label that charts have
    /// too.
    fn is_probable(&self) -> bool {
        self.count() > 0 && self.apps.is_probable()
    }

    fn is_part(&self) -> bool {
        !self.reading.is_reading() && !self.reading.is_whole()
    }

    fn ago(&self, at: i64) -> String {
        match self.now.saturating_sub(at) / 1_000 {
            ..60 => "just now".into(),
            seconds => format!("{} ago", time::said(seconds)),
        }
    }

    /// `Argo CD 2 kinds · Flux 6 kinds · summarised 3m ago`; where only marks tell
    /// of apps, `Argo CD: from marks · 894 apps · read 40s ago`.
    pub fn header(&self) -> String {
        let marks = match self.marks {
            Marks::All(_) => match self.marks_header() {
                Some(marks) => {
                    let flux = self.objects_header(&[Tool::Flux]);
                    return [marks].into_iter().chain(flux).collect::<Vec<_>>().join(" · ");
                }
                None => None,
            },
            Marks::Beside(_) if self.reading.is_reading() => Some("reading marked apps…".into()),
            Marks::Beside(_) => {
                self.marks_read.map(|at| format!("marked apps read {}", self.ago(at)))
            }
            Marks::Nothing => None,
        };
        let objects = self.objects_header(&[Tool::ArgoCd, Tool::Flux]);
        objects.into_iter().chain(marks).collect::<Vec<_>>().join(" · ")
    }

    fn objects_header(&self, tools: &[Tool]) -> Option<String> {
        let mut parts = Vec::new();
        for tool in tools {
            let count = self.served.iter().filter(|role| role.tool() == *tool).count();
            if count > 0 {
                parts.push(format!("{tool} {}", counted(count, "kind")));
            }
        }
        if parts.is_empty() {
            return None;
        }
        match self.objects {
            When::Never => {}
            When::Now => parts.push("summarising…".into()),
            When::At(at) => parts.push(format!("summarised {}", self.ago(at))),
        }
        Some(parts.join(" · "))
    }

    /// `None` where everything was looked at and nothing is marked.
    fn marks_header(&self) -> Option<String> {
        let apps = self.count();
        let mut parts = vec![match self.is_probable() {
            true => format!("Argo CD, probably: by {CHARTS_LABEL}"),
            false => "Argo CD: from marks".into(),
        }];
        if self.reading.is_reading() {
            parts.push("reading marks…".into());
            return Some(parts.join(" · "));
        }
        parts.push(match (apps, self.is_part()) {
            (0, false) => return None,
            (0, true) => "none found in what could be read".into(),
            (_, false) => counted(apps, "app"),
            (_, true) => format!("at least {}", counted(apps, "app")),
        });
        parts.extend(self.marks_read.map(|at| format!("read {}", self.ago(at))));
        Some(parts.join(" · "))
    }

    /// Why the apps are read from marks, and how many they are; `None` where that
    /// isn't all there is of Argo CD, or none is found.
    pub fn lead(&self) -> Option<String> {
        let Marks::All(reason) = self.marks else { return None };
        let apps = self.count();
        if apps == 0 {
            return None;
        }
        let (reading, is_one) = (self.reading, apps == 1);
        if self.is_probable() {
            if reading.is_reading() {
                return Some(reading.nothing());
            }
            return Some(if reading.is_whole() {
                let these =
                    if is_one { "this app is".into() } else { format!("these {apps} apps are") };
                format!("No Argo CD tracking id is here: {these} {PROBABLY}")
            } else {
                let are = if is_one { "is" } else { "are" };
                format!(
                    "No Argo CD tracking id in what could be read: at least {} {are} {PROBABLY} Not \
                     read: {}.",
                    counted(apps, "app"),
                    reading.unread().join("; ")
                )
            });
        }
        let count = if reading.is_reading() {
            reading.nothing()
        } else if let Some(count) = reading.count(apps).filter(|_| !reading.is_whole()) {
            format!("{count}.")
        } else {
            let (these, their) = match is_one {
                true => ("This app is".into(), "its objects"),
                false => (format!("These {apps} apps are"), "their objects"),
            };
            // Where nobody could look, they may be somebody else's too.
            let leaves = match reason {
                Reason::NotServed | Reason::None => "the marks Argo CD leaves on",
                Reason::Undiscovered | Reason::Refused => "the marks on",
            };
            format!("{these} read from {leaves} {their}.")
        };
        Some(format!("{} {count}", reason.said(self.context)))
    }

    /// Whether any app that only marks tell of is shown.
    fn shows_apps(&self) -> bool {
        self.section.rows.iter().any(|row| row.of.app().is_some())
    }

    /// What isn't known of apps that only marks tell of; `None` where none is
    /// shown.
    pub fn limits(&self) -> Option<String> {
        if !self.shows_apps() {
            return None;
        }
        let place = match self.marks {
            _ if self.is_probable() => {
                "if Argo CD deploys these, those are in its Application, which isn't read here"
            }
            Marks::All(Reason::Refused) => "those are in the Application, which can't be read here",
            Marks::All(Reason::Undiscovered) => {
                "those are in the Application, which couldn't be looked for here"
            }
            _ => "those are in the Application, in Argo CD's cluster",
        };
        Some(format!(
            "No sync status, repository or revision: {place}. Health is Argo CD's built-in rules \
             applied to what is here."
        ))
    }

    /// The same at length: what else leaves such marks, and what is never read.
    pub fn limits_hover(&self) -> String {
        let mut lines: Vec<String> = Vec::new();
        if self.is_probable() {
            lines.push(format!(
                "No object here carries Argo CD's tracking id or its instance label: \
                 {CHARTS_LABEL} is set by Helm, kustomize and many operators too, so an app \
                 grouped by it alone may be none of Argo CD's."
            ));
        } else if *self.marks == Marks::All(Reason::NotServed) {
            lines.push(
                "“Argo CD runs in another cluster” is read from what is here: its marks, and no \
                 Application kind."
                    .into(),
            );
        }
        lines.push(
            "An app deleted in Argo CD without deleting its resources leaves the same marks. So \
             does an Argo CD uninstalled from this cluster, or objects restored from another \
             cluster."
                .into(),
        );
        lines.push("Custom health checks configured in Argo CD aren't known here.".into());
        let kinds: Vec<&Kind> = self.reading.kinds().collect();
        if !kinds.is_empty() {
            let names = listed(kinds.iter().map(|kind| kind.plural()), "and");
            lines.push(format!(
                "Read here: {names}. Custom resources aren't read, so their health isn't in an \
                 app's. ConfigMaps and Secrets are never listed, so an app made only of them isn't \
                 seen."
            ));
        }
        if kinds.contains(&&Kind::Rollout) {
            lines.push(
                "Argo Rollouts are read for their apps' health only: a Rollout's phase is its \
                 app's, the Deployment it runs said scaled by its Rollout. Promote and abort are \
                 Argo Rollouts' — not here."
                    .into(),
            );
        }
        let left_out = self.apps.left_out();
        for (count, what, why) in [
            (
                left_out.copied,
                "object",
                "carry another object's mark (copied by a controller or an operator): not members",
            ),
            (left_out.unreadable, "mark", "Argo CD wouldn't write: counted, never shown"),
            (left_out.helms, "workload", "with Helm's instance label alone: not Argo CD's apps"),
        ] {
            if count > 0 {
                lines.push(format!("{} {why}", counted(count, what)));
            }
        }
        lines.push(
            "A source here is an app's main image, not a repository; `repo:` matches no app read \
             from marks, `image:` matches their images."
                .into(),
        );
        hover::lines(lines)
    }

    /// What was refused, cut or couldn't be told, each once, but for what the lead
    /// or [`nothing`](Self::nothing) says already.
    pub fn notes(&self) -> Vec<String> {
        if *self.marks == Marks::Nothing {
            return Vec::new();
        }
        let mut notes: Vec<String> = self.installations().into_iter().collect();
        if self.section.unsure > 0 {
            let apps = counted(self.section.unsure, "marked app");
            notes
                .push(format!("{apps} whose Application's namespace couldn't be read: not listed"));
        }
        let is_all = matches!(self.marks, Marks::All(_));
        let is_said = is_all && (self.count() > 0 || self.section.rows.is_empty());
        if !(is_said && self.is_part()) {
            notes.extend(self.reading.unread());
        }
        notes.extend(self.reading.unread_besides());
        notes
    }

    /// `2 Argo CD installations mark objects here: hub-eu (812 apps), unnamed (82
    /// apps)`; `None` for one.
    fn installations(&self) -> Option<String> {
        let mut counts: BTreeMap<Option<&str>, usize> = BTreeMap::new();
        for app in self.apps.iter() {
            *counts.entry(app.key.installation.as_deref()).or_default() += 1;
        }
        let mut counts: Vec<_> = counts.into_iter().collect();
        counts.sort_by_key(|(_, count)| Reverse(*count));
        let named = counts.iter().map(|(installation, count)| {
            format!("{} ({})", installation.unwrap_or("unnamed"), counted(*count, "app"))
        });
        let named = named.collect::<Vec<_>>().join(", ");
        (counts.len() > 1)
            .then(|| format!("{} Argo CD installations mark objects here: {named}", counts.len()))
    }

    /// `12 marked apps with no Application here`; `None` where there is none to
    /// pick.
    pub fn beside(&self) -> Option<String> {
        let count = self.section.beside().count();
        (count > 0).then(|| format!("{} with no Application here", counted(count, "marked app")))
    }

    /// What is said where only marks could tell of anything, and none was found.
    pub fn nothing(&self) -> Option<String> {
        let Marks::All(reason) = self.marks else { return None };
        let nothing = self.reading.nothing();
        if self.reading.is_reading() || self.is_part() {
            return Some(nothing);
        }
        let first = match reason {
            Reason::NotServed => format!("No Argo CD Application is served by {}.", self.context),
            Reason::None => "No Argo CD Application deploys here.".into(),
            reason => reason.said(self.context),
        };
        Some(format!("{first} {nothing}"))
    }
}

/// Why nothing can be done to an app that only marks tell of: what does it is its
/// Application's.
pub fn no_verbs(marks: &Marks, context: &str, is_probable: bool) -> String {
    let why = match marks {
        _ if is_probable => {
            return "Sync, Refresh, Rollback and Diff act on the Application — if Argo CD deploys \
                    this app at all: it is only probably Argo CD's, and no Application of it is \
                    read here."
                .into();
        }
        Marks::All(Reason::NotServed) => {
            "is in Argo CD's cluster — not in your kubeconfig. Use Argo CD there.".into()
        }
        Marks::All(Reason::None) => {
            "isn't in this cluster. Use the Argo CD that deploys these.".into()
        }
        Marks::All(Reason::Refused) => format!("can't be read in {context} (forbidden)."),
        Marks::All(Reason::Undiscovered) => {
            format!("couldn't be looked for in {context}: argoproj.io didn't answer discovery.")
        }
        Marks::Beside(_) | Marks::Nothing => {
            format!("isn't among those read in {context}. Use the Argo CD that deploys it.")
        }
    };
    format!("Sync, Refresh, Rollback and Diff act on the Application, which {why}")
}

/// Why no revision is shown of such an app.
pub fn no_revision(marks: &Marks, is_probable: bool) -> &'static str {
    match marks {
        _ if is_probable => {
            "Argo CD's revision, if Argo CD deploys it, is in its Application, which isn't read here"
        }
        Marks::All(Reason::NotServed) => {
            "Argo CD's revision is in the Application, in another cluster"
        }
        _ => "Argo CD's revision is in the Application, which isn't read here",
    }
}
