//! What images and containers are built for: an image's platform read only
//! for what shows it or an agent asks about — several asked together, once
//! an image till the next image event — and a container kept to what its
//! image said when first read for it.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use futures::executor::block_on;

use super::{Change, DockerModel, Inner, State};
use crate::models::ContainerSummary;
use crate::platform::{Emulation, Platform};

/// How long after the first ask a screen's rows are read together.
const GATHER: Duration = Duration::from_millis(30);
/// How long after a burst of image events what shows an image asks again.
const SETTLE: Duration = Duration::from_millis(300);

#[derive(Default)]
pub(super) struct Reading {
    /// Asked since the last image event, misses too: not read again till
    /// the next.
    asked: BTreeSet<String>,
    waiting: BTreeSet<String>,
    /// Being read now: an agent asking about one waits for it.
    in_flight: BTreeSet<String>,
    /// Read since the last image event: what a container listed meanwhile
    /// is kept to.
    fresh: BTreeSet<String>,
    /// One more at each image event, at once: a read begun before one may
    /// say what an index held then.
    image_generation: u64,
    /// The reader's number while one runs.
    reader: Option<u64>,
    readers: u64,
    refreshing: bool,
}

pub(super) fn clear(state: &mut State) {
    state.platform = Reading { readers: state.platform.readers, ..Reading::default() };
    let shown = &mut state.shown;
    let had = !shown.platforms.is_empty() || !shown.container_platforms.is_empty();
    shown.platforms.clear();
    shown.container_platforms.clear();
    if had {
        state.say(Change::Platforms);
    }
}

fn settled(state: &State, container: &ContainerSummary) -> bool {
    container.own_platform().is_some()
        || state.shown.container_platforms.contains_key(&container.id)
}

fn engine_platform(state: &State) -> Option<Platform> {
    state.shown.info.as_ref().and_then(|it| it.platform())
}

/// The containers not yet settled whose image was read since the last image
/// event: kept to what it said. The gone forgotten.
pub(super) fn pin(state: &mut State) {
    let mut next = state.shown.container_platforms.clone();
    for container in &state.shown.containers {
        if container.own_platform().is_some() || next.contains_key(&container.id) {
            continue;
        }
        let Some(image) = &container.image_id else { continue };
        if !state.platform.fresh.contains(image) {
            continue;
        }
        if let Some(platform) = state.shown.platforms.get(image) {
            next.insert(container.id.clone(), platform.clone());
        }
    }
    let listed: BTreeSet<&String> = state.shown.containers.iter().map(|it| &it.id).collect();
    next.retain(|id, _| listed.contains(id));
    if next != state.shown.container_platforms {
        state.shown.container_platforms = next;
        state.say(Change::Platforms);
    }
}

/// What was read for `ids`: a miss removes what was known, an image gone
/// since. The containers made from them are kept to it, unless an image
/// event came while they were read.
fn merge(
    state: &mut State,
    found: &BTreeMap<String, Platform>,
    ids: &BTreeSet<String>,
    generation: u64,
) {
    let mut next = state.shown.platforms.clone();
    for id in ids {
        match found.get(id) {
            Some(platform) => next.insert(id.clone(), platform.clone()),
            None => next.remove(id),
        };
    }
    if next != state.shown.platforms {
        state.shown.platforms = next;
        state.say(Change::Platforms);
    }
    if generation != state.platform.image_generation {
        return;
    }
    state.platform.fresh.extend(ids.iter().cloned());
    pin(state);
}

/// A reader: what waits, read till nothing does, for the engine it began
/// on. `delay`: a screen's rows asked for together first.
fn spawn_reader(inner: &Arc<Inner>, state: &mut State, delay: Duration) -> u64 {
    state.platform.readers += 1;
    let number = state.platform.readers;
    state.platform.reader = Some(number);
    let engine_number = state.engine_number;
    let inner = inner.clone();
    thread::spawn(move || {
        thread::sleep(delay);
        read_waiting(&inner, number, engine_number);
        inner.wake.notify_all();
    });
    number
}

fn read_waiting(inner: &Inner, number: u64, engine_number: u64) {
    loop {
        let (engine, ids, generation) = {
            let mut state = inner.lock();
            if state.platform.reader != Some(number) {
                return;
            }
            let engine = state.engine.clone().filter(|_| state.engine_number == engine_number);
            let Some(engine) = engine.filter(|_| !state.platform.waiting.is_empty()) else {
                state.platform.reader = None;
                return;
            };
            let ids = std::mem::take(&mut state.platform.waiting);
            state.platform.in_flight.extend(ids.iter().cloned());
            (engine, ids, state.platform.image_generation)
        };
        let listed: Vec<String> = ids.iter().cloned().collect();
        let found = block_on(engine.platforms_of_images(&listed));
        let mut state = inner.lock();
        // Cleared: the sets emptied, the engine gone.
        if state.platform.reader != Some(number) || state.engine_number != engine_number {
            return;
        }
        for id in &ids {
            state.platform.in_flight.remove(id);
        }
        merge(&mut state, &found, &ids, generation);
    }
}

