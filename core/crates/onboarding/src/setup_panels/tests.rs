use std::collections::HashMap;

use super::*;
use crate::setup_check::{Action, RowId, SetupRow};

const HOME: &str = "/Users/someone";

fn by_id(facts: &PanelFacts) -> HashMap<RowId, SetupRow> {
    panel_rows(facts, HOME).into_iter().map(|it| (it.id.clone(), it)).collect()
}

fn detail(rows: &HashMap<RowId, SetupRow>, id: RowId) -> &str {
    rows.get(&id).map(|it| it.detail.as_str()).unwrap_or_default()
}

/// Every panel off: only the Ghostty config's row.
#[test]
fn nothing_on_says_only_the_ghostty_config() {
    let rows = panel_rows(&PanelFacts::default(), HOME);
    let ids: Vec<RowId> = rows.iter().map(|it| it.id.clone()).collect();
    assert_eq!(ids, [RowId::GhosttyConfig]);
    assert_eq!(rows[0].detail, "none · Ghostty's defaults");
}

/// Every panel on, nothing found: each feature's own words, and what each offers.
#[test]
fn every_panel_on_nothing_found() {
    let facts = PanelFacts {
        docker: Some(DockerFacts {
            runtime: "Docker Desktop".into(),
            source: "context desktop-linux".into(),
            socket: Some(format!("{HOME}/.docker/run/docker.sock")),
            ..DockerFacts::default()
        }),
        kubernetes: Some(KubernetesFacts::default()),
        terraform: Some(TerraformFacts::default()),
        language_servers: Some(vec![
            LanguageServer { id: "rust-analyzer".into(), found: None },
            LanguageServer { id: "gopls".into(), found: None },
        ]),
        simulator: Some(SimulatorFacts::default()),
        gcloud: Some(GcloudFacts {
            gke_plugin_looked: true,
            database: true,
            kubernetes: true,
            ..GcloudFacts::default()
        }),
        protoc: Some(None),
        ghostty_config: true,
        hidden_at_install: vec![],
    };
    let rows = by_id(&facts);
    assert_eq!(
        detail(&rows, RowId::Docker),
        "docker isn't on this Mac, so Compose can't read the compose file."
    );
    assert_eq!(
        detail(&rows, RowId::DockerEngine),
        "Docker Desktop isn't running — no socket at ~/.docker/run/docker.sock."
    );
    assert!(rows[&RowId::DockerEngine].is_problem);
    assert_eq!(
        detail(&rows, RowId::DockerPlugin("compose".into())),
        "not found · Compose's verbs need it"
    );
    assert_eq!(
        detail(&rows, RowId::Kubectl),
        "No kubectl found. Install it, or set Settings ▸ Kubernetes ▸ kubectl."
    );
    assert_eq!(rows[&RowId::Kubectl].action, Some(Action::Command("brew install kubectl".into())));
    assert_eq!(detail(&rows, RowId::Kubeconfig), "No kubeconfig");
    assert_eq!(detail(&rows, RowId::KubePlugins), KUBE_PLUGINS_UNREAD);
    assert!(!rows[&RowId::KubePlugins].is_problem);
    assert_eq!(
        detail(&rows, RowId::Gcloud),
        "not found · BigQuery's and Cloud Storage's gcloud sign-in needs it · \
         gke-gcloud-auth-plugin not on your PATH — a GKE context needs it"
    );
    assert_eq!(rows[&RowId::Gcloud].action, Some(Action::Page(GCLOUD_INSTALL_PAGE.into())));
    assert_eq!(
        detail(&rows, RowId::Protoc),
        "not found · a gRPC request from .proto files needs it; a server with reflection doesn't"
    );
    assert_eq!(rows[&RowId::Protoc].action, Some(Action::Command("brew install protobuf".into())));
    assert_eq!(
        detail(&rows, RowId::Helm),
        "helm isn't installed (or set kubernetes.helmPath in Settings ▸ Kubernetes)."
    );
    assert_eq!(
        detail(&rows, RowId::Terraform),
        "No terraform found: set Settings ▸ Terraform ▸ terraform, or install it."
    );
    assert_eq!(
        detail(&rows, RowId::Tofu),
        "not looked for · set Settings ▸ Terraform ▸ terraform to tofu; untried until then"
    );
    assert_eq!(detail(&rows, RowId::LanguageServers), "0 of 2 found");
    assert_eq!(rows[&RowId::LanguageServers].more.len(), 2, "each server folded under it");
    assert_eq!(detail(&rows, RowId::Simulator), "No simulators on this Mac. They come with Xcode.");
    assert_eq!(
        detail(&rows, RowId::GhosttyConfig),
        "~/.config/ghostty/config found: it applies as it is"
    );
}

