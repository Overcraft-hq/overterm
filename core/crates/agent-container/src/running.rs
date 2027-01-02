//! The containers on Docker's engine: made, woken, stopped, removed and swept. Each call
//! waits for the engine, so none is for the interface's own thread.

use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use futures::executor::block_on;
use http::Method;
use overterm_agents::isolation::System;
use overterm_docker::engine::{ContainerAction, DockerError, Engine};
use overterm_docker::models::EngineInfo;
use overterm_git::container as options;
use overterm_git::program::Git;
use serde::Deserialize;
use serde_json::Value;

use crate::network::Network;
use crate::offer::{self, Docker};
use crate::spec::{self, Limits, Spec, network_of};
use crate::store::{Record, leftovers};
use crate::{Checkout, Egress, Error, IMAGE, Store, checkout, egress};

/// One after the other: each reads the records, asks the engine and writes them again.
static ONE: Mutex<()> = Mutex::new(());

fn alone() -> MutexGuard<'static, ()> {
    ONE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the egress has to know of this run.
#[derive(Debug, Clone, Default)]
pub struct Around {
    /// `agents.containerAllowedHosts`.
    pub allowed: Vec<String>,
    /// The port of Overterm's server for agents.
    pub bridge: Option<u16>,
}

/// Why none is made where the engine lacks [`IMAGE`]: the person is offered its build.
pub const NO_IMAGE: &str = "The containers’ image isn’t built on this engine yet.";
/// Why none is made where nobody answers.
pub const SILENT: &str = "Docker Desktop doesn’t answer.";

/// An engine, and this app's containers on it.
pub struct Desk {
    pub engine: Engine,
    pub store: Store,
    /// [`crate::store::owner`].
    pub owner: String,
    pub home: String,
    pub system: System,
}

/// What was made so far of one that isn't whole yet.
#[derive(Default)]
struct Undo {
    containers: Vec<String>,
    network: Option<String>,
}

/// What is asked of a container for an agent.
pub struct Ask<'a> {
    pub folder: &'a Path,
    pub network: Network,
    pub task: &'a str,
    pub ports: Vec<u16>,
}

impl Desk {
    /// Whether one can be made there, asked now.
    pub fn docker(&self) -> Docker {
        match self.info() {
            Ok(Some(_)) => {}
            Ok(None) => return Docker::Silent,
            Err(why) => return Docker::Refused(why),
        }
        self.has_image().map_or(Docker::Silent, |has_image| Docker::Ready { has_image })
    }

    /// What the engine says of itself, where one may be made there; None: it is silent.
    fn info(&self) -> Result<Option<EngineInfo>, String> {
        let endpoint = self.engine.endpoint();
        let refused = offer::refusal(self.system).map(str::to_owned);
        // Not asked at all where the worktree can't be.
        if let Some(why) = refused.or_else(|| offer::remote_refusal(endpoint)) {
            return Err(why);
        }
        let Ok(info) = block_on(self.engine.info()) else { return Ok(None) };
        offer::engine_refusal(endpoint, &info).map_or(Ok(Some(info)), Err)
    }

    fn has_image(&self) -> Result<bool, DockerError> {
        let images = block_on(self.engine.images())?;
        Ok(images.iter().any(|it| it.tags().iter().any(|tag| tag == IMAGE)))
    }

    /// The container of the folder's worktree, running: the one that it has, else a new one.
    ///
    /// One with another network than was asked for isn't entered: the person would take an
    /// open one for one that is held.
    pub fn open(&self, git: &Git, ask: &Ask, around: &Around) -> Result<Record, Error> {
        let _alone = alone();
        let info = self.info().map_err(Error)?.ok_or_else(|| Error::new(SILENT))?;
        let checkout = Checkout::read(git, ask.folder)?;
        if let Some(record) = self.store.of(&checkout.worktree)? {
            if record.network() != ask.network {
                let has = record.network().label().to_lowercase();
                return Err(Error(format!(
                    "This worktree’s container has another network: {has}."
                )));
            }
            options::add(&record.worktree);
            if self.is_whole(&record)? {
                self.wake(&record, around)?;
                return Ok(record);
            }
            // Somebody removed a part of it. Its login and its conversations are in volumes,
            // which stay.
            self.drop(&record)?;
        }
        let record = self.make(git, checkout, ask, &info, around)?;
        self.wake(&record, around)?;
        Ok(record)
    }

