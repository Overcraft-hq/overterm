//! What an agent may ask of Kubernetes: tools for [`overterm_bridge`], over the ways to the
//! clusters that the app has open ([`overterm_kube::Ways`]).
//!
//! - **Nothing here changes a cluster.** Every request is a GET, by a way that lets no
//!   other through.
//! - **No Secret and no ConfigMap is ever asked for whole.** A Secret is told by its row, in
//!   a list that carries nothing beside the rows, and a release of Helm's by its record's
//!   labels: the record is a Secret too.
//! - **Which context.** The one that the call names, else the one that the pane's checkout is
//!   bound to, else the one that the person picked on the page. Never `kubectl`'s own, which
//!   is somebody's production often enough. Every answer begins with the context it is of,
//!   and says when that is production.
//! - **All text is masked here**, and by the bridge once more. What is looked for in it is
//!   looked for afterwards: otherwise an answer would say whether a password begins with an
//!   `a`.
//! - **Every answer has an end**, and says what it left out.

mod contexts;
mod describe;
mod events;
mod facts;
mod gitops;
mod helm;
mod logs;
mod metrics;
mod place;
mod reads;
mod rollout;
mod rows;
mod text;
mod top;
mod why;

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use futures::future::BoxFuture;
use overterm_bridge::{Answer, Call, Feature, Tool, ToolError};
pub use overterm_chart::Zone;
use overterm_kube::{Contexts, Ways};
use overterm_kube_gitops::binding::Binding;
use overterm_kube_gitops::checkout::Checkout;
use overterm_kube_gitops::manifests::Manifests;
use overterm_kube_gitops::reach::Stands;
use overterm_kube_rows::scope::Scope;
use serde_json::Value;

/// What only the app knows. It is asked at every call.
pub trait Host: Send + Sync + 'static {
    /// The contexts as they stand now, and by what way they are asked; or why there are
    /// none. The ways know these contexts.
    /// `pane` is where the agent that asks works.
    fn clusters(&self, pane: &str) -> BoxFuture<'static, Result<Clusters, String>>;

    /// The checkout of a binding, read anew: its git and its files are waited for here.
    fn worktree(&self, top: &str) -> Option<Worktree> {
        let _ = top;
        None
    }

    /// Whether what the person set for the contexts could be read. While it couldn't, any
    /// of them may be production.
    fn marks_are_read(&self) -> bool;

    /// By which clock the times of a chart are said.
    fn zone(&self) -> Zone {
        Zone::UTC
    }
}

/// The clusters, as the app has them for one call.
pub struct Clusters {
    pub contexts: Contexts,
    /// What of the kubeconfigs couldn't be read, a sentence each.
    pub problems: Vec<String>,
    pub ways: Ways,
    /// The context that the person picked on the page.
    pub selected: Option<String>,
    /// The namespaces the page shows, by context.
    pub scopes: HashMap<String, Scope>,
    /// What the checkout that the agent works in is bound to.
    pub binding: Option<Binding>,
}

/// Asks a checkout's git. In English, and it fetches nothing.
pub type Git = Box<dyn Fn(Vec<String>) -> Result<String, String>>;

/// A checkout as its git and its files say it.
pub struct Worktree {
    pub checkout: Checkout,
    pub manifests: Manifests,
    /// What it is at, where git can say.
    pub stands: Option<Stands>,
    /// Why its files weren't listed.
    pub unlisted: Option<String>,
    pub git: Git,
}

/// What the tools work with. One for the app.
pub struct Agents {
    host: Arc<dyn Host>,
    /// What the clusters serve, as it was read last.
    kept: Mutex<Vec<reads::Known>>,
}

const OFF: &str = "Kubernetes isn't available to agents — Settings ▸ Kubernetes.";
const INSTRUCTIONS: &str = include_str!("instructions.txt");

/// Their names, descriptions and arguments: what an agent is told in Overterm for the Mac,
/// word for word, but for what it can't do here (`tests::OTHERS`).
static TOOLS: LazyLock<Vec<Value>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("tools.json")).expect("the crate's own list is JSON")
});

type Answers = fn(&Agents, &Call) -> Result<String, ToolError>;

/// What answers each. One without an answer isn't given to anybody.
const ANSWERS: [(&str, Answers); 13] = [
    ("k8s_contexts", Agents::contexts),
    ("k8s_get", Agents::get),
    ("k8s_describe", Agents::describe),
    ("k8s_logs", Agents::logs),
    ("k8s_events", Agents::events),
    ("k8s_rollout", Agents::rollout),
    ("k8s_top", Agents::top),
    ("k8s_metrics", Agents::metrics),
    ("k8s_health", Agents::health),
    ("k8s_why", Agents::why),
    ("k8s_tree", Agents::tree),
    ("k8s_gitops", Agents::gitops),
    ("k8s_helm", Agents::helm),
];

impl Agents {
    pub fn new(host: Arc<dyn Host>) -> Self {
        Self { host, kept: Mutex::default() }
    }

    /// The tools. `on` is the setting that gives them to agents.
    pub fn feature(self, on: impl Fn() -> bool + Send + Sync + 'static) -> Feature {
        let host = self.host.clone();
        let agents = Arc::new(self);
        let feature = Feature::new("Kubernetes", on, OFF)
            .guarded_by("kubernetes.contexts", move || host.marks_are_read())
            .instructions(INSTRUCTIONS.trim_end());
        let tools = TOOLS.iter().filter_map(|tool| {
            let word = |key: &str| tool[key].as_str().unwrap_or_default();
            let answer = ANSWERS.iter().find(|it| it.0 == word("name"))?.1;
            let agents = agents.clone();
            let run = move |call: &Call| answer(&agents, call).map(Answer::text);
            Some(Tool::reads(word("name"), word("description"), tool["inputSchema"].clone(), run))
        });
        tools.fold(feature, Feature::tool)
    }
}

#[cfg(test)]
mod tests;