/// What was found, in the features' words.
#[test]
fn what_was_found() {
    let facts = PanelFacts {
        docker: Some(DockerFacts {
            cli: Some("/usr/local/bin/docker".into()),
            runtime: "Docker Engine".into(),
            source: "default".into(),
            socket: Some("/var/run/docker.sock".into()),
            socket_exists: true,
            remote_host: None,
            plugins: vec!["compose".into()],
        }),
        kubernetes: Some(KubernetesFacts {
            kubectl: Some("/opt/homebrew/bin/kubectl".into()),
            contexts: Some(3),
            production: 1,
            kubeconfig_files: 0,
            missing_plugins: Some(vec!["gke-gcloud-auth-plugin".into()]),
            helm: Some("/opt/homebrew/bin/helm".into()),
        }),
        terraform: Some(TerraformFacts {
            binary: Some("/opt/homebrew/bin/terraform".into()),
            from_setting: false,
        }),
        ..PanelFacts::default()
    };
    let rows = by_id(&facts);
    assert_eq!(detail(&rows, RowId::Docker), "/usr/local/bin/docker");
    assert_eq!(
        detail(&rows, RowId::DockerEngine),
        "Docker Engine · socket at /var/run/docker.sock"
    );
    assert_eq!(detail(&rows, RowId::DockerPlugin("compose".into())), "found");
    assert_eq!(detail(&rows, RowId::Kubectl), "/opt/homebrew/bin/kubectl");
    assert_eq!(detail(&rows, RowId::Kubeconfig), "3 contexts, 1 production");
    assert_eq!(detail(&rows, RowId::KubePlugins), "gke-gcloud-auth-plugin isn't installed.");
    assert!(rows[&RowId::KubePlugins].is_problem);
    assert_eq!(detail(&rows, RowId::Helm), "/opt/homebrew/bin/helm");
    assert_eq!(
        detail(&rows, RowId::Terraform),
        "/opt/homebrew/bin/terraform · a root with a version file may use mise's; not asked here"
    );
    let setting = PanelFacts {
        terraform: Some(TerraformFacts {
            binary: Some("/opt/tools/tofu".into()),
            from_setting: true,
        }),
        ..PanelFacts::default()
    };
    assert_eq!(
        detail(&by_id(&setting), RowId::Terraform),
        "/opt/tools/tofu · Settings ▸ Terraform ▸ terraform"
    );
}

/// gcloud for the Database alone, and protoc found: each where its feature looks.
#[test]
fn gcloud_and_protoc_found() {
    let facts = PanelFacts {
        gcloud: Some(GcloudFacts {
            cli: Some(format!("{HOME}/google-cloud-sdk/bin/gcloud")),
            database: true,
            ..GcloudFacts::default()
        }),
        protoc: Some(Some("/opt/homebrew/bin/protoc".into())),
        ..PanelFacts::default()
    };
    let rows = by_id(&facts);
    assert_eq!(
        detail(&rows, RowId::Gcloud),
        "~/google-cloud-sdk/bin/gcloud · BigQuery and Cloud Storage can sign in with it"
    );
    assert!(rows[&RowId::Gcloud].found);
    assert_eq!(rows[&RowId::Gcloud].action, None);
    assert_eq!(detail(&rows, RowId::Protoc), "/opt/homebrew/bin/protoc · gRPC from .proto files");
    assert!(!rows.contains_key(&RowId::Kubectl), "Kubernetes off: no rows of its own");
}

/// The contexts read but the login shell silent: the plugins' row says why it didn't look.
#[test]
fn plugins_with_the_shell_silent() {
    let facts = PanelFacts {
        kubernetes: Some(KubernetesFacts { contexts: Some(1), ..KubernetesFacts::default() }),
        ..PanelFacts::default()
    };
    let rows = by_id(&facts);
    assert_eq!(
        detail(&rows, RowId::KubePlugins),
        "not looked for — your login shell didn't say its PATH"
    );
    assert_eq!(detail(&rows, RowId::Kubeconfig), "1 context");
}

/// A remote engine is never reached from here.
#[test]
fn a_remote_engine() {
    let facts = PanelFacts {
        docker: Some(DockerFacts {
            runtime: "Docker Engine".into(),
            source: "DOCKER_HOST".into(),
            remote_host: Some("build-box".into()),
            ..DockerFacts::default()
        }),
        ..PanelFacts::default()
    };
    let rows = by_id(&facts);
    assert_eq!(detail(&rows, RowId::DockerEngine), "on build-box · not reached from here");
    assert!(!rows[&RowId::DockerEngine].is_problem);
}

/// A panel a fresh install hid: said as the Start card says it, with its Settings page.
#[test]
fn a_panel_hidden_at_install() {
    let facts = PanelFacts { hidden_at_install: vec![Panel::Docker], ..PanelFacts::default() };
    let rows = panel_rows(&facts, HOME);
    assert_eq!(rows[0].id, RowId::PanelHidden(Panel::Docker));
    assert_eq!(rows[0].detail, HIDDEN_AT_INSTALL);
    let Some(Action::Settings(_, key)) = &rows[0].action else { panic!("{:?}", rows[0].action) };
    assert_eq!(key.as_deref(), Some("docker.enabled"));
}
