//! The Setup page's "Tools the panels use" (Swift's `SetupPanelFacts` and
//! `SetupCheck.panelRows`): what the panels that are on lean on, as each
//! feature's own finder found it — read only when the section is opened, only
//! for the panels that are on. A panel that is off has no facts, and no rows.
//! Nothing here was run: a socket is looked at, never pinged.

use crate::setup_check::{Action, RowId, SetupRow, tilde};
use crate::{Panel, Section};

pub const TITLE: &str = "Tools the panels use";
pub const NOTE: &str = "Docker's config and the kubeconfigs are read by their features' own \
                        readers; no credential in them is kept or shown. No proxy, ping or \
                        plugin is started.";
pub const ISOLATED: &str = "Not looked at in an isolated run.";
pub const READING: &str = "Looking…";
/// A panel a fresh install hid, as the Start card says it.
pub const HIDDEN_AT_INSTALL: &str = "hidden — not found on this Mac";
/// The credential plugins' row before the Kubernetes page has read the contexts.
pub const KUBE_PLUGINS_UNREAD: &str = "Open Kubernetes once to check its contexts' plugins";
/// gcloud's install page: its installer is Google's, and a command for it would go stale.
pub const GCLOUD_INSTALL_PAGE: &str = "https://cloud.google.com/sdk/docs/install";
/// The plugins the Docker page uses, in the order they show.
pub const DOCKER_PLUGINS: [&str; 3] = ["compose", "buildx", "scout"];

pub const KUBECTL_INSTALL: &str = "brew install kubectl";
pub const HELM_INSTALL: &str = "brew install helm";
pub const TERRAFORM_INSTALL: &str = "brew install hashicorp/tap/terraform";
pub const PROTOC_INSTALL: &str = "brew install protobuf";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DockerFacts {
    /// `docker`, where the Docker page finds it.
    pub cli: Option<String>,
    /// The engine the CLI would reach: its runtime's name, and why that one.
    pub runtime: String,
    pub source: String,
    /// Its unix socket, when it has one here.
    pub socket: Option<String>,
    pub socket_exists: bool,
    /// A remote engine's host: not reached from here.
    pub remote_host: Option<String>,
    /// Of [`DOCKER_PLUGINS`], those that are there.
    pub plugins: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KubernetesFacts {
    pub kubectl: Option<String>,
    /// The contexts as the Kubernetes page read them this launch; none when it hasn't —
    /// then only the files' existence is known.
    pub contexts: Option<usize>,
    pub production: usize,
    /// The kubeconfig files that exist, of those kubectl would read.
    pub kubeconfig_files: usize,
    /// Credential plugins the read contexts name that aren't on the login shell's PATH,
    /// by name — never run. None: not looked for (no context read, or no PATH).
    pub missing_plugins: Option<Vec<String>>,
    pub helm: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TerraformFacts {
    /// `terraform.path` when it names an executable, else the one on the PATH.
    pub binary: Option<String>,
    /// The binary is `terraform.path`'s.
    pub from_setting: bool,
}

/// gcloud, for the Database's BigQuery and Cloud Storage sign-in and a GKE context's
/// credential plugin.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GcloudFacts {
    pub cli: Option<String>,
    pub gke_plugin: Option<String>,
    /// The plugin was looked for: Kubernetes on, and the shell answered.
    pub gke_plugin_looked: bool,
    /// Which panels that are on lean on it.
    pub database: bool,
    pub kubernetes: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SimulatorFacts {
    pub xcode: bool,
    pub core_simulator: bool,
}

/// One language server, and where it was found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanguageServer {
    pub id: String,
    pub found: Option<String>,
}

/// What the panels that are on lean on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PanelFacts {
    pub docker: Option<DockerFacts>,
    pub kubernetes: Option<KubernetesFacts>,
    pub terraform: Option<TerraformFacts>,
    pub language_servers: Option<Vec<LanguageServer>>,
    pub simulator: Option<SimulatorFacts>,
    /// Shown while Kubernetes or Database is on.
    pub gcloud: Option<GcloudFacts>,
    /// `protoc`; the outer none: the API client is off, so it isn't looked for.
    pub protoc: Option<Option<String>>,
    /// The Ghostty config file exists.
    pub ghostty_config: bool,
    /// The panels a fresh install hid, their tool not found, that are still off.
    pub hidden_at_install: Vec<Panel>,
}

