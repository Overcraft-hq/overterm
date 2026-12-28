//! The database containers among the engine's, for the Database panel's Found
//! Here (`DockerDatabaseDiscovery.found`): from the list alone, by Open in
//! Database's own rule ([`guess`](super::guess)) — an inspect waits for the
//! press. What only an inspect could tell — an image listed by its ID, one
//! built under a name and a service that say nothing — isn't listed; `d` on
//! the container still opens it. Pure: the list is the caller's, read while
//! the panel shows.

use overterm_database::checkouts;
use overterm_database::found::{FoundDatabase, State};

use super::guess::{self, UNSAVED_ID};
use super::refusal::Refusal;
use crate::endpoint::Endpoint;
use crate::models::{ContainerState, ContainerSummary};

/// The found databases among `containers`, in their order. A one-off
/// (`compose run`) and a Kubernetes pod's containers (Docker Desktop's
/// cluster) are nobody's database to connect to here.
pub fn found(containers: &[ContainerSummary], endpoint: Option<&Endpoint>) -> Vec<FoundDatabase> {
    containers.iter().filter_map(|container| found_one(container, endpoint)).collect()
}

fn found_one(container: &ContainerSummary, endpoint: Option<&Endpoint>) -> Option<FoundDatabase> {
    if container.is_one_off() || container.label("io.kubernetes.pod.name").is_some() {
        return None;
    }
    let (kind, _) = guess::kind_of(container, None, None)?;
    let mut address = None;
    let state = match guess::find(container, &[], endpoint, None, None) {
        Ok(found) => {
            let mut connection = found.connection;
            // No connection's: the same list twice is the same.
            connection.id = UNSAVED_ID.into();
            address = Some(connection);
            State::Running
        }
        Err(Refusal::NotRunning(ContainerState::Paused)) => State::Paused,
        Err(Refusal::NotRunning(ContainerState::Restarting)) => State::Restarting,
        Err(Refusal::NotRunning(_)) => State::Stopped,
        Err(Refusal::NotPublished { port, instead, .. }) => {
            State::NotPublished((!instead.is_empty()).then_some(port))
        }
        Err(Refusal::Network { .. } | Refusal::HostLoopback { .. }) => State::NotPublished(None),
        Err(Refusal::NotADatabase(_)) => return None,
    };
    let folders = if container.compose_project().is_none() {
        Vec::new()
    } else {
        let files: Vec<String> = container
            .label("com.docker.compose.project.config_files")
            .map(|it| it.split(',').filter(|it| !it.is_empty()).map(str::to_owned).collect())
            .unwrap_or_default();
        container
            .compose_working_dir()
            .map(str::to_owned)
            .into_iter()
            .chain(files)
            .map(|it| checkouts::key(&it))
            .collect()
    };
    Some(FoundDatabase {
        id: container.id.clone(),
        name: guess::connection_name(container),
        kind,
        title: guess::title(kind).into(),
        state,
        folders,
        address,
        origin: guess::origin(container, endpoint),
    })
}
