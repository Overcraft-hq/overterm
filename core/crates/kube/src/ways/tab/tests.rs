//! A stand-in for `helm`: a script that keeps what it was told, and prints what it is to.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

use crate::proxy::tests as proxies;
use crate::tab::Tool;
use crate::tab::chart::Renders;
use crate::{Kubectls, Opens as _};

const PLAIN: &str = "contexts: [{name: shop, context: {cluster: shop, user: nobody}}]\n";

fn with(script: &str) -> (Kubectls, proxies::World) {
    let world = proxies::World::new(PLAIN);
    let program = world.home.join("tools").join("helm");
    fs::create_dir(program.parent().unwrap()).unwrap();
    fs::write(&program, format!("#!/bin/sh\ncd '{}'\n{script}", world.home.display())).unwrap();
    fs::set_permissions(&program, PermissionsExt::from_mode(0o755)).unwrap();
    let environment = world.environment.clone().with("PATH", "/usr/bin:/bin");
    let environment = environment
        .with("HELM_KUBETOKEN", "ghp_fake")
        .with("AWS_PROFILE", "acme")
        .with("HELM_DRIVER", "sql")
        .with("KUBECONFIG", "/somebody/elses");
    let kubectls = Kubectls {
        platform: world.platform.clone(),
        processes: world.processes.clone(),
        environment,
        set: None,
        helm: Some(program.to_str().unwrap().into()),
    };
    (kubectls, world)
}

fn renders(most: usize) -> Renders {
    let words = ["template", "web", "/a b/web"].map(Into::into).into();
    Renders { words, input: b"{\"a\":1}".to_vec(), within: Duration::from_secs(20), most }
}

#[test]
fn helm_renders_where_it_reaches_no_cluster() {
    let script = "printf '%s\\n' \"$@\" > words; env > environment; cat > values; echo 'kind: A'\n";
    let (kubectls, world) = with(script);
    assert_eq!(kubectls.renders(renders(1_000)).unwrap(), b"kind: A\n");
    let read = |name: &str| fs::read_to_string(world.home.join(name)).unwrap();
    assert_eq!(read("words"), "template\nweb\n/a b/web\n");
    assert_eq!(read("values"), "{\"a\":1}");
    let environment = read("environment");
    assert!(environment.lines().any(|it| it == "KUBECONFIG=/dev/null"), "{environment}");
    for gone in ["ghp_fake", "AWS_PROFILE", "HELM_DRIVER", "elses"] {
        assert!(!environment.contains(gone), "{gone}");
    }
    // More than is taken is not half of it.
    assert!(kubectls.renders(renders(3)).unwrap_err().contains("too much to compare"));
}

#[test]
fn why_helm_failed_is_its_last_word() {
    let (kubectls, _world) = with("echo first >&2; echo 'Error: no chart' >&2; exit 1\n");
    let why = kubectls.renders(renders(1_000)).unwrap_err();
    assert_eq!(why, "helm template failed: Error: no chart");
}

#[test]
fn helm_is_called_as_a_terminal_finds_it() {
    let (mut kubectls, world) = with("");
    let program = world.home.join("tools").join("helm");
    // No `PATH` leads to it.
    assert_eq!(kubectls.finds(Tool::Helm).as_deref(), program.to_str());
    kubectls.environment.set("PATH", program.parent().unwrap());
    assert_eq!(kubectls.finds(Tool::Helm).as_deref(), Some("helm"));
    kubectls.helm = Some("/nowhere/helm".into());
    assert_eq!(kubectls.finds(Tool::Helm), None, "what is set is meant");
}
