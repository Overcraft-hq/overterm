//! Whether an agent can be given a container here, and why not where it can't.

use std::fs;
use std::path::Path;

use overterm_activity::agent::Agent;
use overterm_agents::isolation::System;
use overterm_docker::endpoint::Endpoint;
use overterm_docker::models::EngineInfo;

use crate::network::Network;
use crate::running::SILENT;

/// What Docker said when it was asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Docker {
    /// The person has switched it off.
    Off,
    /// None answers.
    Silent,
    /// One answers, and none is made there.
    Refused(String),
    Ready {
        has_image: bool,
    },
}

/// Whether its program is in the image.
pub fn is_in_image(agent: Agent) -> bool {
    matches!(agent, Agent::Claude | Agent::Codex)
}

/// Why `agent` gets none, or whether its image is there.
pub fn of(
    system: System,
    agent: Agent,
    is_mac_project: bool,
    docker: &Docker,
) -> Result<bool, String> {
    if let Some(why) = refusal(system) {
        return Err(why.into());
    }
    if !is_in_image(agent) {
        return Err(format!("{} isn’t in the container’s image.", agent.name()));
    }
    if is_mac_project {
        return Err("This is a macOS project, which a Linux container can’t build.".into());
    }
    match docker {
        Docker::Off => Err("Docker is off in Settings ▸ Docker.".into()),
        Docker::Silent => Err(SILENT.into()),
        Docker::Refused(why) => Err(why.clone()),
        Docker::Ready { has_image } => Ok(*has_image),
    }
}

/// Why none is made on this system. Only on a Mac is a worktree at the same path in the
/// container, and what the agent writes the person's.
pub fn refusal(system: System) -> Option<&'static str> {
    match system {
        System::Mac => None,
        System::Linux => Some(
            "Not on Linux yet: what the agent writes in a container would belong to another \
             user than you.",
        ),
        System::Windows => Some(
            "Not on Windows: a worktree can’t be at its own path in a Linux container, and git \
             wouldn’t find its folder.",
        ),
    }
}

/// Why none is made on this engine: on another computer the folders would be that one's,
/// and only Docker Desktop shows the person's files as the container's own user's.
pub fn engine_refusal(endpoint: &Endpoint, info: &EngineInfo) -> Option<String> {
    if let Some(why) = remote_refusal(endpoint) {
        return Some(why);
    }
    let name = info.operating_system.as_deref().unwrap_or("an unknown system");
    let is_desktop = name.contains("Docker Desktop") && info.os_type.as_deref() == Some("linux");
    (!is_desktop).then(|| format!("It needs Docker Desktop: this engine runs on {name}."))
}

/// The same of its address alone, before anything is asked there.
pub fn remote_refusal(endpoint: &Endpoint) -> Option<String> {
    let host = endpoint.remote_host()?;
    Some(format!("This engine runs on {host}: the worktree isn’t there."))
}

/// Whether what is at the top of a worktree is built by Xcode or Swift alone.
pub fn is_mac_project(worktree: &Path) -> bool {
    let Ok(entries) = fs::read_dir(worktree) else { return false };
    entries.flatten().any(|it| {
        let name = it.file_name();
        let name = name.to_string_lossy();
        name == "Package.swift" || name.ends_with(".xcodeproj") || name.ends_with(".xcworkspace")
    })
}

/// What the person is told of it before the task is made.
pub fn notes(agent: Agent, network: Network, has_image: bool, has_task: bool) -> Vec<String> {
    let mut notes = vec![
        network.help().to_owned(),
        "It sees this worktree and what git needs of the repository, and not your home folder, \
         your keys or Docker. Branches and tags can be made in it, not deleted."
            .to_owned(),
        match agent {
            Agent::Codex => {
                "Codex asks for its login once for each repository: codex login --device-auth. \
                 Its own sandbox can’t start there, so the container is all that holds it."
            }
            _ => "Claude Code asks for its login once for each repository.",
        }
        .to_owned(),
    ];
    if has_task {
        notes.push("The prompt isn’t sent by itself: paste it once the agent has started.".into());
    }
    if !has_image {
        notes.push("Its image isn’t built yet, which takes a few minutes, once.".into());
    }
    notes
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn it_is_offered_where_it_holds_and_says_why_not_elsewhere() {
        let ready = Docker::Ready { has_image: false };
        let of = |system, agent, is_mac, docker: &Docker| super::of(system, agent, is_mac, docker);
        assert_eq!(of(System::Mac, Agent::Claude, false, &ready), Ok(false));
        assert_eq!(
            of(System::Mac, Agent::Codex, false, &Docker::Ready { has_image: true }),
            Ok(true)
        );
        for agent in [Agent::Gemini, Agent::Opencode, Agent::Pi] {
            assert!(of(System::Mac, agent, false, &ready).unwrap_err().contains("image"));
        }
        assert!(
            of(System::Mac, Agent::Claude, true, &ready).unwrap_err().contains("macOS project")
        );
        assert!(of(System::Linux, Agent::Claude, false, &ready).unwrap_err().contains("Linux"));
        assert!(of(System::Windows, Agent::Claude, false, &ready).unwrap_err().contains("Windows"));
        let why = |docker: Docker| of(System::Mac, Agent::Claude, false, &docker).unwrap_err();
        assert!(why(Docker::Off).contains("Settings"));
        assert!(why(Docker::Silent).contains("doesn’t answer"));
        assert_eq!(why(Docker::Refused("No.".into())), "No.");
    }

    #[test]
    fn only_docker_desktop_on_this_computer() {
        let endpoint = |address: &str| Endpoint {
            address: Endpoint::address_of(address),
            context: None,
            source: "default".into(),
        };
        let info = |system: &str, kind: &str| -> EngineInfo {
            serde_json::from_value(json!({"OperatingSystem": system, "OSType": kind})).unwrap()
        };
        let here = endpoint("unix:///Users/me/.docker/run/docker.sock");
        assert_eq!(engine_refusal(&here, &info("Docker Desktop", "linux")), None);
        for (system, kind) in
            [("OrbStack", "linux"), ("Ubuntu 24.04", "linux"), ("Docker Desktop", "windows")]
        {
            assert!(engine_refusal(&here, &info(system, kind)).is_some(), "{system}");
        }
        let there = endpoint("ssh://build@ci.example.com");
        let why = engine_refusal(&there, &info("Docker Desktop", "linux")).unwrap();
        assert!(why.contains("ci.example.com"), "{why}");
    }

    #[test]
    fn a_macos_project_by_what_is_at_its_top() {
        let folder = tempfile::tempdir().unwrap();
        assert!(!is_mac_project(folder.path()));
        std::fs::create_dir(folder.path().join("App.xcodeproj")).unwrap();
        assert!(is_mac_project(folder.path()));
    }
}
