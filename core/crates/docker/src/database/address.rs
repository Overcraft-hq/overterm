//! Where a saved connection's container answers now (`DockerDatabaseOrigin.address`,
//! the part that asks the engine): found again by its compose service and
//! folder, or its name ([`origin`](super::origin)), then inspected and guessed
//! as Open in Database guesses ([`guess`](super::guess)) — never the port it
//! was saved with, which another project's may hold by now. One that is gone,
//! stopped or publishes nothing is refused with what can be done, and nothing
//! is connected to instead.
//!
//! What it asks of the app's Docker — which engine, whether it is watched,
//! its connection — is [`Docker`]: Swift's `DockerModel`, whose Rust
//! counterpart holds it.

use std::future::Future;
use std::time::{Duration, Instant};

use overterm_database::connection::Connection;
use overterm_database::origin::{Origin, OriginAddress};

use super::guess::{self, title};
use super::origin::{container_of, family, gone};
use super::refusal::Step;
use crate::endpoint::{Address, Endpoint};
use crate::engine::Engine;
use crate::models::{ContainerDetail, ContainerState};

/// How long a connecting engine is waited for.
pub const PATIENCE: Duration = Duration::from_secs(12);

/// The app's connection to its engine, as `DockerModel.Connection` says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EngineConnection {
    /// Docker is off in Settings, or this run must not reach the person's.
    Off,
    Connecting,
    /// The API version both sides speak.
    Running(String),
    /// The engine didn't answer; what was said.
    Down(String),
}

/// What the lookup asks of the app's Docker (`DockerModel`).
pub trait Docker {
    /// The engine it is on, or would connect to; None while Docker is off.
    fn target(&self) -> Option<Endpoint>;
    /// Whether it watches an engine (or waits to retry one).
    fn is_watching(&self) -> bool;
    fn connection(&self) -> EngineConnection;
    /// The engine, once connected.
    fn engine(&self) -> Option<Engine>;
    /// Starts watching the engine, if it isn't already.
    fn start(&self);
    /// One given up on, asked again now rather than at its next retry.
    fn reconnect(&self);
    /// The list alone, while something looks: no poll, no VM woken.
    fn look(&self);
    fn end_look(&self);
    /// A pause between two looks at the connection.
    fn pause(&self, duration: Duration) -> impl Future<Output = ()>;
}

/// Why an origin gives no address (`DatabaseOriginRefusal`): a sentence, and
/// what can be done from where it is said. Start and Unpause are the
/// person's, asked as Docker's page asks; a step the caller can't do it
/// leaves out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused {
    pub words: String,
    pub steps: Vec<Step>,
}

impl Refused {
    fn new(words: impl Into<String>) -> Refused {
        Refused { words: words.into(), steps: Vec::new() }
    }
}

/// What is refused before the engine is asked anything: Docker off, the
/// origin on another engine, or a remote one not connected for anyone but
/// the person. `watching`: whether the app watches its engine. The engine
/// to ask, when none is.
pub fn before<'a>(
    origin: &Origin,
    target: Option<&'a Endpoint>,
    by_person: bool,
    watching: bool,
) -> Result<&'a Endpoint, Refused> {
    let Some(target) = target else {
        return Err(Refused::new(format!(
            "{} is a container, and Docker is off in Settings ▸ Docker, so its port can't be looked up.",
            origin.said()
        )));
    };
    if target.remote_host() != origin.engine() {
        let there = origin
            .engine()
            .map_or_else(|| "this Mac's engine".to_owned(), |it| format!("the engine on {it}"));
        let here = target
            .remote_host()
            .map_or_else(|| "this Mac's".to_owned(), |it| format!("the one on {it}"));
        return Err(Refused::new(format!(
            "{} is on {there}, and Overterm is on {here}: switch engines on Docker's page, then connect again.",
            origin.said()
        )));
    }
    if matches!(target.address, Address::Ssh(_)) && !by_person && !watching {
        return Err(Refused::new(format!(
            "The Docker engine {} is on isn't connected: connect from the Database panel, or open Docker's page.",
            origin.said()
        )));
    }
    Ok(target)
}

/// The address `connection` answers at now: the one saved when it has no
/// origin, else its container's as the engine says it. `by_person`: the
/// person connects, so an engine given up on is asked again and a remote
/// one's ssh may open; an agent's or a reconnect's starts nothing. `home`:
/// the person's folder, said as `~`.
pub async fn address(
    connection: &Connection,
    docker: &impl Docker,
    by_person: bool,
    home: Option<&str>,
) -> Result<OriginAddress, Refused> {
    address_within(connection, docker, by_person, home, PATIENCE).await
}

