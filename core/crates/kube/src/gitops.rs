//! What Argo CD and Flux deploy, asked of a cluster: their objects, those that only carry
//! their marks, and the objects of one app.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use overterm_kube_gitops::minute::{Minute, Minutes};
use overterm_kube_gitops::objects::Objects;
use overterm_kube_gitops::opened::Opened;
use overterm_kube_gitops::reads::Reads;
use overterm_kube_gitops::workload::Workload;
use overterm_kube_rows::wire::{Heard, Now, Request, Step};

use crate::Clock;
use crate::client::{Asks, Client, Kept, keep};

impl Asks for Objects {
    fn next(&mut self, now: Now) -> Option<Step> {
        self.next(now)
    }

    fn heard(&mut self, request: Request, heard: Heard, now: Now) {
        self.heard(request, heard, now);
    }

    fn wakes(&self) -> Option<Duration> {
        self.wakes()
    }
}

/// The marked objects that are asked for one by one, within the minute that all who ask this
/// cluster for them share.
pub struct Marked {
    pub reads: Reads,
    minutes: Arc<Mutex<Minutes<String>>>,
    context: String,
    clock: Arc<dyn Clock>,
}

impl Marked {
    /// Whether somebody looks at the apps.
    pub fn look(&mut self, is_looked_at: bool) {
        self.within(|reads, minute, now| reads.look(is_looked_at, minute, now));
    }

    fn within<R>(&mut self, with: impl FnOnce(&mut Reads, &mut Minute, Now) -> R) -> R {
        let now = self.clock.now();
        let mut minutes = self.minutes.lock().unwrap_or_else(PoisonError::into_inner);
        with(&mut self.reads, minutes.of(self.context.clone(), now.since), now)
    }
}

/// What was asked for has a place in the minute, which nobody else would give back.
impl Drop for Marked {
    fn drop(&mut self) {
        self.look(false);
    }
}

impl Asks for Marked {
    fn next(&mut self, now: Now) -> Option<Step> {
        self.within(|reads, minute, _| reads.next(minute, now))
    }

    fn heard(&mut self, request: Request, heard: Heard, now: Now) {
        self.within(|reads, minute, _| reads.heard(request, heard, minute, now));
    }

    fn wakes(&self) -> Option<Duration> {
        let now = self.clock.now();
        let mut minutes = self.minutes.lock().unwrap_or_else(PoisonError::into_inner);
        self.reads.wakes(minutes.of(self.context.clone(), now.since), now)
    }
}

/// The page of an app that only marks tell of, with the objects it read, for whoever shows
/// the same ones.
pub struct OpenApp {
    pub opened: Opened,
    came: Vec<(Workload, Now)>,
}

impl OpenApp {
    /// Those that were read since this was last asked, and when each was asked for.
    pub fn came(&mut self) -> Vec<(Workload, Now)> {
        std::mem::take(&mut self.came)
    }
}

impl Asks for OpenApp {
    fn next(&mut self, now: Now) -> Option<Step> {
        self.opened.next(now)
    }

    fn heard(&mut self, request: Request, heard: Heard, now: Now) {
        self.came.extend(self.opened.heard(request, heard, now));
    }

    fn wakes(&self) -> Option<Duration> {
        self.opened.wakes()
    }
}

impl Client {
    /// Argo CD's and Flux's objects themselves.
    pub fn gitops(
        &self,
        objects: Objects,
        tells: impl Fn() + Send + Sync + 'static,
    ) -> (Kept<Objects>, impl Future<Output = ()> + Send + 'static) {
        keep(&self.ways, &self.context, None, self.whose, objects, tells, None)
    }

    /// Objects that carry Argo CD's marks, where it has no Application here.
    pub fn marked(
        &self,
        reads: Reads,
        tells: impl Fn() + Send + Sync + 'static,
    ) -> (Kept<Marked>, impl Future<Output = ()> + Send + 'static) {
        let (minutes, clock) = (self.ways.minutes(), self.ways.clock());
        let marked = Marked { reads, minutes, context: self.context.name.clone(), clock };
        keep(&self.ways, &self.context, None, self.whose, marked, tells, None)
    }

    /// The objects of one app, and what is under them.
    pub fn app(
        &self,
        opened: Opened,
        tells: impl Fn() + Send + Sync + 'static,
    ) -> (Kept<OpenApp>, impl Future<Output = ()> + Send + 'static) {
        let app = OpenApp { opened, came: Vec::new() };
        keep(&self.ways, &self.context, None, self.whose, app, tells, None)
    }
}
