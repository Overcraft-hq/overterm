//! What an agent may ask of Activity: who holds a port, what of its own runs, what
//! its checkout left running, what is busy. The answers are `overterm-activity`'s; here
//! the computer is read for them, on the bridge's threads.

use std::sync::Arc;
use std::time::Duration;

use jiff::Timestamp;
use jiff::tz::TimeZone;
use overterm_activity::beside::Sources;
use overterm_activity::command::Masker;
use overterm_activity::context::Context;
use overterm_activity::page::{Beside, Census};
use overterm_activity::ports::{Others, expected};
use overterm_activity::sampler::Sampler;
use overterm_activity::snapshot::Snapshot;
use overterm_activity::text::ForAgents;
use overterm_activity::tools::{self, Caller, PortBlock, Request, Scene};
use overterm_bridge::{Answer, Call, Feature, Tool, ToolError};

use crate::worded;

const OFF: &str = "Activity is off in Overterm's settings (Settings ▸ Activity).";
const NOWHERE: &str = "The port_ and proc_ tools answer for the pane you run in, and this call came from none Overterm knows (a pane closed since).";
const NOT_READ: &str = "Overterm couldn't read the processes just now; ask again in a moment.";

/// What the computer is read with: the app's own, so that however often agents ask, it
/// is read no more often than for a page. Who asks is known by the panes and tabs of the
/// sampler's context, which the app has to keep as the windows are.
pub struct Activity {
    pub sampler: Sampler,
    pub sources: Arc<Sources>,
    pub masker: Arc<dyn Masker>,
    /// The person's folder: an answer says `~`.
    pub home: String,
    /// The ports that New Task reserved for its worktrees, as they are now.
    pub blocks: Arc<dyn Fn() -> Vec<PortBlock> + Send + Sync>,
    /// A test's app: it lists its own tabs alone.
    pub is_isolated: bool,
}

impl Activity {
    /// The tools that read. `on`: the settings `activity.enabled` and
    /// `activity.agentAccess`. `asks_others`: `activity.otherListeners`.
    pub fn feature(
        self,
        on: impl Fn() -> bool + Send + Sync + 'static,
        asks_others: impl Fn() -> bool + Send + Sync + 'static,
    ) -> Feature {
        let feature = Feature::new("Activity", on, OFF).instructions(tools::instructions(false));
        let all = Arc::new((self, asks_others));
        worded(tools::list(false)).fold(feature, |feature, (name, description, schema)| {
            let all = all.clone();
            feature.tool(Tool::reads(name, description, schema, move |call| {
                let (activity, asks_others) = &*all;
                activity.answers(name, call, asks_others)
            }))
        })
    }

    fn answers(
        &self,
        name: &str,
        call: &Call,
        asks_others: impl Fn() -> bool,
    ) -> Result<Answer, ToolError> {
        let words = ForAgents { masker: &*self.masker, home: &self.home };
        let request = Request::read(name, &call.arguments().clone().into())
            .map_err(|why| ToolError::arguments(tools::error(&why, words)))?;
        // Before the reading too: nothing is read for a pane that is gone.
        caller(call.pane(), &self.sampler.context()).ok_or_else(nowhere)?;
        let snapshot =
            self.sampler.census(Sampler::EVERY).ok_or_else(|| ToolError::refused(NOT_READ))?;
        let context = self.sampler.context();
        let caller = caller(call.pane(), &context).ok_or_else(nowhere)?;
        let others = self.others(request.asks_others(&snapshot) && asks_others(), &snapshot);
        let launchd = self.sources.launchd();
        let beside = Beside { containers: Vec::new(), launchd, others };
        // What was stopped from here isn't told apart in an answer.
        let census = Census::new(snapshot, context, Arc::default(), TimeZone::system(), None);
        let (census, beside, is_isolated) = (&census, &beside, self.is_isolated);
        let blocks = &(self.blocks)();
        let scene = Scene { caller: &caller, census, beside, blocks, words, is_isolated };
        // It is `None` for what stops something, and that isn't among these.
        let answer = scene.answer(&request).ok_or_else(|| ToolError::refused(NOT_READ))?;
        Ok(Answer::text(answer))
    }

    /// What others listen on, by an answer of the system's that is young enough.
    fn others(&self, is_wanted: bool, snapshot: &Snapshot) -> Others {
        const YOUNG: Duration = Sources::EVERY;
        let mine = expected(snapshot, None);
        let last = self.sources.others(is_wanted, &mine);
        let is_old = match &last {
            Others::Reading => true,
            Others::Asked { asked, .. } => {
                let age = Timestamp::now().duration_since(asked.at);
                !Duration::try_from(age).is_ok_and(|it| it <= YOUNG)
            }
            _ => false,
        };
        if !is_old {
            return last;
        }
        self.sources.ask_others(&mine);
        self.sources.others(is_wanted, &mine)
    }
}

fn nowhere() -> ToolError {
    ToolError::refused(NOWHERE)
}

fn caller(pane: &str, context: &Context) -> Option<Caller> {
    let pane = context.pane(pane)?;
    let checkout = context.tab(pane.tab)?.checkout.clone();
    Some(Caller { pane: pane.tag.clone(), tab: pane.tab, checkout })
}
