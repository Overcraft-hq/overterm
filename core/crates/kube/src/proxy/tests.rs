//! Proxies as the app has them.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use overterm_kube_rows::problem::{Problem, Why};
use overterm_platform::process::warden::Guard;
use overterm_platform::process::{Cancel, Environment, Processes};
use overterm_platform::{App, Folder, Platform};

use super::Proxy;
use crate::{Context, Contexts, Kubeconfigs, Kubectl, told};

mod real;
#[cfg(windows)]
mod rights;
mod server;

/// A run of the test's own, with contexts of its own.
pub(crate) struct World {
    pub platform: Platform,
    pub processes: Processes,
    pub home: PathBuf,
    pub environment: Environment,
}

/// Ends what a test has started, as the app does when it quits. A proxy that is let go
/// of on another thread would outlive the tests otherwise.
impl Drop for World {
    fn drop(&mut self) {
        self.processes.shutdown(Duration::from_secs(5));
    }
}

impl World {
    pub fn new(kubeconfig: &str) -> Self {
        let platform = Platform::isolated(App::OVERTERM).unwrap();
        let home = platform.folders().make(Folder::Home).unwrap();
        std::fs::write(home.join("contexts"), kubeconfig).unwrap();
        let environment = platform.environment().with("KUBECONFIG", home.join("contexts"));
        Self { processes: Processes::new(Guard::Nobody).unwrap(), platform, home, environment }
    }

    pub fn contexts(&self) -> Contexts {
        let mut files = Kubeconfigs::of(&self.platform, &self.environment, &[]);
        files.read(&BTreeMap::new(), SystemTime::now()).contexts
    }

    fn context(&self, name: &str) -> Context {
        self.contexts().get(name).expect("such a context").clone()
    }

    /// The `kubectl` that is installed. GitHub's machines for Linux and Windows have
    /// one, and there it is a fault to have none.
    pub fn has_kubectl(&self) -> Option<Kubectl> {
        let found = Kubectl::find(&self.platform, &self.environment, None).ok();
        let must = std::env::var_os("GITHUB_ACTIONS").is_some() && !cfg!(target_os = "macos");
        assert!(found.is_some() || !must, "there is no kubectl on this machine");
        if found.is_none() {
            eprintln!("not tried: there is no kubectl");
        }
        found
    }

    fn open(&self, kubectl: &Kubectl, context: &str) -> Result<Proxy, Problem> {
        let context = self.context(context);
        Proxy::open(&self.platform, &self.processes, kubectl, &context, &Cancel::new())
    }

    /// A program that says something and ends.
    fn program(&self, path: &str, says: &str) -> PathBuf {
        let path = self.home.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let script = format!("#!/bin/sh\necho '{says}' >&2\nexit 1\n");
            std::fs::write(&path, script).unwrap();
            std::fs::set_permissions(&path, PermissionsExt::from_mode(0o755)).unwrap();
            path
        }
        #[cfg(windows)]
        {
            let path = path.with_extension("cmd");
            std::fs::write(&path, format!("@echo {says} 1>&2\r\n@exit /b 1\r\n")).unwrap();
            path
        }
    }

    fn found(&self, set: Option<&str>, path: &str) -> Result<Kubectl, Problem> {
        let environment = self.environment.clone().with("PATH", self.home.join(path));
        Kubectl::find(&self.platform, &environment, set)
    }
}

const PLAIN: &str = "contexts: [{name: shop, context: {cluster: shop, user: nobody}}]\n";