/// The panels' rows, for the panels that are on; each in its feature's own words.
pub fn panel_rows(facts: &PanelFacts, home: &str) -> Vec<SetupRow> {
    let mut rows: Vec<SetupRow> =
        facts.hidden_at_install.iter().map(|it| hidden_row(*it)).collect();
    if let Some(docker) = &facts.docker {
        rows.extend(docker_rows(docker, home));
    }
    if let Some(kubernetes) = &facts.kubernetes {
        rows.extend(kubernetes_rows(kubernetes, home));
    }
    if let Some(terraform) = &facts.terraform {
        rows.extend(terraform_rows(terraform, home));
    }
    if let Some(gcloud) = &facts.gcloud {
        rows.push(gcloud_row(gcloud, home));
    }
    if let Some(protoc) = &facts.protoc {
        rows.push(protoc_row(protoc.as_deref(), home));
    }
    if let Some(servers) = &facts.language_servers {
        rows.push(language_servers_row(servers, home));
    }
    if let Some(simulator) = facts.simulator {
        rows.push(simulator_row(simulator));
    }
    let detail = if facts.ghostty_config {
        "~/.config/ghostty/config found: it applies as it is"
    } else {
        "none · Ghostty's defaults"
    };
    rows.push(
        SetupRow::new(RowId::GhosttyConfig, "Ghostty config", detail, facts.ghostty_config)
            .looked("Only whether the file is there; it isn't read here."),
    );
    rows
}

fn command(command: &str) -> Option<Action> {
    Some(Action::Command(command.into()))
}

fn docker_rows(docker: &DockerFacts, home: &str) -> Vec<SetupRow> {
    let mut rows = vec![match &docker.cli {
        Some(cli) => SetupRow::new(RowId::Docker, "docker", tilde(cli, home), true)
            .looked("Overterm's PATH and seven install folders. Never run here."),
        None => SetupRow::new(
            RowId::Docker,
            "docker",
            "docker isn't on this Mac, so Compose can't read the compose file.",
            false,
        )
        .problem(true)
        .looked("Overterm's PATH and seven install folders."),
    }];
    let looked = format!(
        "The engine the CLI would reach ({}): only whether its socket is there — never pinged, \
         which would wake its VM.",
        docker.source
    );
    let engine = |detail: String, found: bool| {
        SetupRow::new(RowId::DockerEngine, "Docker engine", detail, found)
            .problem(!found)
            .looked(&looked)
    };
    rows.push(match (&docker.remote_host, &docker.socket) {
        (Some(remote), _) => engine(format!("on {remote} · not reached from here"), true),
        (None, Some(socket)) if docker.socket_exists => {
            engine(format!("{} · socket at {}", docker.runtime, tilde(socket, home)), true)
        }
        (None, Some(socket)) => engine(
            format!("{} isn't running — no socket at {}.", docker.runtime, tilde(socket, home)),
            false,
        ),
        (None, None) => engine(format!("{} · not reached from here", docker.runtime), true),
    });
    for plugin in DOCKER_PLUGINS {
        let found = docker.plugins.iter().any(|it| it == plugin);
        let needs = match plugin {
            "compose" => "Compose's verbs need it",
            "buildx" => "builds are read with it",
            _ => "image scans need it",
        };
        let detail = if found { "found".to_owned() } else { format!("not found · {needs}") };
        rows.push(
            SetupRow::new(
                RowId::DockerPlugin(plugin.into()),
                &format!("docker {plugin}"),
                detail,
                found,
            )
            .looked("Docker's plugin folders."),
        );
    }
    rows
}

