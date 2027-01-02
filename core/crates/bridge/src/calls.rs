//! The calls that run now, so that one can be given up.

use std::sync::{Arc, Mutex};

use serde_json::Value;

use crate::approvals::{Asker, Kind, NoYes, Question, Yes};
use crate::asker;
use crate::core::Core;
use crate::lock;
use crate::stop::Stop;

/// How many run at once: of one pane, and in all.
const OF_A_PANE: usize = 32;
const IN_ALL: usize = 256;

/// One call, from when it was read to its answer.
pub(crate) struct Running {
    pub(crate) core: Arc<Core>,
    pub(crate) pane: String,
    session: Option<String>,
    /// The id its agent gave it, by which the agent gives it up.
    id: Value,
    pub(crate) by_command: bool,
    pub(crate) stop: Stop,
    /// Its line in the log.
    pub(crate) logged: u64,
}

impl Running {
    pub(crate) fn new(
        core: Arc<Core>,
        (pane, session): (&str, Option<&str>),
        id: &Value,
        by_command: bool,
        stop: Stop,
        logged: u64,
    ) -> Self {
        let session = session.map(str::to_owned);
        Self { core, pane: pane.to_owned(), session, id: id.clone(), by_command, stop, logged }
    }

    /// Asks a person, on this thread.
    pub(crate) fn ask(&self, tool: &'static str, question: Question) -> Result<Yes, NoYes> {
        let (core, pane) = (&self.core, &self.pane);
        core.log.asked(pane, self.logged);
        core.host.calls_changed(pane);
        let answer = core.approvals.ask(self.asker(tool), question);
        core.log.answered(pane, self.logged, answer.as_ref().err().map(|no| no.why));
        core.host.calls_changed(pane);
        answer
    }

    pub(crate) fn asker(&self, tool: &'static str) -> Asker<'_> {
        let who = self.core.host.who(&self.pane);
        let line = asker::line(who.as_ref(), self.by_command);
        Asker { pane: &self.pane, tool, line, stop: &self.stop }
    }

    pub(crate) fn waiting(&self, kind: Kind) -> usize {
        let waiting = self.core.approvals.waiting();
        waiting.iter().filter(|one| one.pane == self.pane && one.question.kind == kind).count()
    }
}

#[derive(Default)]
pub(crate) struct Calls(Mutex<Vec<Arc<Running>>>);

impl Calls {
    /// Takes it in, until what is returned is dropped. `None`: as many run as
    /// may.
    pub(crate) fn begin(&self, call: Running) -> Option<Entered<'_>> {
        let mut calls = lock(&self.0);
        let own = calls.iter().filter(|other| other.pane == call.pane).count();
        if calls.len() >= IN_ALL || own >= OF_A_PANE {
            return None;
        }
        let call = Arc::new(call);
        calls.push(call.clone());
        Some(Entered { calls: self, call })
    }

    /// `notifications/cancelled` for `id`. One that names no session may mean
    /// several: then it is nobody's, for what is another's isn't ended.
    pub(crate) fn give_up(&self, pane: &str, session: Option<&str>, id: &Value) {
        let mut own: Vec<_> = {
            let calls = lock(&self.0);
            let is_meant = |call: &&Arc<Running>| {
                call.pane == pane && call.session.as_deref() == session && call.id == *id
            };
            calls.iter().filter(is_meant).cloned().collect()
        };
        if own.len() == 1
            && let Some(call) = own.pop()
        {
            call.stop.press();
        }
    }

    /// Every call of `pane`, or of all of them.
    pub(crate) fn give_up_all(&self, pane: Option<&str>) {
        let is_meant = |call: &&Arc<Running>| pane.is_none_or(|pane| call.pane == pane);
        let own: Vec<_> = lock(&self.0).iter().filter(is_meant).cloned().collect();
        for call in own {
            call.stop.press();
        }
    }
}

pub(crate) struct Entered<'a> {
    calls: &'a Calls,
    pub(crate) call: Arc<Running>,
}

impl Drop for Entered<'_> {
    fn drop(&mut self) {
        lock(&self.calls.0).retain(|other| !Arc::ptr_eq(other, &self.call));
    }
}
