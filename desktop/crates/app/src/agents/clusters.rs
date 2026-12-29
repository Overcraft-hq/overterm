//! What agents may ask of Kubernetes: the page's clusters, by the page's own ways to them.

use std::sync::Arc;

use futures::future::BoxFuture;
use overterm_bridge::Feature;
use overterm_kube_agents::{Agents, Clusters, Host, Worktree, Zone};
use overterm_kubernetes::Asker;
use overterm_platform::Platform;
use overterm_platform::process::Processes;
use overterm_terminal::Launch;

use super::Known;

struct Asks {
    known: Arc<Known>,
    platform: Platform,
    processes: Processes,
    clusters: Asker,
}

impl Host for Asks {
    fn clusters(&self, pane: &str) -> BoxFuture<'static, Result<Clusters, String>> {
        let folder = self.known.panes().get(pane).and_then(|it| it.directory.clone());
        self.clusters.clusters(folder.as_deref())
    }

    fn worktree(&self, top: &str) -> Option<Worktree> {
        Some(overterm_kubernetes::worktree(top, &self.platform, &self.processes))
    }

    fn marks_are_read(&self) -> bool {
        self.known.set().marked.are_read()
    }

    fn zone(&self) -> Zone {
        overterm_kubernetes::zone()
    }
}

pub(super) fn feature(known: &Arc<Known>, launch: &Launch, clusters: Asker) -> Feature {
    let on = known.clone();
    let (platform, processes) = (launch.platform.clone(), launch.processes.clone());
    let asks = Asks { known: known.clone(), platform, processes, clusters };
    let agents = Agents::new(Arc::new(asks));
    agents.feature(move || on.set().has_kubernetes)
}