fn kubernetes_rows(kube: &KubernetesFacts, home: &str) -> Vec<SetupRow> {
    let kubectl_looked = "Settings ▸ Kubernetes ▸ kubectl, four install folders, then your \
                          login shell's PATH. Never run here.";
    let mut rows = vec![match &kube.kubectl {
        Some(kubectl) => SetupRow::new(RowId::Kubectl, "kubectl", tilde(kubectl, home), true)
            .looked(kubectl_looked),
        None => SetupRow::new(
            RowId::Kubectl,
            "kubectl",
            "No kubectl found. Install it, or set Settings ▸ Kubernetes ▸ kubectl.",
            false,
        )
        .problem(true)
        .looked(kubectl_looked)
        .action(command(KUBECTL_INSTALL)),
    }];
    rows.push(match kube.contexts {
        Some(contexts) => {
            let mut words =
                if contexts == 1 { "1 context".to_owned() } else { format!("{contexts} contexts") };
            if kube.production > 0 {
                words.push_str(&format!(", {} production", kube.production));
            }
            SetupRow::new(RowId::Kubeconfig, "Kubernetes", words, contexts > 0).looked(
                "As the Kubernetes page read them this launch — names only, credentials blanked \
                 before reading. No proxy started.",
            )
        }
        None => {
            let files = kube.kubeconfig_files;
            let words = match files {
                0 => "No kubeconfig".to_owned(),
                1 => "1 kubeconfig file found".to_owned(),
                _ => format!("{files} kubeconfig files found"),
            };
            SetupRow::new(RowId::Kubeconfig, "Kubernetes", words, files > 0).looked(
                "Only whether the files are there: the Kubernetes page reads them when it shows. \
                 No proxy started.",
            )
        }
    });
    rows.push(match &kube.missing_plugins {
        Some(missing) => {
            let detail = if missing.is_empty() {
                "found for every context".to_owned()
            } else {
                let each: Vec<String> =
                    missing.iter().map(|it| format!("{it} isn't installed.")).collect();
                each.join(" ")
            };
            SetupRow::new(RowId::KubePlugins, "Credential plugins", detail, missing.is_empty())
                .problem(!missing.is_empty())
                .looked("On your login shell's PATH, for each context. Never run.")
        }
        // Never silent: only the page's reading names the contexts' plugins.
        None => {
            let detail = if kube.contexts.is_none() {
                KUBE_PLUGINS_UNREAD
            } else {
                "not looked for — your login shell didn't say its PATH"
            };
            SetupRow::new(RowId::KubePlugins, "Credential plugins", detail, false).looked(
                "Only the contexts the Kubernetes page read this launch; the kubeconfigs aren't \
                 read here for them. Never run.",
            )
        }
    });
    let helm_looked =
        "Settings ▸ Kubernetes ▸ helm, two install folders, then your login shell's PATH.";
    rows.push(match &kube.helm {
        Some(helm) => {
            SetupRow::new(RowId::Helm, "helm", tilde(helm, home), true).looked(helm_looked)
        }
        None => SetupRow::new(
            RowId::Helm,
            "helm",
            "helm isn't installed (or set kubernetes.helmPath in Settings ▸ Kubernetes).",
            false,
        )
        .looked(helm_looked)
        .action(command(HELM_INSTALL)),
    });
    rows
}

fn terraform_rows(terraform: &TerraformFacts, home: &str) -> Vec<SetupRow> {
    let looked = "Settings ▸ Terraform ▸ terraform, else your login shell's PATH, then \
                  Homebrew's folders. Neither mise nor terraform is run here.";
    let first = match &terraform.binary {
        Some(binary) => {
            let how = if terraform.from_setting {
                "Settings ▸ Terraform ▸ terraform"
            } else {
                "a root with a version file may use mise's; not asked here"
            };
            let detail = format!("{} · {how}", tilde(binary, home));
            SetupRow::new(RowId::Terraform, "terraform", detail, true).looked(looked)
        }
        None => SetupRow::new(
            RowId::Terraform,
            "terraform",
            "No terraform found: set Settings ▸ Terraform ▸ terraform, or install it.",
            false,
        )
        .problem(true)
        .looked(looked)
        .action(command(TERRAFORM_INSTALL)),
    };
    let tofu = SetupRow::new(
        RowId::Tofu,
        "OpenTofu",
        "not looked for · set Settings ▸ Terraform ▸ terraform to tofu; untried until then",
        false,
    )
    .looked("Nowhere: Overterm runs terraform, or what that setting names.")
    .action(Some(Action::Settings(Section::Terraform, Some("terraform.path".into()))));
    vec![first, tofu]
}

