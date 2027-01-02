//! The Setup page's "Tools the panels use" (Swift's `SetupPanelProbe`): what the panels
//! that are on lean on, by each feature's own finder — read when the section is opened,
//! off the main thread, never in an isolated run (whose tools aren't the person's). Paths,
//! flags and counts only: no tool is run, no socket pinged, no file's contents kept. The
//! language servers are looked for by `overterm_lsp::installed`, which asks no version
//! manager and no xcrun.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui::App;
use overterm_docker::cli;
use overterm_docker::endpoint::{Address, Endpoint};
use overterm_docker::runtime::Runtime;
use overterm_kube::{Auth, Kubectl};
use overterm_onboarding::setup_panels::{
    DOCKER_PLUGINS, DockerFacts, GcloudFacts, KubernetesFacts, LanguageServer, PanelFacts,
    SimulatorFacts, TerraformFacts,
};
use overterm_onboarding_view::PanelsRead;
use overterm_platform::Folder;
use overterm_platform::process::{Environment, find_program};

use crate::editing::Editing;

/// Where installers put helm and terraform, when the shell's `PATH` hasn't them.
const USUAL: [&str; 2] = ["/opt/homebrew/bin", "/usr/local/bin"];

/// Where gcloud's installers put it: as the Database's BigQuery sign-in looks.
fn gcloud_candidates(home: &Path) -> Vec<PathBuf> {
    vec![
        "/opt/homebrew/bin/gcloud".into(),
        "/usr/local/bin/gcloud".into(),
        home.join("google-cloud-sdk/bin/gcloud"),
        "/opt/homebrew/share/google-cloud-sdk/bin/gcloud".into(),
    ]
}

/// What the main thread knows before the look: which panels are on, the settings' paths,
/// what the Kubernetes page read.
struct Asked {
    home: PathBuf,
    /// The app's own environment, and the login shell's `PATH` once it said it.
    environment: Environment,
    shell_path: Option<String>,
    docker: bool,
    kubernetes: bool,
    terraform: bool,
    database: bool,
    api: bool,
    language_servers: bool,
    kubectl_set: Option<String>,
    helm_set: Option<String>,
    terraform_set: Option<String>,
    /// The contexts the Kubernetes page read: how many, how many production, the programs
    /// they sign in with.
    contexts: Option<(usize, usize, Vec<PathBuf>)>,
    ghostty_files: Vec<PathBuf>,
    hidden_at_install: Vec<overterm_onboarding::Panel>,
}

/// The reader the Setup page is given.
pub fn reader(editing: &Editing) -> PanelsRead {
    let editing = editing.clone();
    Rc::new(move |cx: &mut App| {
        let platform = &editing.launch.platform;
        if platform.is_isolated() {
            return gpui::Task::ready(None);
        }
        let asked = asked(&editing, cx);
        cx.background_executor().spawn(async move { Some(look(&asked)) })
    })
}

fn asked(editing: &Editing, cx: &App) -> Asked {
    let platform = &editing.launch.platform;
    let settings = editing.settings.read(cx);
    let on = |key: &str| settings.value(key).and_then(|it| it.as_bool()).unwrap_or(true);
    let text = |key: &str| {
        let value = settings.value(key)?;
        Some(value.as_str()?.trim().to_owned()).filter(|it| !it.is_empty())
    };
    let clusters = editing.clusters.read(cx);
    let contexts = clusters.is_read.then(|| {
        let all: Vec<_> = clusters.contexts.iter().collect();
        let production = all.iter().filter(|it| it.is_as_production()).count();
        let programs = all
            .iter()
            .filter_map(|it| match &it.auth {
                Some(Auth::Program(program)) => Some(program.needs.clone()),
                _ => None,
            })
            .collect();
        (all.len(), production, programs)
    });
    let hidden = overterm_onboarding_view::learner(cx)
        .map(|it| it.read(cx).hidden_at_install().to_vec())
        .unwrap_or_default();
    let hidden_at_install =
        hidden.into_iter().filter(|it| it.toggle_key().is_some_and(|key| !on(key))).collect();
    Asked {
        home: platform.folders().path(Folder::Home).to_owned(),
        environment: platform.environment(),
        shell_path: editing.agents.read(cx).shell_path(),
        docker: on("docker.enabled"),
        kubernetes: on("kubernetes.enabled"),
        terraform: on("terraform.enabled"),
        database: on("database.enabled"),
        api: on("api.enabled"),
        language_servers: on("editor.languageServers"),
        kubectl_set: text("kubernetes.kubectlPath"),
        helm_set: text("kubernetes.helmPath"),
        terraform_set: text("terraform.path"),
        contexts,
        ghostty_files: crate::config::places(platform).files().collect(),
        hidden_at_install,
    }
}

