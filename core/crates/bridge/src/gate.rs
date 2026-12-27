//! The question of a tool that acts on what the person watches: a click on a
//! page, a tap on a simulator. It comes often, so a yes may stand for the calls
//! after it.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, mpsc};

use overterm_settings::schema;

use crate::approvals::{GIVEN_UP, NoYes, Question, Why, Yes};
use crate::bridge::Host;
use crate::calls::Running;
use crate::lock;

/// The setting that Always Allow writes.
const SETTING: &str = "agents.alwaysAllowedTools";

const ONCE: &str = "Allow";
const SESSION: &str = "Allow for This Session";
const ALWAYS: &str = "Always Allow";

/// What a tool does, where one yes may stand for its next calls too.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Act {
    /// After "Let the agent": `click on the page`.
    pub doing: String,
    /// What this call does: `click “Save”`.
    pub what: String,
    /// Where: the page's address.
    pub place: Option<String>,
}

/// The tools that the setting takes: only they are offered more than one call.
fn grantable(tool: &str) -> bool {
    let spec = schema::spec(SETTING).and_then(|spec| spec.allowed_items);
    spec.is_some_and(|tools| tools.contains(&tool))
}

pub(crate) fn question(tool: &str, act: &Act) -> Question {
    let mut detail = format!("{tool}: {}", act.what);
    if let Some(place) = &act.place {
        detail += &format!("\non {place}");
    }
    let mut question = Question::new(format!("Let the agent {}?", act.doing), detail, ONCE);
    question.cancel = "Deny".into();
    if grantable(tool) {
        question.detail += &format!(
            "\n\n{ONCE}: this call only. {SESSION}: every {tool} from this pane's agent until Overterm quits. {ALWAYS}: every {tool} from any agent, kept in Settings ▸ Agents ({SETTING}) until you remove it."
        );
        question.choices = vec![SESSION.into(), ALWAYS.into()];
    }
    question
}

/// What a call hears that waited for another's question.
#[derive(Clone)]
enum Heard {
    /// It wasn't this one's answer, or there is a grant now: look again.
    Again,
    No(NoYes),
}

type Key = (String, &'static str);

#[derive(Default)]
struct State {
    /// What each pane was allowed until the app quits. In memory alone.
    grants: HashMap<String, HashSet<&'static str>>,
    /// The questions that are open, and who waits for each.
    open: HashMap<Key, Vec<mpsc::Sender<Heard>>>,
}

pub(crate) struct Gate {
    host: Arc<dyn Host>,
    state: Mutex<State>,
}

impl Gate {
    pub(crate) fn new(host: Arc<dyn Host>) -> Self {
        Self { host, state: Mutex::default() }
    }

    pub(crate) fn forget(&self, pane: &str) {
        lock(&self.state).grants.remove(pane);
    }

    /// A yes that was given before, or one asked for now. One question a tool
    /// and pane: who comes while it is open waits for its answer.
    pub(crate) fn ask(
        &self,
        running: &Running,
        tool: &'static str,
        act: &Act,
    ) -> Result<Yes, NoYes> {
        let pane = &running.pane;
        let key = (pane.clone(), tool);
        loop {
            if grantable(tool) && self.host.always_allowed().iter().any(|name| name == tool) {
                return Ok(Yes::new(None));
            }
            let waits = {
                let mut state = lock(&self.state);
                if state.grants.get(pane).is_some_and(|tools| tools.contains(tool)) {
                    return Ok(Yes::new(None));
                }
                match state.open.get_mut(&key) {
                    Some(waiting) => {
                        let (tell, told) = mpsc::channel();
                        waiting.push(tell.clone());
                        Some((tell, told))
                    }
                    None => {
                        state.open.insert(key.clone(), Vec::new());
                        None
                    }
                }
            };
            if let Some((tell, told)) = waits {
                let given_up = NoYes { why: Why::GivenUp, said: GIVEN_UP.into() };
                let _hook = running.stop.on_press(move || {
                    let _ = tell.send(Heard::No(given_up));
                });
                match told.recv() {
                    Ok(Heard::No(no)) => return Err(no),
                    Ok(Heard::Again) | Err(_) => continue,
                }
            }
            // Whatever happens, who waits hears of it.
            let mut open = Open { gate: self, key, heard: Heard::Again };
            let answer = running.ask(tool, question(tool, act));
            match &answer {
                Ok(yes) => self.grant(yes, pane, tool),
                // It was given up by its own agent's call: the next one asks.
                Err(no) if no.why == Why::GivenUp => {}
                Err(no) => open.heard = Heard::No(no.clone()),
            }
            return answer;
        }
    }

    fn grant(&self, yes: &Yes, pane: &str, tool: &'static str) {
        let Some(choice) = yes.choice() else { return };
        // The session's too: a settings file that can't be written takes no
        // yes away that was given.
        lock(&self.state).grants.entry(pane.to_owned()).or_default().insert(tool);
        if choice == 1 {
            self.host.allow_always(tool);
        }
    }
}

struct Open<'a> {
    gate: &'a Gate,
    key: Key,
    heard: Heard,
}

impl Drop for Open<'_> {
    fn drop(&mut self) {
        let waiting = lock(&self.gate.state).open.remove(&self.key);
        for one in waiting.into_iter().flatten() {
            let _ = one.send(self.heard.clone());
        }
    }
}
