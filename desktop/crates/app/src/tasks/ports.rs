//! The ports that a new worktree has as its own: reserved while it is made, given to
//! every pane that starts in it, and given back once it is gone. The rules and the file are
//! [`overterm_tasks::ports`]'; here they are read where a pane is opened, which may not
//! wait for a disk.

use std::collections::HashSet;
use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock};
use std::time::Duration;

use overterm_activity::sampler::Sampler;
use overterm_activity::tools::PortBlock;
use overterm_platform::{Folder, Platform, is_deleted};
use overterm_tasks::ports::{Block, Blocks, Ports, summary};
use overterm_tasks::task::worktree_of;

#[derive(Clone)]
pub struct Reserved(Arc<Both>);

struct Both {
    platform: Platform,
    /// Held while its file is written.
    blocks: Mutex<Blocks>,
    /// The same as it was last, for whoever may not wait.
    now: RwLock<Arc<[Block]>>,
}

impl Reserved {
    /// Reads one small file, which blocks: once, as the app starts, since the first panes
    /// are given what is in it.
    pub fn open(platform: &Platform) -> Self {
        let file = platform.folders().path(Folder::Support).join("task-ports.json");
        let blocks = Blocks::open(file);
        let now = RwLock::new(blocks.all().into());
        Self(Arc::new(Both { platform: platform.clone(), blocks: Mutex::new(blocks), now }))
    }

    fn blocks(&self) -> MutexGuard<'_, Blocks> {
        self.0.blocks.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Changes them. What couldn't be written counts in this run all the same.
    fn change<R>(&self, with: impl FnOnce(&mut Blocks) -> R) -> R {
        let mut blocks = self.blocks();
        let done = with(&mut blocks);
        *self.0.now.write().unwrap_or_else(PoisonError::into_inner) = blocks.all().into();
        done
    }

    pub fn now(&self) -> Arc<[Block]> {
        self.0.now.read().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Why the file isn't as it was kept.
    pub fn note(&self) -> Option<String> {
        self.blocks().note().map(str::to_owned)
    }

    /// The block of the worktree that a folder is in.
    pub fn around(&self, folder: &Path) -> Option<Block> {
        let all = self.now();
        let worktree = worktree_of(folder, all.iter().map(|it| it.worktree.as_path()))?;
        all.iter().find(|it| it.worktree == worktree).cloned()
    }

    /// What a pane that starts in `folder` is given of it.
    pub fn environment(&self, folder: Option<&Path>) -> Vec<(String, String)> {
        folder.and_then(|it| self.around(it)).map(|it| it.environment()).unwrap_or_default()
    }

    /// `Port blocks reserved by New Task: …`
    pub fn summary(&self) -> Option<String> {
        summary(&self.now())
    }

    /// For an agent that asks what is listened on.
    pub fn for_agents(&self) -> Vec<PortBlock> {
        let one = |it: &Block| PortBlock {
            checkout: it.worktree.to_string_lossy().into_owned(),
            name: it.name.clone(),
            first: *it.ports.start(),
            size: u16::try_from(it.ports.len()).unwrap_or(u16::MAX),
            variables: it.variables.clone(),
        };
        self.now().iter().map(one).collect()
    }

    /// A block for a new worktree, if its repository wants one. Why it has none, or why it
    /// has it for this run alone. It may take a moment: what listens is read for it.
    pub fn reserve(
        &self,
        worktree: &Path,
        repository: &Path,
        name: &str,
        ports: &Ports,
        sampler: &Sampler,
    ) -> Option<String> {
        if !ports.is_on {
            return None;
        }
        let not_kept = |why: io::Error| {
            format!("Its ports are its own until Overterm quits: they couldn’t be kept: {why}.")
        };
        let folder = self.0.platform.folders().make(Folder::Support).err();
        let busy = listening(sampler);
        let reserved = self.change(|it| {
            // Those of worktrees that are gone are free again.
            let gone = it.forget_deleted(is_deleted).err();
            let block = it.reserve(worktree, repository, name, ports, |port| busy.contains(&port));
            block.map(|it| (it.is_some(), gone))
        });
        match reserved {
            Ok((true, gone)) => folder.or(gone).map(not_kept),
            Ok((false, _)) => Some(format!(
                "It has no ports of its own: no {} free ones in a row are left.",
                ports.size
            )),
            Err(why) => Some(not_kept(why)),
        }
    }

    /// Of a worktree that is gone.
    pub fn release(&self, worktree: &Path) -> Result<(), String> {
        self.change(|it| it.release(worktree)).map_err(|why| said(&why))
    }

    /// And of those that somebody deleted elsewhere.
    pub fn forget_deleted(&self) -> Result<(), String> {
        if self.now().is_empty() {
            return Ok(());
        }
        self.change(|it| it.forget_deleted(is_deleted)).map_err(|why| said(&why))
    }
}

fn said(why: &io::Error) -> String {
    format!("The port blocks couldn’t be kept: {why}.")
}

/// What the person's processes listen on now. Whatever comes later is Activity's to say.
fn listening(sampler: &Sampler) -> HashSet<u16> {
    let Some(snapshot) = sampler.census(Duration::from_secs(1)) else { return HashSet::new() };
    let sockets = snapshot.facts.values().filter_map(|it| it.sockets.as_ref());
    sockets.flat_map(|it| it.ports()).collect()
}