    fn make(
        &self,
        git: &Git,
        checkout: Checkout,
        ask: &Ask,
        info: &EngineInfo,
        around: &Around,
    ) -> Result<Record, Error> {
        if !self.has_image()? {
            return Err(Error::new(NO_IMAGE));
        }
        let listed = block_on(self.engine.containers(true))?;
        let names: Vec<String> = listed.iter().map(|it| it.name()).collect();
        let records = self.store.all()?;
        let is_taken = |name: &str| {
            let other = egress::name_of(name);
            names.iter().any(|it| it == name || *it == other)
                || records.iter().any(|it| it.name == name)
        };
        let name = spec::name(checkout.repository(), ask.task, is_taken);
        let folders = (self.store.tools(&name), self.store.egress(&name));
        let (Some(tools), Some(settings)) = folders else {
            return Err(Error(format!("“{name}” is no name for a container.")));
        };
        let spec = Spec {
            identity: checkout::identity(git, Path::new(&checkout.worktree)),
            image: IMAGE.to_owned(),
            task: ask.task.to_owned(),
            tools: tools.to_string_lossy().into_owned(),
            limits: Limits::of(info.ncpu, info.mem_total),
            ports: ask.ports.clone(),
            network: ask.network,
            owner: self.owner.clone(),
            home: self.home.clone(),
            checkout,
            name,
        };
        // Before anything is made, here or there.
        let body = spec.body()?;
        let egress = Egress::of(&spec, settings.to_string_lossy().into_owned());
        checkout::prepare(&spec)?;
        // Git here minds it from before the agent can write there.
        options::add(&spec.checkout.worktree);
        let mut undo = Undo::default();
        let made = self.make_both(&spec.name, &body, egress.as_ref(), around, &mut undo);
        let kept = made.and_then(|(id, egress)| {
            let record = Record::of(&spec, id, egress);
            self.store.add(record.clone())?;
            Ok(record)
        });
        if kept.is_err() {
            self.undo(undo);
            self.store.clear(&spec.name);
            options::remove(&spec.checkout.worktree);
        }
        kept
    }

    /// The agent's container, behind the egress that stands before it.
    fn make_both(
        &self,
        name: &str,
        body: &Value,
        egress: Option<&Egress>,
        around: &Around,
        undo: &mut Undo,
    ) -> Result<(String, Option<String>), Error> {
        let mut create = |name: &str, body: &Value| {
            let id = self.create(name, body)?;
            undo.containers.push(id.clone());
            Ok::<_, Error>(id)
        };
        let Some(egress) = egress else { return Ok((create(name, body)?, None)) };
        egress.write(&around.allowed, around.bridge)?;
        self.post("/networks/create", &egress.network_body()?)?;
        undo.network = Some(network_of(name));
        let front = create(&egress.name(), &egress.body()?)?;
        self.post(&format!("/networks/{}/connect", network_of(name)), &Egress::joins(&front))?;
        Ok((create(name, body)?, Some(front)))
    }

    fn create(&self, name: &str, body: &Value) -> Result<String, Error> {
        #[derive(Deserialize)]
        struct Created {
            #[serde(rename = "Id")]
            id: String,
        }
        let query = [("name".to_owned(), name.to_owned())].into();
        let body = Some(body.to_string().into_bytes());
        let sent = self.engine.send(Method::POST, "/containers/create", &query, body, None);
        let created: Created = serde_json::from_slice(&block_on(sent)?.body)
            .map_err(|why| Error(format!("Docker’s answer can’t be read: {why}.")))?;
        Ok(created.id)
    }

    fn post(&self, path: &str, body: &Value) -> Result<(), Error> {
        let body = Some(body.to_string().into_bytes());
        block_on(self.engine.send(Method::POST, path, &Default::default(), body, None))?;
        Ok(())
    }

    /// Whether the engine has all of it, and it is this app's: what stands there by its id
    /// is asked, and not believed by its name.
    fn is_whole(&self, record: &Record) -> Result<bool, Error> {
        let has = |id: &str, label: &str, value: &str| match block_on(self.engine.container(id)) {
            Ok(found) => {
                let labels = &found["Config"]["Labels"];
                let is_ours = labels[spec::OWNER] == self.owner.as_str() && labels[label] == value;
                let other = || Error(format!("The container {} isn’t Overterm’s.", record.name));
                is_ours.then_some(true).ok_or_else(other)
            }
            Err(why) if why.status == 404 => Ok(false),
            Err(why) => Err(why.into()),
        };
        if !has(&record.id, spec::LABEL, "1")? {
            return Ok(false);
        }
        match (&record.egress, record.network().is_held()) {
            (Some(id), _) => has(id, egress::LABEL, &record.name),
            (None, is_held) => Ok(!is_held),
        }
    }

    /// Runs again: the egress first, by the settings of this run.
    fn wake(&self, record: &Record, around: &Around) -> Result<(), Error> {
        if let Some(front) = &record.egress {
            self.tell(record, around)?;
            self.wakes(front)?;
        }
        self.wakes(&record.id)
    }

    fn wakes(&self, id: &str) -> Result<(), Error> {
        let found = block_on(self.engine.container(id))?;
        let action = match found["State"]["Status"].as_str() {
            Some("running") => return Ok(()),
            Some("paused") => ContainerAction::Unpause,
            _ => ContainerAction::Start,
        };
        Ok(block_on(self.engine.perform(action, id))?)
    }

    fn tell(&self, record: &Record, around: &Around) -> Result<(), Error> {
        let Some(folder) = self.store.egress(&record.name) else { return Ok(()) };
        let egress = Egress {
            agent: record.name.clone(),
            image: record.image.clone(),
            network: record.network(),
            ports: record.ports.clone(),
            folder: folder.to_string_lossy().into_owned(),
            owner: self.owner.clone(),
        };
        egress.write(&around.allowed, around.bridge)
    }

