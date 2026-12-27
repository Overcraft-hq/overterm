//! A feature's tools called without a server, for the feature's own tests.

use std::sync::{Arc, OnceLock, Weak};

use serde_json::Value;

use crate::approvals::{Reply, Request};
use crate::asker::Who;
use crate::bridge::{Bridge, Host};
use crate::core::Core;
use crate::feature::{Feature, Registry, RegistryError};
use crate::protocol::Message;
use crate::stop::Stop;

/// Features as one agent has them, in a tab called `trial`. A call takes the way
/// of any other: it is asked about where it would be, and its answer is masked.
///
/// ```
/// use overterm_bridge::{Answer, Feature, Reply, Tool, Trial};
/// use serde_json::json;
///
/// let hello = Tool::reads("say_hello", "Says it.", json!({"type": "object", "properties": {}}),
///     |_| Ok(Answer::text("hello")));
/// let feature = Feature::new("Hello", || true, "Hello is off.").tool(hello);
/// let trial = Trial::new(vec![feature], |_question| Reply::No).unwrap();
/// assert_eq!(trial.call("say_hello", json!({})), Ok("hello".into()));
/// ```
pub struct Trial(Arc<Core>);

impl Trial {
    /// `answers` is the person.
    pub fn new(
        features: Vec<Feature>,
        answers: impl Fn(&Request) -> Reply + Send + Sync + 'static,
    ) -> Result<Self, RegistryError> {
        let registry = Registry::new(features)?;
        let person = Arc::new(Person { answers: Box::new(answers), core: OnceLock::new() });
        let core = Arc::new(Core::new(registry, person.clone(), "0".into(), Bridge::WAITS));
        let _ = person.core.set(Arc::downgrade(&core));
        // It only has to be there: nobody knocks.
        let _ = core.panes.enter("trial", Vec::new(), false);
        Ok(Self(core))
    }

    #[cfg(test)]
    pub(crate) fn core(&self) -> &Arc<Core> {
        &self.0
    }

    /// The text of the answer, or that of its error.
    pub fn call(&self, tool: &str, arguments: Value) -> Result<String, String> {
        let said = self.answer(tool, arguments);
        if let Some(why) = said["error"]["message"].as_str() {
            return Err(why.to_owned());
        }
        let parts = said["result"]["content"].as_array().into_iter().flatten();
        let texts: Vec<_> = parts.filter_map(|part| part["text"].as_str()).collect();
        let text = texts.join("\n");
        if said["result"]["isError"] == true { Err(text) } else { Ok(text) }
    }

    /// The whole answer, as the protocol has it.
    pub fn answer(&self, tool: &str, arguments: Value) -> Value {
        let params = [("name".to_owned(), tool.into()), ("arguments".to_owned(), arguments)];
        let params = params.into_iter().collect();
        let asks = Message::Asks { id: 1.into(), method: "tools/call".into(), params };
        self.0.answer("trial", None, asks, &Stop::default()).body.unwrap_or_default()
    }
}

struct Person {
    answers: Box<dyn Fn(&Request) -> Reply + Send + Sync>,
    core: OnceLock<Weak<Core>>,
}

impl Host for Person {
    fn who(&self, _pane: &str) -> Option<Who> {
        Some(Who { tab: "trial".into(), ..Who::default() })
    }

    fn always_allowed(&self) -> Vec<String> {
        Vec::new()
    }

    fn allow_always(&self, _tool: &str) {}

    fn questions_changed(&self) {
        let Some(core) = self.core.get().and_then(Weak::upgrade) else { return };
        for request in core.approvals.waiting() {
            let reply = (self.answers)(&request);
            // What isn't taken would wait for ten minutes.
            if core.approvals.answer(request.id, &reply).is_err() {
                let _ = core.approvals.answer(request.id, &Reply::No);
            }
        }
    }
}
