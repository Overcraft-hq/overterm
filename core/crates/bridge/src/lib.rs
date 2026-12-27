//! The server by which the agents in the app's terminals reach the app: a page
//! read, a container's log, a pod restarted.
//!
//! It speaks the Model Context Protocol over HTTP on 127.0.0.1 ([`Bridge`]).
//! Every pane has its own address and its own key, and the key opens that
//! address alone. It reaches the pane's agent through the pane's environment and
//! is in no file, no log and no error.
//!
//! The bridge has no tool of its own. A feature gives it some ([`Feature`]) from
//! its own crate:
//!
//! ```
//! use overterm_bridge::{Answer, Feature, Plan, Question, Tool, ToolError};
//! use serde_json::json;
//!
//! # fn restart(name: &str) -> Result<(), String> { Ok(()) }
//! let feature = Feature::new("Docker", || true, "Docker is off for agents.")
//!     .instructions("Docker, as the user's engine has it.")
//!     .tool(Tool::changes(
//!         "docker_restart",
//!         "Restart a container; the person is asked first.",
//!         json!({"type": "object", "properties": {"container": {"type": "string"}},
//!                "required": ["container"]}),
//!         |call| {
//!             let name = call.needs_text("container")?.to_owned();
//!             let question =
//!                 Question::new("Restart a container?", format!("docker restart {name}"), "Restart");
//!             Ok(Plan::ask(question, move |_, _| {
//!                 restart(&name).map_err(ToolError::refused)?;
//!                 Ok(Answer::text(format!("{name} was restarted.")))
//!             }))
//!         },
//!     ));
//! ```
//!
//! What a tool does to the world is said by how it is made, and with it whether
//! a person is asked. A tool that changes something has only a [`Plan`] to give:
//! the bridge asks, in one place for all of them, and runs the rest after a yes.
//! All that an agent reads is masked on its one way out.

mod aliases;
mod approvals;
mod asker;
mod bridge;
mod calls;
mod config;
mod core;
mod feature;
mod gate;
mod keys;
mod log;
mod panes;
mod protocol;
mod route;
mod server;
mod sessions;
mod stop;
mod tool;
mod trial;

#[cfg(test)]
mod tests;

use std::sync::{Mutex, MutexGuard, PoisonError};

pub use approvals::{AnswerError, Kind, NoYes, Question, Reply, Request, Why, Yes};
pub use asker::Who;
pub use bridge::{Bridge, BridgeError, Host, Options};
pub use config::{Container, PaneEnvironment, PaneError, PaneOptions};
pub use feature::{Feature, RegistryError};
pub use gate::Act;
pub use keys::NoKey;
pub use log::{Logged, Outcome};
pub use stop::OnPress;
pub use tool::{Answer, Call, Does, Plan, Tool, ToolError, UNASKED};
pub use trial::Trial;

/// The one way a text takes to an agent: no credential in it that can be told
/// for one, and no address that signs in.
fn mask(text: &str) -> String {
    let text = overterm_masking::scrub(text);
    let (text, _) = overterm_masking::tokens::mask_tokens(&text);
    overterm_masking::url::without_credentials(&text).into_owned()
}

/// What a panic left behind is still what it was: every change is whole before
/// its lock is let go.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