/// [`address`], a connecting engine waited for `patience`.
pub async fn address_within(
    connection: &Connection,
    docker: &impl Docker,
    by_person: bool,
    home: Option<&str>,
    patience: Duration,
) -> Result<OriginAddress, Refused> {
    let Some(origin) = &connection.origin else {
        return Ok(OriginAddress {
            host: connection.host.clone(),
            port: connection.port.unwrap_or(0),
        });
    };
    let target = docker.target();
    let target = before(origin, target.as_ref(), by_person, docker.is_watching())?;
    let _look = Look::new(docker);
    let engine = engine(docker, origin, by_person, patience).await?;
    let containers = engine.containers(true).await.map_err(|error| {
        Refused::new(format!(
            "Docker's containers couldn't be read, so {} can't be found: {error}",
            origin.said()
        ))
    })?;
    let Some(container) = container_of(origin, &containers) else {
        return Err(Refused::new(gone(origin, &containers, home)));
    };
    let name = container.name();
    let detail: ContainerDetail = match engine.container(&container.id).await {
        Ok(value) => serde_json::from_value(value).map_err(|error| {
            Refused::new(format!("Couldn't read {name}: Docker's answer didn't read: {error}"))
        })?,
        Err(error) => return Err(Refused::new(format!("Couldn't read {name}: {error}"))),
    };
    let env = detail.env();
    let reference = detail.config.image.as_deref();
    match guess::find(container, &env, Some(target), reference, Some(&detail)) {
        Ok(found) => {
            let now = found.connection.kind;
            match found.connection.port {
                Some(port) if family(now) == family(connection.kind) => {
                    Ok(OriginAddress { host: found.connection.host, port })
                }
                _ => Err(Refused::new(format!(
                    "{name} runs {} now, not {}.",
                    title(now),
                    title(connection.kind)
                ))),
            }
        }
        Err(refusal) => {
            let place = target.remote_host().unwrap_or("this Mac");
            Err(Refused {
                words: refusal.said(container, None, place, false),
                steps: refusal
                    .steps(container, None)
                    .into_iter()
                    .filter(|step| !matches!(step, Step::Client(_)))
                    .collect(),
            })
        }
    }
}

/// Started: until its healthcheck, where it has one, says it answers —
/// thirty seconds at most. What a Start or an Unpause from the refusal
/// waits for before connecting again.
pub async fn settled(docker: &impl Docker, id: &str) {
    let _look = Look::new(docker);
    for _ in 0..60 {
        if let Some(engine) = docker.engine()
            && let Ok(containers) = engine.containers(true).await
            && let Some(now) = containers.iter().find(|it| it.id == id)
            && now.container_state() == ContainerState::Running
            && now.health_status().as_deref() != Some("starting")
        {
            return;
        }
        docker.pause(Duration::from_millis(500)).await;
    }
}

/// A look, ended however the lookup ends.
struct Look<'a, D: Docker>(&'a D);

impl<'a, D: Docker> Look<'a, D> {
    fn new(docker: &'a D) -> Look<'a, D> {
        docker.look();
        Look(docker)
    }
}

impl<D: Docker> Drop for Look<'_, D> {
    fn drop(&mut self) {
        self.0.end_look();
    }
}

/// The engine, once it answers: waited for while it connects. A remote one's
/// ssh is opened for the person alone.
async fn engine(
    docker: &impl Docker,
    origin: &Origin,
    by_person: bool,
    patience: Duration,
) -> Result<Engine, Refused> {
    if by_person {
        if matches!(docker.connection(), EngineConnection::Down(_)) {
            docker.reconnect();
        } else if !docker.is_watching() {
            docker.start();
        }
    }
    let deadline = Instant::now() + patience;
    loop {
        let connection = docker.connection();
        if let EngineConnection::Running(_) = connection
            && let Some(engine) = docker.engine()
        {
            return Ok(engine);
        }
        if let EngineConnection::Down(why) = connection {
            return Err(Refused::new(format!(
                "{why} {} is a container there: start Docker, then connect again.",
                origin.said()
            )));
        }
        if Instant::now() >= deadline {
            return Err(Refused::new(format!(
                "Docker didn't answer, so {} can't be found: start it, then connect again.",
                origin.said()
            )));
        }
        docker.pause(Duration::from_millis(50)).await;
    }
}

#[cfg(test)]
mod tests {
    use overterm_database::origin::Place;

    use super::*;

    fn shop(engine: Option<&str>) -> Origin {
        Origin::new(
            Place::Compose {
                project: "shop".into(),
                service: "db".into(),
                folder: "/work/shop".into(),
            },
            engine.map(str::to_owned),
        )
    }

    fn at(host: &str) -> Endpoint {
        Endpoint { address: Endpoint::address_of(host), context: None, source: "test".into() }
    }

    fn words(result: Result<&Endpoint, Refused>) -> String {
        result.expect_err("refused").words
    }

    // The sentences as Swift's `DockerDatabaseOrigin.address` writes them.
    #[test]
    fn docker_off_is_said() {
        assert_eq!(
            words(before(&shop(None), None, true, true)),
            "shop db is a container, and Docker is off in Settings ▸ Docker, so its port can't be looked up."
        );
    }

    #[test]
    fn another_engines_isnt_looked_for_here() {
        let local = at("unix:///var/run/docker.sock");
        assert_eq!(
            words(before(&shop(Some("build-box")), Some(&local), true, true)),
            "shop db on build-box is on the engine on build-box, and Overterm is on this Mac's: switch engines on Docker's page, then connect again."
        );
        let remote = at("tcp://build-box:2375");
        assert_eq!(
            words(before(&shop(None), Some(&remote), true, true)),
            "shop db is on this Mac's engine, and Overterm is on the one on build-box: switch engines on Docker's page, then connect again."
        );
        assert!(before(&shop(Some("build-box")), Some(&remote), false, false).is_ok());
        // The loopback over TCP is this Mac's.
        assert!(before(&shop(None), Some(&at("tcp://127.0.0.1:2375")), false, false).is_ok());
    }

    #[test]
    fn a_remote_engine_not_connected_is_the_persons_to_connect() {
        let ssh = at("ssh://me@build-box");
        assert_eq!(
            words(before(&shop(Some("build-box")), Some(&ssh), false, false)),
            "The Docker engine shop db on build-box is on isn't connected: connect from the Database panel, or open Docker's page."
        );
        assert!(before(&shop(Some("build-box")), Some(&ssh), true, false).is_ok());
        assert!(before(&shop(Some("build-box")), Some(&ssh), false, true).is_ok());
    }
}
