//! What agents are answered with: the readings that the pages have too, and the
//! checkouts of every window's tabs with their repositories' other worktrees. It is
//! asked on the bridge's threads, so nothing here is of the interface.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use overterm_activity::agent::Agent;
use overterm_activity::context::{Context, Tab};
use overterm_activity::sampler::Sampler;
use overterm_disk::checkout::Checkout;
use overterm_disk::cleaner::Cleaner;
use overterm_disk::reclaim::Live;
use overterm_disk::tools::{Agents, Scene};
use overterm_git::program::Git;
use overterm_platform::Platform;

use crate::around::{Around, Docker, Watching};
use crate::known::{InIt, listed};
use crate::reads::{Production, Reads};

struct Seen {
    /// Its context has the tabs of every window as they are.
    sampler: Sampler,
    git: Option<Git>,
    around: Arc<dyn Around>,
    production: Production,
    docker: Box<dyn Fn() -> Docker + Send + Sync>,
}

impl Reads {
    /// For the agents of every pane. `docker` is asked when a folder may go; `hide`
    /// takes what is secret out of a text.
    pub fn agents(
        &self,
        platform: &Platform,
        docker: impl Fn() -> Docker + Send + Sync + 'static,
        hide: impl Fn(&str) -> String + Send + Sync + 'static,
    ) -> Agents {
        let seen = Seen {
            sampler: self.sampler.clone(),
            git: self.git.clone(),
            around: self.around.clone(),
            production: self.production.clone(),
            docker: Box::new(docker),
        };
        let read = (self.census.clone(), self.guard.clone());
        let classes = self.git.is_some().then(|| self.classes.clone());
        Agents::new(read, classes, Cleaner::new(platform), seen, &self.home, hide)
    }
}

fn in_it(tab: &Tab) -> Option<InIt<'_>> {
    let top = Path::new(tab.checkout.as_deref()?);
    let branch = tab.branch.as_deref();
    let (title, agent) = (tab.title.as_str(), tab.agent.map(Agent::name));
    Some(InIt { title, group: None, top, branch, agent, is_running: false })
}

impl Seen {
    fn of(&self, context: &Context) -> Arc<[Checkout]> {
        let tabs = || context.tabs.iter().filter_map(in_it);
        let tops: HashSet<PathBuf> = tabs().map(|it| it.top.to_owned()).collect();
        let mut tops: Vec<PathBuf> = tops.into_iter().collect();
        tops.sort();
        listed(&tops, self.git.as_ref()).checkouts(tabs())
    }
}

impl Scene for Seen {
    fn checkouts(&self) -> Vec<Checkout> {
        self.of(&self.sampler.context()).to_vec()
    }

    fn production(&self) -> HashSet<PathBuf> {
        let all = self.checkouts().into_iter().map(|it| it.path);
        all.filter(|it| (self.production)(it)).collect()
    }

    fn live(&self, folder: &Path) -> Option<Live> {
        let checkouts: Vec<PathBuf> = self.checkouts().into_iter().map(|it| it.path).collect();
        Some(Watching::anew(&*self.around, &(self.docker)(), &checkouts).live(folder))
    }
}
