//! What the page of an app that only marks tell of says besides its objects
//! ([`tree`](crate::tree)) and how it is ([`AppHealth`](crate::app::AppHealth),
//! [`hover`](crate::hover)): whose it is, what only its Application would know and
//! where that is, and what its marks and images hint at.
//!
//! What isn't known here has its row all the same, which says where it is. Nothing
//! is guessed to fill it, and nothing here is a link.

use std::collections::HashMap;

use crate::above::PROBABLY;
use crate::app::{App, Member, MemberKey};
use crate::beside::{Marks, Reason};
use crate::health::Kind;
use crate::hover::lines;
use crate::image;
use crate::marked::Marked;
use crate::owner::Mark;
use crate::tree::ROLLOUTS_VERBS;

/// What only an Application says.
pub const UNKNOWN: [&str; 6] = [
    "Sync status",
    "Repository and path",
    "Target and live revision",
    "Sync policy (automated, prune, selfHeal)",
    "Last sync",
    "Project",
];

/// Said where pods are shown.
pub const PODS: &str =
    "Pods are shown with their own health: as in Argo CD, they don't count toward the app's.";

/// The most lines of each.
const HINTS: usize = 50;
const IMAGES: usize = 20;
const COMMITS: usize = 10;

/// What is known when it is said.
#[derive(Clone, Copy, Debug)]
pub struct About<'a> {
    pub app: &'a App,
    pub marks: &'a Marks,
    pub context: &'a str,
}

