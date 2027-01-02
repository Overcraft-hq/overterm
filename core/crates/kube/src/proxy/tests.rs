//! Proxies as the app has them.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use overterm_kube_rows::problem::{Problem, Why};
use overterm_platform::process::warden::Guard;
use overterm_platform::process::{Cancel, Environment, Processes};
use overterm_platform::{App, Folder, Platform};

use super::Proxy;
use crate::told::Lets;
use crate::{Context, Contexts, Kubeconfigs, Kubectl, told};

mod real;
#[cfg(windows)]
mod rights;
pub(crate) mod server;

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
        self.open_to(kubectl, context, Lets::Cluster)
    }

    fn open_to(&self, kubectl: &Kubectl, context: &str, lets: Lets) -> Result<Proxy, Problem> {
        let context = self.context(context);
        let cancel = Cancel::new();
        Proxy::open(&self.platform, &self.processes, kubectl, &context, lets, &cancel)
    }

    /// A program that says something and ends.
    pub fn program(&self, path: &str, says: &str) -> PathBuf {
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
    let folder = world.platform.folders().path(Folder::Runtime);
    let (a, b) = (super::socket(folder), super::socket(folder));
    assert_ne!(a, b);
    assert_eq!(a.parent(), Some(folder));
    assert!(a.file_name().unwrap().len() <= 30, "{}", a.display());
}

/// Gives everybody in a folder what a policy may give them, and in what is made in it.
fn open_to_everybody(folder: &std::path::Path) {
    #[cfg(unix)]
    std::fs::set_permissions(folder, std::os::unix::fs::PermissionsExt::from_mode(0o777)).unwrap();
    #[cfg(windows)]
    {
        let mut icacls = std::process::Command::new("icacls");
        let given = icacls.arg(folder).args(["/grant", "*S-1-1-0:(OI)(CI)(W)"]).output().unwrap();
        assert!(given.status.success(), "{given:?}");
    }
}

#[test]
fn a_folder_that_others_get_into_gets_no_proxy() {
    let world = World::new(PLAIN);
    world.program("bin/kubectl", "error: context \"shop\" does not exist");
    let kubectl = world.found(None, "bin").unwrap();
    let folder = world.platform.folders().make(Folder::Runtime).unwrap();
    assert_eq!(
        world.open(&kubectl, "shop").unwrap_err(),
        Problem::NotStarted(Some(Why::NoContext))
    );
    open_to_everybody(&folder);
    let why = world.open(&kubectl, "shop").unwrap_err();
    assert_eq!(why, Problem::OpenToOthers { folder: folder.display().to_string() });
    assert!(why.said("shop").contains(folder.to_str().unwrap()));
}

#[test]
fn a_folder_with_too_long_a_path_is_said_before_anything_is_started() {
    let world = World::new(PLAIN);
    world.program("bin/kubectl", "error: context \"shop\" does not exist");
    let kubectl = world.found(None, "bin").unwrap();
    let context = world.context("shop");
    let open = |folder: &std::path::Path| {
        let (processes, cancel) = (&world.processes, Cancel::new());
        Proxy::open_in(folder, processes, &kubectl, &context, Lets::Cluster, &cancel).unwrap_err()
    };
    // Letters that are two bytes each: it is bytes that count, on every system.
    let long = world.home.join("ö".repeat(super::LONGEST_PATH / 2));
    let why = open(&long);
    let folder = long.display().to_string();
    assert_eq!(why, Problem::PathTooLong { folder: folder.clone(), most: super::LONGEST_PATH });
    assert!(why.said("shop").contains(&folder), "{}", why.said("shop"));
    // The longest that may be, and one byte more. Neither is there: only the first is tried.
    let root = if cfg!(windows) { "C:\\" } else { "/" };
    let name = super::socket(std::path::Path::new("")).as_os_str().len();
    let left = super::LONGEST_PATH - name - 1 - root.len();
    // The numbers go on, so the name may get one longer meanwhile.
    let longest = open(std::path::Path::new(&format!("{root}{}", "k".repeat(left - 1))));
    assert_eq!(longest, Problem::NotStarted(Some(Why::NoContext)));
    let more = open(std::path::Path::new(&format!("{root}{}", "k".repeat(left + 1))));
    assert!(matches!(more, Problem::PathTooLong { .. }), "{more:?}");
}

/// A `kubectl` that leaves its socket open to others: the installed one doesn't, on
/// these systems.
#[cfg(unix)]
#[test]
fn a_socket_that_others_may_open_is_never_asked_at() {
    use crate::Way;
    use crate::ways::tests::until;
    use std::os::unix::fs::PermissionsExt;

    let world = World::new(PLAIN);
    let path = world.home.join("kubectl");
    let kubectl = |mode: &str| {
        let listens = "my $s = IO::Socket::UNIX->new(Local => $ARGV[0], Listen => 1) or die; \
                       chmod oct($ARGV[1]), $ARGV[0]; $| = 1; \
                       print \"Starting to serve on $ARGV[0]\\n\"; sleep 600";
        let script = format!(
            "#!/bin/sh\nfor word in \"$@\"; do case \"$word\" in --unix-socket=*) \
             socket=\"${{word#--unix-socket=}}\";; esac; done\n\
             exec /usr/bin/perl -MIO::Socket::UNIX -e '{listens}' \"$socket\" {mode}\n"
        );
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, PermissionsExt::from_mode(0o755)).unwrap();
        world.found(path.to_str(), "bin").unwrap()
    };
    let folder = world.platform.folders().path(Folder::Runtime).display().to_string();
    let why = world.open(&kubectl("0777"), "shop").unwrap_err();
    assert_eq!(why, Problem::OpenToOthers { folder });
    until("it is ended", || world.processes.running().is_empty());

    let proxy = world.open(&kubectl("0700"), "shop").unwrap();
    assert!(proxy.is_running());
}
