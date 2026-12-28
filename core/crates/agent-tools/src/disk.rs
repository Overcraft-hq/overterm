//! What an agent may ask of Disk: how much room there is, what in its own checkout takes
//! it, how large its repository's worktrees are. The answers are `overterm-disk`'s.
//!
//! One tool changes something: `disk_trash` moves what its checkout has built to the trash.
//! The person is asked each time, and no yes counts for the next one.

use std::path::PathBuf;
use std::sync::Arc;

use overterm_bridge::{Answer, Call, Feature, Plan, Question, Tool, ToolError};
use overterm_disk::system::{Computer, Files as _};
use overterm_disk::tools::{self, Agents, Asked, Caller, Request};

use crate::worded;

const TRASH: &str = "disk_trash";
const OFF: &str = "Disk is off in Overterm's settings (Settings ▸ Disk).";

/// Where the agent of a pane works.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Place {
    /// The checkout that its tab is in, as the window calls it.
    pub checkout: Option<PathBuf>,
    /// What is said of commands there that failed for want of room.
    pub note: Option<String>,
}

/// The tools. `place` is asked at every call, on a thread that may wait;
/// `None`: no window has that pane. `on`: the settings `disk.enabled` and
/// `disk.agentAccess`.
pub fn feature(
    agents: Arc<Agents>,
    place: impl Fn(&str) -> Option<Place> + Send + Sync + 'static,
    on: impl Fn() -> bool + Send + Sync + 'static,
) -> Feature {
    let may_move = agents.may_move();
    let feature = Feature::new("Disk", on, OFF).instructions(tools::instructions(may_move));
    let place = Arc::new(place);
    worded(tools::list(may_move)).fold(feature, |feature, (name, description, schema)| {
        let (agents, place) = (agents.clone(), place.clone());
        feature.tool(if name == TRASH {
            Tool::destroys(name, description, schema, move |call| moves(&agents, &*place, call))
        } else {
            Tool::reads(name, description, schema, move |call| reads(&agents, &*place, name, call))
        })
    })
}

fn reads(
    agents: &Agents,
    place: impl Fn(&str) -> Option<Place>,
    name: &str,
    call: &Call,
) -> Result<Answer, ToolError> {
    let request = Request::read(name, &call.arguments().clone().into());
    let Request::Read(about) = request.map_err(ToolError::arguments)? else {
        return Err(ToolError::refused(OFF));
    };
    let answer = match place(call.pane()) {
        Some(place) => as_caller(&place, call, |caller| agents.answer(&about, caller)),
        None => agents.for_no_pane(),
    };
    Ok(told(&answer))
}

/// Looks at the folders, and asks for those that may go. Each is looked at again after the
/// yes, just before it goes.
fn moves(
    agents: &Arc<Agents>,
    place: impl Fn(&str) -> Option<Place>,
    call: &Call,
) -> Result<Plan, ToolError> {
    let request = Request::read(TRASH, &call.arguments().clone().into());
    let Request::Move(folders) = request.map_err(ToolError::arguments)? else {
        return Err(ToolError::refused(OFF));
    };
    let asked = match place(call.pane()) {
        Some(place) => as_caller(&place, call, |caller| agents.ask_to_move(&folders, caller, true)),
        None => Err(agents.for_no_pane()),
    };
    Ok(match asked {
        Ok(asked) => {
            let agents = agents.clone();
            Plan::ask(question(&asked), move |_, _| Ok(told(&agents.go(asked))))
        }
        Err(answer) => Plan::only_reads(move |_| Ok(told(&answer))),
    })
}

/// Readings know a checkout by where it really is. One that is gone is none.
fn as_caller<T>(place: &Place, call: &Call, then: impl FnOnce(&Caller) -> T) -> T {
    let checkout = place.checkout.as_deref().and_then(|it| Computer.real(it).ok());
    let (checkout, note) = (checkout.as_deref(), place.note.as_deref());
    then(&Caller { pane: call.pane(), checkout, note })
}

fn question(asked: &Asked) -> Question {
    let it = asked.question();
    let mut question = Question::new(&*it.title, &*it.detail, &*it.button);
    question.scope = Some(it.scope.clone());
    question.typed_name = it.typed.clone();
    question
}

fn told(answer: &tools::Answer) -> Answer {
    match answer.is_error() {
        true => Answer::error(answer.text()),
        false => Answer::text(answer.text()),
    }
}
