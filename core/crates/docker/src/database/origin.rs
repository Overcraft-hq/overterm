//! Where a saved connection's container answers now (`DockerDatabaseOrigin`,
//! its pure part): found again by its compose service and folder, or its name
//! — never by the port it was saved with, which another project's may hold by
//! now. One that is gone is said, and nothing is connected to instead.

use overterm_database::connection::Kind as DatabaseKind;
use overterm_database::origin::{Origin, Place};

use super::guess::compose_folder;
use crate::models::{ContainerState, ContainerSummary};
use crate::stats::PublishedPort;

/// Which of the containers an origin is: running ones first — a scaled
/// service's, one left from before —, then the newest.
pub fn container_of<'a>(
    origin: &Origin,
    containers: &'a [ContainerSummary],
) -> Option<&'a ContainerSummary> {
    let own = containers.iter().filter(|container| {
        if container.is_one_off() {
            return false;
        }
        match origin.place() {
            Some(Place::Compose { project, service, folder }) => {
                if container.compose_project() != Some(project)
                    || container.compose_service() != Some(service)
                {
                    return false;
                }
                let there = compose_folder(container);
                folder.is_empty() || there.is_empty() || *folder == there
            }
            Some(Place::Container { name }) => container.name() == *name,
            Some(Place::Pod(_)) | None => false,
        }
    });
    let rank = |container: &ContainerSummary| {
        if container.container_state() != ContainerState::Running {
            2
        } else if PublishedPort::of(container.ports.as_deref().unwrap_or(&[]), None).is_empty() {
            1
        } else {
            0
        }
    };
    // The first of the best: Swift's `min(by:)` keeps the first of equals.
    let mut best: Option<&ContainerSummary> = None;
    for container in own {
        let better = best.is_none_or(|kept| {
            let (ours, theirs) = (rank(container), rank(kept));
            if ours == theirs { container.created > kept.created } else { ours < theirs }
        });
        if better {
            best = Some(container);
        }
    }
    best
}

/// What is said when no container is the origin's. `home`: the person's
/// folder, said as `~`.
pub fn gone(origin: &Origin, containers: &[ContainerSummary], home: Option<&str>) -> String {
    let Some(Place::Compose { project, service, folder }) = origin.place() else {
        return format!(
            "The container {} is gone from Docker, so its database can't be reached: make it again under that name, or edit the connection.",
            origin.said()
        );
    };
    let elsewhere = containers.iter().find(|it| {
        it.compose_project() == Some(project)
            && it.compose_service() == Some(service)
            && !it.is_one_off()
    });
    if let Some(elsewhere) = elsewhere {
        let there = tilde(&compose_folder(elsewhere), home);
        return format!(
            "The {} running now is {there}'s, not {}'s, which this connection is of.",
            origin.said(),
            tilde(folder, home)
        );
    }
    let at = if folder.is_empty() { String::new() } else { format!(" in {}", tilde(folder, home)) };
    format!(
        "{project} has no {service} container now, so its database can't be reached: bring it up (docker compose up -d){at}, then connect again."
    )
}

/// MariaDB answers as MySQL, and an image may go from one to the other.
pub fn family(kind: DatabaseKind) -> DatabaseKind {
    if kind == DatabaseKind::Mariadb { DatabaseKind::Mysql } else { kind }
}

/// `NSString.abbreviatingWithTildeInPath`: the home folder as `~`.
fn tilde(path: &str, home: Option<&str>) -> String {
    let Some(home) = home.map(|it| it.trim_end_matches('/')).filter(|it| !it.is_empty()) else {
        return path.to_owned();
    };
    if path == home {
        return "~".into();
    }
    match path.strip_prefix(home).filter(|rest| rest.starts_with('/')) {
        Some(rest) => format!("~{rest}"),
        None => path.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_home_folder_is_said_as_a_tilde() {
        assert_eq!(tilde("/Users/me/shop", Some("/Users/me")), "~/shop");
        assert_eq!(tilde("/Users/me", Some("/Users/me/")), "~");
        assert_eq!(tilde("/Users/meet/shop", Some("/Users/me")), "/Users/meet/shop");
        assert_eq!(tilde("/srv/shop", None), "/srv/shop");
    }
}