impl About<'_> {
    pub(crate) fn is_probable(&self) -> bool {
        self.app.mark == Mark::AppInstance
    }

    /// What it is, over its name.
    pub fn label(&self) -> &'static str {
        if self.is_probable() { "Probably an Argo CD app" } else { "Argo CD app" }
    }

    /// Why it is told by its marks. `None` where others have their Applications.
    pub fn lead(&self) -> Option<String> {
        match self.marks {
            _ if self.is_probable() => {
                Some(format!("No Argo CD tracking id is here: this app is {PROBABLY}"))
            }
            Marks::All(reason) => Some(reason.said(self.context)),
            _ => None,
        }
    }

    /// Whose it is, and where it is deployed.
    pub fn facts(&self) -> Vec<String> {
        let key = &self.app.key;
        let mut facts = Vec::new();
        if let Some(installation) = &key.installation {
            facts.push(format!("Installation: {installation}"));
        }
        if !self.is_probable() {
            let place = match &key.app.namespace {
                Some(namespace) => format!("in namespace {namespace}"),
                None => "in Argo CD's own namespace".into(),
            };
            facts.push(format!("Its Application: {}, {place}", key.app.name));
        }
        let namespaces: Vec<&str> = self.app.namespaces().into_iter().collect();
        facts.push(match namespaces.is_empty() {
            true => "Namespaces: none read".into(),
            false => lines([format!("Namespaces: {}", namespaces.join(", "))]),
        });
        if let Some(destination) = &self.app.destination {
            facts.push(format!("Destination, from a cluster-scoped object's mark: {destination}"));
        }
        facts
    }

    /// Over [`UNKNOWN`], each of which has [`place`](Self::place) for its answer.
    pub fn unknown(&self) -> &'static str {
        match self.is_probable() {
            true => "What only its Application would say",
            false => "What Argo CD knows and this cluster doesn't",
        }
    }

    /// Where its Application is, as far as anybody can tell.
    pub fn place(&self) -> &'static str {
        match self.marks {
            _ if self.is_probable() => {
                "in its Application, if Argo CD deploys it — none is read here"
            }
            Marks::All(Reason::NotServed) => "in the Application, in Argo CD's cluster",
            Marks::All(Reason::None) => "in the Application, which isn't in this cluster",
            Marks::All(Reason::Refused) => "in the Application, which can't be read here",
            Marks::All(Reason::Undiscovered) => {
                "in the Application, which couldn't be looked for here"
            }
            Marks::Beside(_) | Marks::Nothing => {
                "in the Application, which isn't among those read here"
            }
        }
    }

    /// Of the manifests' own revision, beside [`commits`](Self::commits).
    pub fn manifests(&self) -> String {
        format!("The manifests' revision Argo CD synced: {}", self.place())
    }

    /// Where there is an Argo Rollout: what of it isn't here.
    pub fn rollouts(&self) -> Option<String> {
        let has_rollout = self.app.members.iter().any(|member| member.key.kind == Kind::Rollout);
        has_rollout
            .then(|| format!("Its Argo Rollout is read for its health only: {ROLLOUTS_VERBS}."))
    }

    /// What somebody told Argo CD of its objects, and where that says it may be
    /// read up: text to be copied.
    pub fn hints(&self) -> Vec<String> {
        let is_spread = self.app.is_spread();
        let hints = self.app.members.iter().chain(&self.app.hooks).flat_map(|member| {
            let Member { key, marks, .. } = member;
            let hook = if marks.hook.is_some() { " (a hook)" } else { "" };
            let on = format!(" — {}{hook}", key.said(is_spread));
            let said = [
                ("sync-wave", &marks.sync_wave),
                ("sync-options", &marks.sync_options),
                ("compare-options", &marks.compare_options),
            ];
            let said = said.into_iter().filter_map(|(what, text)| Some((what, text.as_ref()?)));
            let said = said.map(|(what, text)| format!("{what} {text}"));
            let links = marks.links.iter();
            let links = links.map(|link| format!("link {}: {}", link.name, link.address));
            said.chain(links).map(|hint| hint + &on).collect::<Vec<_>>()
        });
        hints.take(HINTS).collect()
    }

    /// Its images, and which of its objects run each.
    pub fn images(&self) -> Vec<String> {
        let is_spread = self.app.is_spread();
        let mut run_by: HashMap<&str, Vec<&MemberKey>> = HashMap::new();
        for Member { key, images, .. } in &self.app.members {
            for image in images {
                run_by.entry(image).or_default().push(key);
            }
        }
        let line = |image: &str| {
            let who = run_by.get(image)?.iter().map(|key| key.said(is_spread));
            Some(lines([format!("{image} — {}", who.collect::<Vec<_>>().join(", "))]))
        };
        self.app.images().into_iter().take(IMAGES).filter_map(line).collect()
    }

    /// The commits that its images' tags name: of the code that runs, and not of
    /// the manifests.
    pub fn commits(&self) -> Vec<String> {
        let line = |image: &str| {
            let commit = image::commit(image)?.to_string();
            let commit = &commit[..commit.len().min(12)];
            Some(format!("commit {commit} — the image's tag ({})", image::short(image)))
        };
        self.app.images().into_iter().filter_map(line).take(COMMITS).collect()
    }

    /// What is said before something is done to one of its own objects
    /// ([`Node::may_be_undone`](crate::tree::Node::may_be_undone)).
    pub fn undone(&self) -> String {
        undone(self.marks, self.is_probable())
    }

    /// Its objects to be copied, one a line: `Deployment payments/checkout-api`.
    pub fn names(&self) -> String {
        let keys = self.app.members.iter().chain(&self.app.hooks).map(|member| &member.key);
        keys.map(|key| key.said(true)).collect::<Vec<_>>().join("\n")
    }
}

/// That Argo CD may set back what is done to an object of its: whether it does its
/// Application says, which nobody reads here, so never that it will.
pub fn undone(marks: &Marks, is_probable: bool) -> String {
    let place = match marks {
        _ if is_probable => {
            return "Argo CD may undo this if it deploys it: whether selfHeal is on is in its \
                    Application, which isn't read here."
                .into();
        }
        Marks::All(Reason::NotServed) => "in another cluster",
        Marks::All(Reason::None) => "which isn't in this cluster",
        Marks::All(Reason::Refused) => "which can't be read here",
        Marks::All(Reason::Undiscovered) => "which couldn't be looked for here",
        Marks::Beside(_) | Marks::Nothing => "which isn't among those read here",
    };
    format!("Argo CD may undo this: whether selfHeal is on is in the Application, {place}.")
}

/// The same for whoever has only the object, before it is applied: `None` for one
/// that Argo CD doesn't deploy by its marks, and where its Applications are read,
/// for they know it.
pub fn may_undo(object: &Marked, marks: &Marks) -> Option<String> {
    let is_unknown = matches!(marks, Marks::All(_)) && object.is_argos();
    is_unknown.then(|| undone(marks, false))
}