/// The look itself, off the main thread.
fn look(asked: &Asked) -> PanelFacts {
    let shell = asked.shell_path.as_ref().map(|it| Environment::empty().with("PATH", it));
    // The login shell's PATH where it said it, else the app's own.
    let path = shell.as_ref().unwrap_or(&asked.environment);
    let shown = |it: PathBuf| it.to_string_lossy().into_owned();
    let usual = |name: &str| {
        find_program(name, path).or_else(|| {
            let usual = Environment::empty().with("PATH", USUAL.join(":"));
            find_program(name, &usual)
        })
    };
    let set_or = |set: &Option<String>, name: &str| match set {
        Some(set) => Some(PathBuf::from(set)).filter(|it| cli::is_executable(it)),
        None => usual(name),
    };
    PanelFacts {
        docker: asked.docker.then(|| docker(asked)),
        kubernetes: asked.kubernetes.then(|| {
            let platform_less = Kubectl::locate(&asked.home, path, asked.kubectl_set.as_deref());
            let missing = match (&asked.contexts, &shell) {
                (Some((_, _, programs)), Some(shell)) => {
                    let mut names: Vec<String> = programs
                        .iter()
                        .filter(|it| !is_there(it, shell))
                        .filter_map(|it| Some(it.file_name()?.to_string_lossy().into_owned()))
                        .collect();
                    names.sort();
                    names.dedup();
                    Some(names)
                }
                _ => None,
            };
            KubernetesFacts {
                kubectl: platform_less.map(shown),
                contexts: asked.contexts.as_ref().map(|it| it.0),
                production: asked.contexts.as_ref().map_or(0, |it| it.1),
                kubeconfig_files: kubeconfig_files(asked),
                missing_plugins: missing,
                helm: set_or(&asked.helm_set, "helm").map(shown),
            }
        }),
        terraform: asked.terraform.then(|| {
            let set = asked.terraform_set.as_ref().map(PathBuf::from);
            match set.filter(|it| cli::is_executable(it)) {
                Some(binary) => TerraformFacts { binary: Some(shown(binary)), from_setting: true },
                None => {
                    TerraformFacts { binary: usual("terraform").map(shown), from_setting: false }
                }
            }
        }),
        language_servers: asked.language_servers.then(|| {
            overterm_lsp::installed(&asked.environment, &asked.home)
                .into_iter()
                .map(|(id, found)| LanguageServer { id: id.to_owned(), found: found.map(shown) })
                .collect()
        }),
        simulator: cfg!(target_os = "macos").then(|| SimulatorFacts {
            xcode: Path::new("/Applications/Xcode.app").exists(),
            core_simulator: Path::new(
                "/Library/Developer/PrivateFrameworks/CoreSimulator.framework",
            )
            .exists(),
        }),
        gcloud: (asked.database || asked.kubernetes).then(|| {
            let plugin = shell
                .as_ref()
                .filter(|_| asked.kubernetes)
                .and_then(|it| find_program("gke-gcloud-auth-plugin", it));
            GcloudFacts {
                cli: gcloud_candidates(&asked.home)
                    .into_iter()
                    .find(|it| cli::is_executable(it))
                    .map(shown),
                gke_plugin: plugin.map(shown),
                gke_plugin_looked: asked.kubernetes && shell.is_some(),
                database: asked.database,
                kubernetes: asked.kubernetes,
            }
        }),
        protoc: asked.api.then(|| overterm_api_script::protoc::locate(path).map(shown)),
        ghostty_config: asked.ghostty_files.iter().any(|it| it.is_file()),
        hidden_at_install: asked.hidden_at_install.clone(),
    }
}

/// A program by its full path, or by its name on `shell`'s PATH.
fn is_there(program: &Path, shell: &Environment) -> bool {
    match program.is_absolute() {
        true => cli::is_executable(program),
        false => find_program(&program.to_string_lossy(), shell).is_some(),
    }
}

/// The kubeconfig files that exist, of those kubectl would read: `KUBECONFIG`'s, else
/// `~/.kube/config`. Only whether each is there.
fn kubeconfig_files(asked: &Asked) -> usize {
    let listed = asked.environment.get("KUBECONFIG").map(|it| it.to_string_lossy().into_owned());
    let files: Vec<PathBuf> = match listed.filter(|it| !it.is_empty()) {
        Some(listed) => std::env::split_paths(&listed).collect(),
        None => vec![asked.home.join(".kube").join("config")],
    };
    files.iter().filter(|it| it.is_file()).count()
}

fn docker(asked: &Asked) -> DockerFacts {
    let environment: BTreeMap<String, String> = asked
        .environment
        .iter()
        .map(|(k, v)| (k.to_string_lossy().into_owned(), v.to_string_lossy().into_owned()))
        .collect();
    let config = environment
        .get("DOCKER_CONFIG")
        .map(PathBuf::from)
        .filter(|it| it.is_absolute())
        .unwrap_or_else(|| asked.home.join(".docker"));
    let app_path = environment.get("PATH").map(String::as_str);
    let found = cli::locate("docker", &asked.home, app_path, cli::is_executable);
    let endpoint = Endpoint::current(&environment, &config);
    let socket = match &endpoint.address {
        Address::Unix(path) => Some(path.clone()),
        _ => None,
    };
    DockerFacts {
        cli: found.map(|it| it.to_string_lossy().into_owned()),
        runtime: Runtime::of(&endpoint, None).name().to_owned(),
        source: endpoint.source.clone(),
        socket_exists: socket.as_ref().is_some_and(|it| Path::new(it).exists()),
        socket,
        remote_host: endpoint.remote_host().map(str::to_owned),
        plugins: DOCKER_PLUGINS
            .iter()
            .filter(|it| cli::has_plugin(it, &asked.home, &config, cli::is_executable))
            .map(|it| (*it).to_owned())
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(home: &Path) -> Asked {
        Asked {
            home: home.to_owned(),
            environment: Environment::empty(),
            shell_path: None,
            docker: false,
            kubernetes: false,
            terraform: false,
            database: false,
            api: false,
            language_servers: true,
            kubectl_set: None,
            helm_set: None,
            terraform_set: None,
            contexts: None,
            ghostty_files: Vec::new(),
            hidden_at_install: Vec::new(),
        }
    }

    #[test]
    fn the_language_servers_are_looked_for_where_installers_put_them() {
        let home = tempfile::tempdir().unwrap();
        let facts = look(&asked(home.path()));
        let servers = facts.language_servers.expect("the editor's servers are on");
        assert!(servers.iter().any(|it| it.id == "rust"), "{servers:?}");
        let mut off = asked(home.path());
        off.language_servers = false;
        assert_eq!(look(&off).language_servers, None, "off: not looked for");
    }
}