fn hidden_row(panel: Panel) -> SetupRow {
    let key = panel.toggle_key();
    let section = key.and_then(overterm_settings::schema::spec).map(|it| it.section);
    let mut looked = "Once, at the first launch: your login shell's PATH and the tool's install \
                      folders, as the panel looks. Nothing was run."
        .to_owned();
    if let Some(section) = section {
        let name = crate::start_text::settings_name(section);
        looked.push_str(&format!(" On again in {name}."));
    }
    SetupRow::new(RowId::PanelHidden(panel), &panel.title(), HIDDEN_AT_INSTALL, false)
        .looked(&looked)
        .action(section.map(|it| Action::Settings(it, key.map(str::to_owned))))
}

fn gcloud_row(gcloud: &GcloudFacts, home: &str) -> SetupRow {
    let mut parts =
        vec![gcloud.cli.as_deref().map_or("not found".to_owned(), |it| tilde(it, home))];
    if gcloud.database {
        parts.push(match gcloud.cli {
            None => "BigQuery's and Cloud Storage's gcloud sign-in needs it".into(),
            Some(_) => "BigQuery and Cloud Storage can sign in with it".into(),
        });
    }
    if gcloud.kubernetes {
        parts.push(match &gcloud.gke_plugin {
            Some(plugin) => format!("gke-gcloud-auth-plugin at {}", tilde(plugin, home)),
            None if gcloud.gke_plugin_looked => {
                "gke-gcloud-auth-plugin not on your PATH — a GKE context needs it".into()
            }
            None => "gke-gcloud-auth-plugin not looked for — your login shell didn't say its PATH"
                .into(),
        });
    }
    let found = gcloud.cli.is_some() || gcloud.gke_plugin.is_some();
    SetupRow::new(RowId::Gcloud, "gcloud", parts.join(" · "), found)
        .looked(
            "gcloud: Homebrew's folders and ~/google-cloud-sdk, as the Database's BigQuery \
             sign-in looks; gke-gcloud-auth-plugin: your login shell's PATH, as a GKE context's \
             proxy looks. Never run.",
        )
        .action((!found).then(|| Action::Page(GCLOUD_INSTALL_PAGE.into())))
}

fn protoc_row(protoc: Option<&str>, home: &str) -> SetupRow {
    let looked = "Your login shell's PATH, then Homebrew's two folders, as the API client's gRPC \
                  looks. Never run.";
    match protoc {
        Some(protoc) => {
            let detail = format!("{} · gRPC from .proto files", tilde(protoc, home));
            SetupRow::new(RowId::Protoc, "protoc", detail, true).looked(looked)
        }
        None => SetupRow::new(
            RowId::Protoc,
            "protoc",
            "not found · a gRPC request from .proto files needs it; a server with reflection \
             doesn't",
            false,
        )
        .looked(looked)
        .action(command(PROTOC_INSTALL)),
    }
}

fn language_servers_row(servers: &[LanguageServer], home: &str) -> SetupRow {
    let found = servers.iter().filter(|it| it.found.is_some()).count();
    let mut row = SetupRow::new(
        RowId::LanguageServers,
        "Language servers",
        format!("{found} of {} found", servers.len()),
        found > 0,
    )
    .looked(
        "Six fixed folders, Xcode's and the Command Line Tools' toolchains and Zed's downloads — \
         never your shell's PATH; not looked for with xcrun.",
    );
    row.more = servers
        .iter()
        .map(|it| {
            let at = it.found.as_deref().map_or("not found".to_owned(), |it| tilde(it, home));
            format!("{} — {at}", it.id)
        })
        .collect();
    row
}

fn simulator_row(simulator: SimulatorFacts) -> SetupRow {
    let found = simulator.xcode && simulator.core_simulator;
    let detail = if found {
        "Xcode and CoreSimulator found"
    } else {
        "No simulators on this Mac. They come with Xcode."
    };
    SetupRow::new(RowId::Simulator, "Simulator", detail, found).looked(
        "Only whether /Applications/Xcode.app and CoreSimulator.framework are there; neither is \
         loaded, simctl isn't run.",
    )
}

#[cfg(test)]
mod tests;
