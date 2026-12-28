//! What agents may ask of Kubernetes: the page's clusters, by the page's own ways to them.

use std::sync::Arc;

use futures::future::BoxFuture;
use overterm_bridge::Feature;
use overterm_kube_agents::{Agents, Clusters, Host, Zone};
use overterm_kubernetes::Asker;

use super::Known;

struct Asks {
    known: Arc<Known>,
    clusters: Asker,
}

impl Host for Asks {
    fn clusters(&self) -> BoxFuture<'static, Result<Clusters, String>> {
        self.clusters.clusters()
    }

    fn marks_are_read(&self) -> bool {
        self.known.set().marked.are_read()
    }

    fn zone(&self) -> Zone {
        overterm_kubernetes::zone()
    }
}

pub(super) fn feature(known: &Arc<Known>, clusters: Asker) -> Feature {
    let on = known.clone();
    let agents = Agents::new(Arc::new(Asks { known: known.clone(), clusters }));
    agents.feature(move || on.set().has_kubernetes)
}