#[test]
fn a_persons_own_kubectl_goes_before_the_one_in_path() {
    let world = World::new(PLAIN);
    let in_path = world.program("bin/kubectl", "error: context \"shop\" does not exist");
    let own = world.program("own/my-kubectl", "error: dial tcp: connection refused");
    let why = |set: Option<&str>, path: &str| {
        let kubectl = world.found(set, path)?;
        Ok(world.open(&kubectl, "shop").expect_err("it ends at once"))
    };
    assert_eq!(why(None, "bin"), Ok(Problem::NotStarted(Some(Why::NoContext))));
    let tilde = format!("~/own/{}", own.file_name().unwrap().to_str().unwrap());
    for set in [own.to_str().unwrap(), &tilde, "~/own/my-kubectl"] {
        assert_eq!(why(Some(set), "bin"), Ok(Problem::NotStarted(Some(Why::NotReached))), "{set}");
    }
    for unset in ["", "  "] {
        assert_eq!(why(Some(unset), "bin"), Ok(Problem::NotStarted(Some(Why::NoContext))));
    }
    // One that isn't there isn't made up for by another.
    assert_eq!(why(Some("~/gone/kubectl"), "bin"), Err(Problem::NoKubectl));
    assert_eq!(why(Some("kubectl"), "bin"), Err(Problem::NoKubectl), "a name is no path");
    assert!(in_path.exists());
    // Where Docker Desktop's cousin puts it, though no PATH says so.
    world.program(".rd/bin/kubectl", "error: context \"shop\" does not exist");
    assert!(world.found(None, "empty").is_ok());
}

#[test]
fn what_cant_sign_in_isnt_started() {
    let world = World::new(
        "contexts:
- {name: terminal, context: {cluster: shop, user: terminal}}
- {name: gone, context: {cluster: shop, user: gone}}
- {name: there, context: {cluster: shop, user: there}}
- {name: beside, context: {cluster: shop, user: beside}}
- {name: browser, context: {cluster: shop, user: browser}}
users:
- {name: terminal, user: {exec: {command: sign-in, interactiveMode: Always}}}
- {name: gone, user: {exec: {command: sign-in-gone, installHint: brew install it}}}
- {name: there, user: {exec: {command: sign-in}}}
- {name: beside, user: {exec: {command: ./bin/sign-in}}}
- {name: browser, user: {exec: {command: kubectl, args: [oidc-login]}}}
",
    );
    world.program("bin/kubectl", "error: context \"shop\" does not exist");
    world.program("bin/sign-in", "never run here");
    let kubectl = world.found(None, "bin").unwrap();
    let why = |context: &str| world.open(&kubectl, context).expect_err("it ends at once");
    let started = Problem::NotStarted(Some(Why::NoContext));
    assert_eq!(why("terminal"), Problem::NeedsTerminal);
    let gone = |program: &str, hint: Option<&str>| Problem::NotInstalled {
        program: program.into(),
        hint: hint.map(Into::into),
    };
    assert_eq!(why("gone"), gone("sign-in-gone", Some("brew install it")));
    assert_eq!(why("there"), started);
    assert_eq!(why("beside"), started, "from the kubeconfig's folder on");
    assert_eq!(why("browser"), gone("kubectl oidc-login", None));
    world.program("bin/kubectl-oidc_login", "never run here");
    assert_eq!(why("browser"), started);
}

#[test]
fn kubectl_reads_the_files_the_context_is_from_and_no_other() {
    let world = World::new(PLAIN);
    let context = world.context("shop");
    let base = Environment::empty()
        .with("KUBECONFIG", "/somewhere/else")
        .with("KUBERC", "on")
        .with("PATH", "/bin");
    let environment = told::environment(base, &context).unwrap();
    let all: Vec<_> = environment.iter().map(|(name, _)| name.to_str().unwrap()).collect();
    assert_eq!(all, ["KUBECONFIG", "KUBECTL_KUBERC", "KUBERC", "PATH"]);
    assert_eq!(environment.get("KUBECONFIG").unwrap(), world.home.join("contexts"));
    assert_eq!(environment.get("KUBERC").unwrap(), "off");
    assert_eq!(environment.get("KUBECTL_KUBERC").unwrap(), "false");
    assert_eq!(told::context(&context), "--context=shop");
}

#[test]
fn no_two_proxies_listen_at_the_same_place() {
    let world = World::new(PLAIN);
    let (a, b) = (super::socket(&world.platform).unwrap(), super::socket(&world.platform).unwrap());
    assert_ne!(a, b);
    let folder = world.platform.folders().path(Folder::Runtime);
    assert_eq!(a.parent(), Some(folder));
    assert!(a.file_name().unwrap().len() <= 30, "{}", a.display());
}
