//! What is in a state. What a person has read a moment ago answers first; otherwise an
//! agent has its own reading, of a state that is a file of its checkout and of no other.

use overterm_bridge::{Call, ToolError};
use overterm_terraform::agent::{self, ForAgent, MOST_LINES};
use overterm_terraform::said::escaped;
use overterm_terraform::state::{Listed, State};
use overterm_terraform_run::Refused;
use overterm_terraform_run::session::brings_another;

use crate::Agents;
use crate::places::{At, Here};
use crate::plan::{STATE_IS_NEW, age_said};

struct Read {
    listed: Listed,
    state: Option<ForAgent<State>>,
    /// Where it is from.
    note: String,
}

impl Agents {
    pub(crate) fn addresses(&self, call: &Call) -> Result<String, ToolError> {
        let here = self.here(call)?;
        let at = self.root(call, &here, "tf_state_list")?;
        let read = self.read(call, &here, &at, false)?;
        let addresses = read.listed.addresses.iter().map(String::as_str);
        let mut said =
            format!("{}\n{}", read.note, agent::addresses(&at.title(), addresses, MOST_LINES));
        if read.listed.others > 0 {
            said.push_str(&format!("\n… and {} lines that are no address", read.listed.others));
        }
        Ok(said)
    }

    pub(crate) fn object(&self, call: &Call) -> Result<String, ToolError> {
        let address = call.needs_text("address")?.trim();
        let here = self.here(call)?;
        let at = self.root(call, &here, "tf_state_show")?;
        if let Some(why) = at.production() {
            return Ok(format!(
                "{why}: tf_state_show is off there. tf_state_list and tf_outputs read it; its \
                 objects are the person's to look at, in Overterm's Terraform panel (State)."
            ));
        }
        let read = self.read(call, &here, &at, true)?;
        let object =
            read.state.as_ref().and_then(|state| agent::resource(state, address, &at.title()));
        if let Some(object) = object {
            return Ok(format!("{}\n{object}", read.note));
        }
        let addresses = read.listed.addresses.iter().map(String::as_str);
        let near: Vec<_> = agent::near(addresses, address).map(escaped).collect();
        let near =
            if near.is_empty() { String::new() } else { format!(" Close: {}", near.join(", ")) };
        Ok(format!("{} isn't in the state of {}.{near}", escaped(address), at.name()))
    }

    pub(crate) fn outputs(&self, call: &Call) -> Result<String, ToolError> {
        let here = self.here(call)?;
        let at = self.root(call, &here, "tf_outputs")?;
        let read = self.read(call, &here, &at, true)?;
        let outputs = read.state.as_ref().map(|state| agent::outputs(state, &at.title()));
        Ok(format!("{}\n{}", read.note, outputs.unwrap_or_default()))
    }

    fn read(
        &self,
        call: &Call,
        here: &Here,
        at: &At,
        wants_values: bool,
    ) -> Result<Read, ToolError> {
        let refused = |why: String| ToolError::refused(format!("{}: {why}", at.name()));
        let kept = self.session.state(&here.place(at), STATE_IS_NEW);
        if let Some((contents, age)) = kept
            && (!wants_values || contents.state.is_some())
        {
            return Ok(Read {
                listed: contents.listed.clone(),
                state: contents.state.as_ref().map(State::for_agent),
                note: format!("(From the state the person read in Overterm {}.)", age_said(age)),
            });
        }
        // Before a terraform is looked for: nothing runs where nothing may be read.
        if !here.checkout.keeps_state(&at.root, &at.folder) {
            return Err(refused(format!(
                "its state is {}, which an agent's read never reaches: to read it is to use what \
                 its settings hold, credentials too. Ask the person to open State in Overterm's \
                 Terraform panel: tf_ tools then answer from what they read, for 15 minutes.",
                at.backend()
            )));
        }
        if wants_values && let Some(why) = self.may_start(call, here, at)? {
            return Err(refused(format!(
                "reading its state's values starts its providers, and {why}. Ask the person to \
                 open State in Overterm's Terraform panel — tf_ tools then answer from what they \
                 read — or to run terraform init there."
            )));
        }
        let terraform = self.terraform(call, here, &at.path)?;
        let state = terraform.state_for_agent(&at.root, &here.checkout);
        let state = state.map_err(|why: Refused| refused(format!("{why}.")))?;
        let listed = call.wait(state.addresses())?;
        let listed = listed.map_err(|why| refused(format!("{why}.")))?;
        // Finding terraform and reading the addresses may have taken long.
        if wants_values && self.foreign(call, here, at, false).is_some() {
            return Err(refused(format!("{}.", brings_another("call again"))));
        }
        let values = match wants_values {
            true => Some(call.wait(state.values())?.map_err(|why| refused(format!("{why}.")))?),
            false => None,
        };
        let note = "(Read now from its local state, by the agent's own read.)".to_owned();
        Ok(Read { listed, state: values, note })
    }
}