    /// Stopped, and kept: nobody is in it any more.
    pub fn stop(&self, record: &Record) -> Result<(), Error> {
        let _alone = alone();
        // By their ids: a name may be another's by now.
        for id in [Some(&record.id), record.egress.as_ref()].into_iter().flatten() {
            missing_is_fine(block_on(self.engine.perform(ContainerAction::Stop, id)))?;
        }
        Ok(())
    }

    /// Stops those that nobody is in, and says which. `is_used` is asked of each just before,
    /// while none is made or woken. Where there is none the engine isn't asked.
    pub fn rest(&self, is_used: impl Fn(&Record) -> bool) -> Result<Vec<String>, Error> {
        let _alone = alone();
        let mut rested = Vec::new();
        for record in self.store.all()? {
            if is_used(&record) {
                continue;
            }
            let mut is_one = false;
            for id in [Some(&record.id), record.egress.as_ref()].into_iter().flatten() {
                let found = match block_on(self.engine.container(id)) {
                    Ok(found) => found,
                    Err(why) if why.status == 404 => continue,
                    Err(why) => return Err(why.into()),
                };
                let is_ours = found["Config"]["Labels"][spec::OWNER] == self.owner.as_str();
                let runs = matches!(found["State"]["Status"].as_str(), Some("running" | "paused"));
                if !is_ours || !runs {
                    continue;
                }
                missing_is_fine(block_on(self.engine.perform(ContainerAction::Stop, id)))?;
                is_one = true;
            }
            if is_one {
                rested.push(record.name);
            }
        }
        Ok(rested)
    }

    /// The container of a worktree that is gone, or that begins anew. What it had of the
    /// agents' logins stays: that is the repository's.
    pub fn remove(&self, worktree: &Path) -> Result<(), Error> {
        let _alone = alone();
        match self.store.at(worktree)? {
            Some(record) => self.drop(&record),
            None => Ok(()),
        }
    }

    fn drop(&self, record: &Record) -> Result<(), Error> {
        for id in [Some(&record.id), record.egress.as_ref()].into_iter().flatten() {
            missing_is_fine(block_on(self.engine.remove_container(id, true, true)))?;
        }
        if record.egress.is_some() {
            let network = network_of(&record.name);
            missing_is_fine(block_on(self.engine.remove_network(&network)))?;
        }
        self.store.forget(&record.name)?;
        options::remove(&record.worktree);
        Ok(())
    }

    /// What a start that failed has made, and only that: a name may be somebody's who was
    /// faster.
    fn undo(&self, made: Undo) {
        for id in made.containers {
            let _ = block_on(self.engine.remove_container(&id, true, true));
        }
        if let Some(network) = made.network {
            let _ = block_on(self.engine.remove_network(&network));
        }
    }

    /// Once as the app starts: what it made and nobody wants ([`leftovers`]), and the names
    /// of what went. Where it never made one, nothing is asked. `is_gone` says whether a
    /// worktree was deleted, and not only out of reach.
    pub fn sweep(&self, is_gone: impl Fn(&str) -> bool) -> Result<Vec<String>, Error> {
        if !self.store.folder().exists() {
            return Ok(Vec::new());
        }
        let _alone = alone();
        let records = self.store.all()?;
        let mut swept = Vec::new();
        for record in records.iter().filter(|it| is_gone(&it.worktree)) {
            self.drop(record)?;
            swept.push(record.name.clone());
        }
        let records = self.store.all()?;
        let listed = block_on(self.engine.containers(true))?;
        for left in leftovers(&listed, &records, &self.owner, &is_gone) {
            missing_is_fine(block_on(self.engine.remove_container(&left.id, true, true)))?;
            swept.push(left.name());
        }
        for network in block_on(self.engine.networks())? {
            let label = |key: &str| network.labels.as_ref()?.get(key).map(String::as_str);
            let is_ours = label(spec::OWNER) == Some(self.owner.as_str());
            let Some(agent) = label(egress::LABEL).filter(|_| is_ours) else { continue };
            if network.name == network_of(agent) && !records.iter().any(|it| it.name == agent) {
                missing_is_fine(block_on(self.engine.remove_network(&network.id)))?;
                swept.push(network.name.clone());
            }
        }
        Ok(swept)
    }

    /// The settings of each egress again, which those that run read by themselves: the
    /// hosts that are allowed have changed.
    pub fn tell_all(&self, around: &Around) -> Result<(), Error> {
        let _alone = alone();
        for record in self.store.all()?.iter().filter(|it| it.egress.is_some()) {
            self.tell(record, around)?;
        }
        Ok(())
    }
}

/// Has git here mind each worktree that has a container, before anybody asks it anything.
/// Reads one small file.
pub fn mind(store: &Store) -> std::io::Result<()> {
    store.all()?.iter().for_each(|it| options::add(&it.worktree));
    Ok(())
}

fn missing_is_fine(done: Result<(), DockerError>) -> Result<(), Error> {
    match done {
        Err(why) if why.status != 404 => Err(why.into()),
        _ => Ok(()),
    }
}
