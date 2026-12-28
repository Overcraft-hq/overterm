//! What a section lists besides containers — images, volumes, networks —
//! read only while one shows it, then again at each of its events.

use std::cmp::Ordering;
use std::sync::Arc;
use std::thread;

use futures::executor::block_on;

use super::{Change, DockerModel, Inner, State};
use crate::models::{ImageSummary, NetworkSummary, VolumeSummary};

/// What a section lists besides containers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Resource {
    Images,
    Volumes,
    Networks,
}

pub(super) fn clear(state: &mut State) {
    let shown = &mut state.shown;
    for (resource, emptied) in [
        (Resource::Images, !std::mem::take(&mut shown.images).is_empty()),
        (
            Resource::Volumes,
            !std::mem::take(&mut shown.volumes).is_empty() | shown.disk_usage.take().is_some(),
        ),
        (Resource::Networks, !std::mem::take(&mut shown.networks).is_empty()),
    ] {
        if emptied {
            state.say(Change::Resource(resource));
        }
    }
}

/// Images by their first tag, untagged ones last by ID.
pub fn sort_images(images: &mut [ImageSummary]) {
    let key = |image: &ImageSummary| {
        image.tags().into_iter().next().unwrap_or_else(|| format!("~{}", image.id))
    };
    images.sort_by_cached_key(key);
}

/// Named volumes first, then anonymous ones, each by name.
pub fn sort_volumes(volumes: &mut [VolumeSummary]) {
    volumes
        .sort_by(|a, b| a.is_anonymous().cmp(&b.is_anonymous()).then_with(|| a.name.cmp(&b.name)));
}

/// The project's networks first, Docker's own (bridge, host, none) last,
/// each by name.
pub fn sort_networks(networks: &mut [NetworkSummary]) {
    networks.sort_by(|a, b| match a.is_built_in().cmp(&b.is_built_in()) {
        Ordering::Equal => a.name.cmp(&b.name),
        other => other,
    });
}

/// Read every resource a section wants: once the engine connects.
pub(super) fn load_wanted(inner: &Arc<Inner>) {
    let wanted: Vec<Resource> = inner.lock().wanted.keys().copied().collect();
    for resource in wanted {
        load(inner, resource);
    }
}

/// An event of its kind: read again, if a section wants it.
pub(super) fn reload_wanted(inner: &Arc<Inner>, resource: Resource) {
    if inner.lock().wanted.contains_key(&resource) {
        load(inner, resource);
    }
}

/// Read it. A read already on its way may have started before what changed:
/// it is followed by one more, not by one each.
pub(super) fn load(inner: &Arc<Inner>, resource: Resource) {
    let (engine, number) = {
        let mut state = inner.lock();
        if state.loading.contains(&resource) {
            state.again.insert(resource);
            return;
        }
        let Some(engine) = state.engine.clone() else { return };
        state.loading.insert(resource);
        (engine, state.engine_number)
    };
    let inner = inner.clone();
    thread::spawn(move || {
        let read = match resource {
            Resource::Images => block_on(engine.images()).ok().map(|mut images| {
                sort_images(&mut images);
                Read::Images(images)
            }),
            // `/volumes` says nothing of size or users; `/system/df` does.
            Resource::Volumes => block_on(engine.disk_usage()).ok().map(|usage| {
                let mut volumes = usage.volumes.clone().unwrap_or_default();
                sort_volumes(&mut volumes);
                Read::Volumes(volumes, usage)
            }),
            Resource::Networks => block_on(engine.networks()).ok().map(|mut networks| {
                sort_networks(&mut networks);
                Read::Networks(networks)
            }),
        };
        let again = {
            let mut state = inner.lock();
            state.loading.remove(&resource);
            // What another engine said, or one since gone, isn't this one's.
            if state.engine.is_some() && state.engine_number == number {
                let shown = &mut state.shown;
                let changed = match read {
                    Some(Read::Images(images)) => replace(&mut shown.images, images),
                    Some(Read::Volumes(volumes, usage)) => {
                        let usage_changed = shown.disk_usage.as_ref() != Some(&usage);
                        shown.disk_usage = Some(usage);
                        replace(&mut shown.volumes, volumes) | usage_changed
                    }
                    Some(Read::Networks(networks)) => replace(&mut shown.networks, networks),
                    None => false,
                };
                if changed {
                    state.say(Change::Resource(resource));
                }
            }
            state.again.remove(&resource)
        };
        if again {
            load(&inner, resource);
        }
    });
}

enum Read {
    Images(Vec<ImageSummary>),
    Volumes(Vec<VolumeSummary>, crate::models::DiskUsage),
    Networks(Vec<NetworkSummary>),
}

fn replace<T: PartialEq>(shown: &mut T, read: T) -> bool {
    if *shown == read {
        return false;
    }
    *shown = read;
    true
}

impl DockerModel {
    /// A section shows it: read now, and again as its events come.
    pub fn want(&self, resource: Resource) {
        *self.inner().lock().wanted.entry(resource).or_default() += 1;
        self.start();
        load(self.inner(), resource);
    }

    /// Whether a section reads it now (and so after each of its events).
    pub fn is_wanted(&self, resource: Resource) -> bool {
        self.inner().lock().wanted.contains_key(&resource)
    }

    pub fn unwant(&self, resource: Resource) {
        let mut state = self.inner().lock();
        if let Some(count) = state.wanted.get_mut(&resource) {
            *count -= 1;
            if *count == 0 {
                state.wanted.remove(&resource);
            }
        }
    }

    /// Read it now.
    pub fn load(&self, resource: Resource) {
        load(self.inner(), resource);
    }

    pub fn images(&self) -> Vec<ImageSummary> {
        self.inner().lock().shown.images.clone()
    }

    pub fn volumes(&self) -> Vec<VolumeSummary> {
        self.inner().lock().shown.volumes.clone()
    }

    pub fn networks(&self) -> Vec<NetworkSummary> {
        self.inner().lock().shown.networks.clone()
    }
}