/// An image event: in the containerd image store an ID is the image's
/// index, and a pull can add a platform to it. What was read is no longer
/// fresh, at once; what shows asks again once a burst (a prune removes
/// dozens). No epoch when nothing was asked.
pub(super) fn image_changed(inner: &Arc<Inner>, generation: u64) {
    let mut state = inner.lock();
    let asked = !state.shown.platforms.is_empty() || !state.platform.asked.is_empty();
    let reading = &mut state.platform;
    reading.image_generation += 1;
    reading.fresh.clear();
    // Those waiting are read after it.
    reading.asked = reading.waiting.clone();
    if !asked || reading.refreshing {
        return;
    }
    reading.refreshing = true;
    drop(state);
    let inner = inner.clone();
    thread::spawn(move || {
        if !inner.wait(SETTLE, |state| state.generation == generation) {
            return;
        }
        let mut state = inner.lock();
        if !state.platform.refreshing {
            return;
        }
        state.platform.refreshing = false;
        state.shown.platform_epoch += 1;
        state.say(Change::Platforms);
    });
}

impl DockerModel {
    /// What the engine runs on: `/info`'s, read once a connection.
    pub fn engine_platform(&self) -> Option<Platform> {
        engine_platform(&self.inner().lock())
    }

    /// What a container runs: what it says itself (API 1.48), what its image
    /// said when first read for it, else what its image says now.
    pub fn platform_of(&self, container: &ContainerSummary) -> Option<Platform> {
        let state = self.inner().lock();
        container
            .own_platform()
            .or_else(|| state.shown.container_platforms.get(&container.id).cloned())
            .or_else(|| {
                container.image_id.as_ref().and_then(|it| state.shown.platforms.get(it).cloned())
            })
    }

    /// What a view asking for an image's platform keys its read by: the
    /// epoch in it asks again after an image event.
    pub fn platform_key(&self, image_id: Option<&str>) -> String {
        format!("{}#{}", image_id.unwrap_or(""), self.inner().lock().shown.platform_epoch)
    }

    /// A container's: the epoch's only until it is settled.
    pub fn platform_key_of(&self, container: &ContainerSummary) -> String {
        if settled(&self.inner().lock(), container) {
            return container.id.clone();
        }
        self.platform_key(container.image_id.as_deref())
    }

    /// A row or a detail shows the container: its image's platform is read,
    /// unless it is settled.
    pub fn want_platform_of(&self, container: &ContainerSummary) {
        if settled(&self.inner().lock(), container) {
            return;
        }
        self.want_platform(container.image_id.as_deref());
    }

    /// A row or a detail shows the image: its platform is read, with the
    /// others asked for meanwhile (a screen's rows appear together), unless
    /// it was since the last image event.
    pub fn want_platform(&self, image_id: Option<&str>) {
        let Some(id) = image_id.filter(|it| !it.is_empty()) else { return };
        let mut state = self.inner().lock();
        if state.engine.is_none()
            || engine_platform(&state).is_none()
            || !state.platform.asked.insert(id.to_owned())
        {
            return;
        }
        state.platform.waiting.insert(id.to_owned());
        if state.platform.reader.is_none() {
            spawn_reader(self.inner(), &mut state, GATHER);
        }
    }

    /// The platforms of `ids`, read where they weren't since the last image
    /// event — an agent asking waits for them (blocking), and for a view's
    /// read of them on its way. Misses aren't asked again till the next
    /// event.
    pub fn read_platforms(&self, ids: &[String]) -> BTreeMap<String, Platform> {
        let wanted: BTreeSet<String> = ids.iter().filter(|it| !it.is_empty()).cloned().collect();
        let inner = self.inner();
        {
            let mut state = inner.lock();
            if state.engine.is_none() || engine_platform(&state).is_none() {
                return BTreeMap::new();
            }
            for id in &wanted {
                if state.platform.asked.insert(id.clone()) {
                    state.platform.waiting.insert(id.clone());
                }
            }
        }
        let mut awaited = None;
        loop {
            let reader = {
                let mut state = inner.lock();
                let pending = |set: &BTreeSet<String>| !set.is_disjoint(&wanted);
                if !pending(&state.platform.waiting) && !pending(&state.platform.in_flight) {
                    break;
                }
                let reader = match state.platform.reader {
                    Some(reader) => reader,
                    None => spawn_reader(inner, &mut state, Duration::ZERO),
                };
                // The same read again: it ended without them (the engine
                // went).
                if awaited == Some(reader) {
                    break;
                }
                reader
            };
            awaited = Some(reader);
            let mut guard = inner.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            while guard.platform.reader == Some(reader) {
                guard = inner.wake.wait(guard).unwrap_or_else(std::sync::PoisonError::into_inner);
            }
        }
        let state = inner.lock();
        state
            .shown
            .platforms
            .iter()
            .filter(|(id, _)| wanted.contains(*id))
            .map(|(id, it)| (id.clone(), it.clone()))
            .collect()
    }

    /// What `containers` run, read where it isn't settled: an agent waits.
    pub fn read_platforms_for(&self, containers: &[ContainerSummary]) {
        let ids: Vec<String> = {
            let state = self.inner().lock();
            containers
                .iter()
                .filter(|it| !settled(&state, it))
                .filter_map(|it| it.image_id.clone())
                .collect()
        };
        self.read_platforms(&ids);
    }

    /// An image that runs emulated here; None when it runs natively or
    /// isn't known yet.
    pub fn emulation_of_image(&self, image_id: Option<&str>) -> Option<Emulation> {
        let state = self.inner().lock();
        let image = image_id.and_then(|it| state.shown.platforms.get(it));
        Emulation::new(image, engine_platform(&state).as_ref())
    }

    /// A container that runs emulated: by what it runs
    /// ([`DockerModel::platform_of`]), not by what its image's index offers
    /// now.
    pub fn emulation_of(&self, container: &ContainerSummary) -> Option<Emulation> {
        let platform = self.platform_of(container);
        Emulation::new(platform.as_ref(), self.engine_platform().as_ref())
    }
}
