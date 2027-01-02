//! What agents may ask of the computer: Activity's tools and Disk's, over what the pages
//! read it with. They answer on the bridge's threads; whose a pane is they know by what
//! the sampler was last told of the windows, which [`Agents`](super::Agents) sees to.

use std::path::PathBuf;
use std::sync::Arc;

use gpui::App;
use overterm_activity::sampler::Sampler;
use overterm_agent_tools::activity::Activity;
use overterm_agent_tools::disk::{self, Place};
use overterm_bridge::Feature;
use overterm_disk_page::{Full, Reads as Disk};
use overterm_info::Mask;
use overterm_platform::{Folder, Platform};

use super::Known;
use crate::settings::Settings;
use crate::tasks::Reserved;

/// What the person set about them.
#[derive(Clone, PartialEq)]
pub(super) struct Set {
    pub(super) activity: bool,
    others: bool,
    pub(super) disk: bool,
    docker: overterm_disk_page::Docker,
}

impl Set {
    /// `is_on` is false of one without a value.
    pub(super) fn of(settings: &Settings, is_on: impl Fn(&str) -> bool) -> Self {
        Self {
            activity: is_on("activity.enabled") && is_on("activity.agentAccess"),
            others: is_on("activity.otherListeners"),
            disk: is_on("disk.enabled") && is_on("disk.agentAccess"),
            docker: settings.disk().docker,
        }
    }
}

pub(super) fn activity(
    known: &Arc<Known>,
    reads: &overterm_activity_page::Reads,
    reserved: &Reserved,
    platform: &Platform,
    cx: &App,
) -> Feature {
    let reserved = reserved.clone();
    let activity = Activity {
        sampler: reads.sampler(cx),
        sources: reads.sources().clone(),
        masker: Arc::new(Mask),
        home: platform.folders().path(Folder::Home).to_string_lossy().into_owned(),
        blocks: Arc::new(move || reserved.for_agents()),
        is_isolated: platform.is_isolated(),
    };
    let (on, others) = (known.clone(), known.clone());
    activity.feature(move || on.set().computer.activity, move || others.set().computer.others)
}

pub(super) fn disk(
    known: &Arc<Known>,
    disk: &Disk,
    sampler: Sampler,
    platform: &Platform,
) -> Feature {
    let (on, docker) = (known.clone(), known.clone());
    let docker = move || docker.set().computer.docker.clone();
    let hide = |text: &str| overterm_masking::scrub(text).into_owned();
    let agents = Arc::new(disk.agents(platform, docker, hide));
    let full = disk.full();
    disk::feature(agents, move |pane| place(&sampler, &full, pane), move || on.set().computer.disk)
}

fn place(sampler: &Sampler, full: &Full, pane: &str) -> Option<Place> {
    let context = sampler.context();
    let tab = context.tab(context.pane(pane)?.tab)?;
    let panes = context.panes.iter().filter(|it| it.tab == tab.id).map(|it| &*it.tag);
    let note = full.said_of(panes).map(|it| format!("a command failed, {it}."));
    Some(Place { checkout: tab.checkout.as_ref().map(PathBuf::from), note })
}
