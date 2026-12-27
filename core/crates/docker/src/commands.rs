//! The `docker` commands Overterm types into a terminal tab rather than
//! running itself — what takes long, prints as it goes, or asks — and the
//! words in them quoted for the person's shell.

use crate::builds::BuildRecord;
use crate::compose::ComposeProject;
use crate::endpoint::Endpoint;
use crate::models::ContainerSummary;
use crate::platform::{Emulation, Platform};

/// A word as zsh reads it back: as it is when it's plain, else in single
/// quotes, a control character never raw.
pub fn quote(word: &str) -> String {
    let plain = |it: char| it.is_alphanumeric() || "-_./:=@%+,".contains(it);
    if !word.is_empty() && word.chars().all(plain) {
        return word.to_owned();
    }
    if overterm_command_line::quote::has_control(word) {
        return overterm_command_line::quote::ansi_c(word);
    }
    format!("'{}'", word.replace('\'', r"'\''"))
}

/// What the shell needs to reach Overterm's engine; nothing when the shell
/// finds the same one by itself.
pub fn prefix(endpoint: Option<&Endpoint>) -> String {
    let Some(endpoint) = endpoint else { return String::new() };
    match endpoint.source.as_str() {
        "docker.context" => endpoint
            .context
            .as_ref()
            .map(|it| format!("DOCKER_CONTEXT={} ", quote(it)))
            .unwrap_or_default(),
        "docker.endpoint" | "OVERTERM_DOCKER_HOST" => {
            format!("DOCKER_HOST={} ", quote(&endpoint.host()))
        }
        _ => String::new(),
    }
}

/// Whether a compose verb reads the project's files.
pub fn needs_files(verb: &str, profiles: &[String]) -> bool {
    let first = verb.split(' ').find(|it| !it.is_empty()).unwrap_or(verb);
    !profiles.is_empty()
        || ["up", "pull", "build", "config", "create", "run", "watch"].contains(&first)
}

/// `docker compose -p <name> -f <file>… --profile <p>… <verb> <service>…`.
pub fn compose_named(
    name: Option<&str>,
    files: &[String],
    verb: &str,
    services: &[String],
    profiles: &[String],
    endpoint: Option<&Endpoint>,
) -> String {
    let mut parts = vec!["docker".to_owned(), "compose".to_owned()];
    if let Some(name) = name {
        parts.extend(["-p".to_owned(), quote(name)]);
    }
    for file in files {
        parts.extend(["-f".to_owned(), quote(file)]);
    }
    for profile in profiles {
        parts.extend(["--profile".to_owned(), quote(profile)]);
    }
    parts.push(verb.to_owned());
    parts.extend(services.iter().map(|it| quote(it)));
    format!("{}{}", prefix(endpoint), parts.join(" "))
}

/// A compose verb for a project, for some of its services or all; one
/// before it runs is its folder's files (no `-p`, no `-f`). `files`: what to
/// pass for the labels' `config_files`.
pub fn compose(
    project: &ComposeProject,
    verb: &str,
    services: &[String],
    profiles: &[String],
    endpoint: Option<&Endpoint>,
    files: Option<&[String]>,
) -> String {
    if project.planned {
        return compose_named(None, &[], verb, services, profiles, endpoint);
    }
    let files: &[String] =
        if needs_files(verb, profiles) { files.unwrap_or(&project.config_files) } else { &[] };
    compose_named(Some(&project.name), files, verb, services, profiles, endpoint)
}

const SHELL: &str = "sh -c 'command -v bash >/dev/null 2>&1 && exec bash || exec sh'";

/// A shell in it: bash where there is one, else sh.
pub fn shell(container: &ContainerSummary, endpoint: Option<&Endpoint>) -> String {
    format!("{}docker exec -it {} {SHELL}", prefix(endpoint), quote(&container.name()))
}

/// The same shell for the detail's Terminal tab, which `exec` replaces.
pub fn embedded_shell(container: &ContainerSummary, endpoint: Option<&Endpoint>) -> String {
    let prefix = prefix(endpoint);
    let shell = format!("docker exec -it {} {SHELL}", quote(&container.name()));
    if prefix.is_empty() { format!("exec {shell}") } else { format!("exec env {prefix}{shell}") }
}

/// A line run in a container in a terminal tab.
pub fn exec(line: &str, container: &ContainerSummary, endpoint: Option<&Endpoint>) -> String {
    format!(
        "{}docker exec -it {} sh -c {}",
        prefix(endpoint),
        quote(&container.name()),
        quote(line)
    )
}

/// A shell with tools beside a container, sharing its processes, network
/// and volumes.
pub fn debug_shell(
    container: &ContainerSummary,
    image: &str,
    endpoint: Option<&Endpoint>,
) -> String {
    let name = quote(&container.name());
    format!(
        "{}docker run --rm -it --pid container:{name} --network container:{name} --volumes-from {name} {}",
        prefix(endpoint),
        quote(image)
    )
}

pub fn scout(verb: &str, image: &str, endpoint: Option<&Endpoint>) -> String {
    format!("{}docker scout {verb} {}", prefix(endpoint), quote(image))
}

pub fn follow_logs(container: &ContainerSummary, endpoint: Option<&Endpoint>) -> String {
    format!("{}docker logs -f --tail 200 {}", prefix(endpoint), quote(&container.name()))
}

pub fn build_log(build: &BuildRecord, endpoint: Option<&Endpoint>) -> String {
    format!("{}docker buildx history logs {}", prefix(endpoint), quote(&build.short_ref()))
}

pub fn push(image: &str, endpoint: Option<&Endpoint>) -> String {
    format!("{}docker push {}", prefix(endpoint), quote(image))
}

/// An image's variant for a platform.
pub fn pull_for(image: &str, platform: &Platform, endpoint: Option<&Endpoint>) -> String {
    format!(
        "{}docker pull --platform {} {}",
        prefix(endpoint),
        quote(&platform.to_string()),
        quote(image)
    )
}

/// `docker pull a; docker pull b`.
pub fn pull(images: &[String], endpoint: Option<&Endpoint>) -> String {
    images
        .iter()
        .map(|it| format!("{}docker pull {}", prefix(endpoint), quote(it)))
        .collect::<Vec<_>>()
        .join("; ")
}

/// What runs an emulated container natively: a service its files build,
/// built again; another service's image pulled for it, then recreated; a
/// container on its own, its image pulled. None when its image has no name
/// left to pull.
pub fn native(
    container: &ContainerSummary,
    reference: Option<&str>,
    project: Option<&ComposeProject>,
    platform: &Platform,
    built: Option<bool>,
    endpoint: Option<&Endpoint>,
    files: Option<&[String]>,
) -> Option<String> {
    let env = format!("DOCKER_DEFAULT_PLATFORM={} ", quote(&platform.to_string()));
    if let Some(project) = project
        && let Some(service) = container.compose_service()
        && Emulation::is_service(container)
    {
        let services = [service.to_owned()];
        if built != Some(false) {
            return Some(format!(
                "{env}{}",
                compose(
                    project,
                    "up -d --no-deps --force-recreate --build",
                    &services,
                    &[],
                    endpoint,
                    files
                )
            ));
        }
        let name = Platform::name_to_pull(container, reference)?;
        return Some(format!(
            "{} && {env}{}",
            pull_for(&name, platform, endpoint),
            compose(project, "up -d --no-deps --force-recreate", &services, &[], endpoint, files)
        ));
    }
    Platform::name_to_pull(container, reference).map(|name| pull_for(&name, platform, endpoint))
}
