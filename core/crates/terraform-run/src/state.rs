//! What is in a state. It is read through terraform: what `init` wrote down says where it
//! is, and only terraform knows how to sign in there. Nothing is written and no lock taken.

use overterm_platform::process::Exit;
use overterm_terraform::agent::ForAgent;
use overterm_terraform::backend::Workspaces;
use overterm_terraform::disk::{Checkout, Root};
use overterm_terraform::state::{Listed, State};

use crate::environment::Purpose;
use crate::line::Line;
use crate::run::{Error, Refused, Terraform, failed};

/// A root's state, for the person. Ask for the addresses first: they are there at once,
/// also where the values are too many or a provider is missing.
#[derive(Clone, Debug)]
pub struct Contents {
    terraform: Terraform,
    workspace: Option<String>,
    purpose: Purpose,
}

/// The same for an agent, which has no credential to read it with and gets less of it.
#[derive(Clone, Debug)]
pub struct ContentsForAgent(Contents);

impl Terraform {
    /// The state of `root`, which is what this folder says now. It is read with the
    /// person's credentials.
    pub async fn state(&self, root: &Root) -> Result<Contents, Refused> {
        let backend = root.backend();
        let is_hcps = backend.as_ref().is_some_and(|it| matches!(&*it.kind, "cloud" | "remote"));
        let has_one = backend.is_some_and(|it| matches!(it.workspaces, Workspaces::One(_)));
        let workspace = if is_hcps && has_one {
            // The settings name it, and HCP Terraform takes no other from anybody.
            if root.has_changed_since_init() {
                return Err(Refused::BackendChanged);
            }
            None
        } else {
            Some(self.workspace(root).await?.to_owned())
        };
        Ok(Contents { terraform: self.clone(), workspace, purpose: Purpose::Reaching })
    }

    /// The same for an agent that works in `checkout`: only a state that is a file of it.
    /// To reach any other is to use what the backend's settings hold, a password too, and
    /// what they say an agent may have written.
    pub fn state_for_agent(
        &self,
        root: &Root,
        checkout: &Checkout,
    ) -> Result<ContentsForAgent, Refused> {
        if root.has_changed_since_init() {
            return Err(Refused::BackendChanged);
        }
        let workspace = root.workspace.name().ok_or(Refused::OddWorkspace)?.to_owned();
        if !checkout.keeps_state(root, self.folder()) {
            return Err(Refused::NotForAgents);
        }
        if root.workspace.is_named() && !root.local_workspaces.contains(&workspace) {
            return Err(Refused::NoWorkspace(workspace));
        }
        let (terraform, workspace) = (self.clone(), Some(workspace));
        Ok(ContentsForAgent(Contents { terraform, workspace, purpose: Purpose::Reading }))
    }
}

impl Contents {
    /// What is in it, without any provider being started.
    pub async fn addresses(&self) -> Result<Listed, Error> {
        /// Terraform's words where nothing was ever applied.
        const NO_STATE: &str = "No state file was found!";
        let line = Line::Addresses(self.purpose);
        let ended = self.terraform.run(line, self.workspace.as_deref()).await?;
        match ended.exit {
            Exit::Code(0) => match str::from_utf8(&ended.stdout) {
                Ok(listed) => Ok(Listed::read(listed)),
                Err(_) => Err(Error::Unreadable(line.name())),
            },
            Exit::Code(1) if ended.stderr.trim_ascii().starts_with(NO_STATE.as_bytes()) => {
                Ok(Listed::default())
            }
            _ => Err(failed(line.name(), &ended)),
        }
    }

    /// All of it, masked as it is read. It starts the providers that `init` left there.
    pub async fn values(&self) -> Result<State, Error> {
        let line = Line::State(self.purpose);
        let ended = self.terraform.run(line, self.workspace.as_deref()).await?;
        match ended.exit {
            Exit::Code(0) => {
                State::read(&ended.stdout).map_err(|error| Error::Answer(line.name(), error))
            }
            _ => Err(failed(line.name(), &ended)),
        }
    }
}

impl ContentsForAgent {
    /// As [`Contents::addresses`].
    pub async fn addresses(&self) -> Result<Listed, Error> {
        self.0.addresses().await
    }

    /// All of it that an agent may read. **It starts the providers of the checkout**,
    /// outside whatever keeps the agent in: only where the lock file is the one that was
    /// committed, or an agent has its own program started by putting it there.
    pub async fn values(&self) -> Result<ForAgent<State>, Error> {
        Ok(self.0.values().await?.for_agent())
    }
}
