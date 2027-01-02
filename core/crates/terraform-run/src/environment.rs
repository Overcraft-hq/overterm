//! Which of the person's variables terraform gets, by what it is run for.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use overterm_platform::process::Environment;

use crate::scratch::Scratch;

/// What terraform is run for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    /// To say something of what is in the folder: `fmt`, `validate`, `version`, and for
    /// an agent a state that is a file there. It gets what a program needs to run at all,
    /// a home of ours with nothing in it, and settings by which nothing is downloaded.
    ///
    /// This list says what stays. One of what goes would always miss a credential, and
    /// `validate` starts every provider of a checkout that may be anybody's.
    Reading,
    /// To download what is locked, and nothing else: as for reading, but by settings that
    /// take it from its registry, into the folder that the person shares between roots. Git
    /// gets a registry's modules over HTTPS alone, with no settings and no key of theirs.
    Fetching,
    /// To ask the backend and the clouds, as in the person's terminal: with their
    /// credentials, passed on unread, and without what is in [`changes_unseen`].
    Reaching,
}

/// What a program needs to run at all: where programs are, which letters and which
/// clock, who runs it, where short-lived files go.
#[cfg(not(windows))]
const KEPT: &[&str] =
    &["LANG", "LANGUAGE", "LOGNAME", "PATH", "SHELL", "TERM", "TMPDIR", "TZ", "USER"];

/// Without `SystemRoot` a program can't open a socket, and terraform talks to its
/// providers over one.
#[cfg(windows)]
const KEPT: &[&str] = &[
    "ComSpec",
    "PATH",
    "PATHEXT",
    "PROCESSOR_ARCHITECTURE",
    "ProgramFiles",
    "ProgramFiles(x86)",
    "ProgramW6432",
    "SystemDrive",
    "SystemRoot",
    "TEMP",
    "TMP",
    "USERNAME",
    "windir",
];

/// Where a version manager keeps its versions and which of them it takes. What is
/// called `terraform` may be a stand-in of its own, which goes by these. Its others
/// stay behind: a mirror's address may have a password in it.
const MANAGERS: [&str; 24] = [
    "ASDF_CONFIG_FILE",
    "ASDF_DATA_DIR",
    "ASDF_DEFAULT_TOOL_VERSIONS_FILENAME",
    "ASDF_DIR",
    "ASDF_TERRAFORM_VERSION",
    "MISE_CACHE_DIR",
    "MISE_CONFIG_DIR",
    "MISE_CONFIG_FILE",
    "MISE_DATA_DIR",
    "MISE_ENV",
    "MISE_GLOBAL_CONFIG_FILE",
    "MISE_INSTALLS_DIR",
    "MISE_STATE_DIR",
    "MISE_SYSTEM_DIR",
    "MISE_TERRAFORM_VERSION",
    "MISE_TRUSTED_CONFIG_PATHS",
    "TENV_ARCH",
    "TENV_ROOT",
    "TFENV_ARCH",
    "TFENV_CONFIG_DIR",
    "TFENV_ROOT",
    "TFENV_TERRAFORM_DEFAULT_VERSION",
    "TFENV_TERRAFORM_VERSION",
    "TFENV_VERSION_FILE",
];

/// Its helper for passwords is in the computer's settings, and ssh finds the person's keys
/// wherever `HOME` is.
const GITS: [(&str, &str); 3] =
    [("GIT_CONFIG_NOSYSTEM", "1"), ("GIT_TERMINAL_PROMPT", "0"), ("GIT_ALLOW_PROTOCOL", "https")];

fn is_same(one: &str, other: &str) -> bool {
    if cfg!(windows) { one.eq_ignore_ascii_case(other) } else { one == other }
}

fn is_kept(name: &OsStr) -> bool {
    let Some(name) = name.to_str() else { return false };
    // Which language, part by part.
    (cfg!(not(windows)) && name.starts_with("LC_"))
        || KEPT.iter().chain(&MANAGERS).any(|kept| is_same(kept, name))
}

/// What changes a command without anybody seeing it, and never reaches one: flags put
/// into it (`TF_CLI_ARGS_apply=-auto-approve`), a log with every value in it, a provider
/// put in by hand past the lock file's hashes, another workspace and another folder of
/// `init`'s, and so another state.
pub fn changes_unseen(name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    let is_family = |of: &str| name == of || name.starts_with(&format!("{of}_"));
    is_family("TF_CLI_ARGS")
        || is_family("TF_LOG")
        || matches!(&*name, "TF_REATTACH_PROVIDERS" | "TF_WORKSPACE" | "TF_DATA_DIR")
}

/// The files that terraform has its own settings from. One that a variable names is the only
/// one, as it takes the two names: the second where the first is empty. It is from the folder
/// that terraform runs in, if it isn't a full path. Otherwise they are those that are there
/// of the person's usual ones, OpenTofu's too, in the home that the run gets. Only a run with
/// [`Purpose::Reaching`] gets any of them.
///
/// They hold credentials: they are for `carried` to look for a provider's place in, which
/// keeps nothing else of them.
pub fn settings(of: &Environment) -> Vec<PathBuf> {
    let get = |name| of.get(name).filter(|it| !it.is_empty()).map(PathBuf::from);
    if let Some(named) = get("TF_CLI_CONFIG_FILE").or_else(|| get("TERRAFORM_CONFIG")) {
        return vec![named];
    }
    let (home, files, folder) = match cfg!(windows) {
        true => (get("APPDATA"), ["terraform.rc", "tofu.rc"], "terraform.d"),
        false => (get("HOME"), [".terraformrc", ".tofurc"], ".terraform.d"),
    };
    let Some(home) = home else { return Vec::new() };
    let mut all: Vec<PathBuf> = files.map(|it| home.join(it)).into();
    let mut folders = vec![home.join(folder)];
    if let Some(config) = get("XDG_CONFIG_HOME").filter(|_| !cfg!(windows)) {
        all.push(config.join("opentofu").join("tofurc"));
        folders.push(config.join("opentofu"));
    }
    for folder in folders {
        let inside = folder.read_dir().and_then(Iterator::collect::<Result<Vec<_>, _>>);
        match inside {
            Ok(inside) => {
                let mut inside: Vec<_> = inside.into_iter().map(|it| it.path()).collect();
                inside.retain(|it| is_settings(it));
                inside.sort();
                all.extend(inside);
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            // A folder is no file of settings that anybody can read: it is asked about.
            Err(_) => all.push(folder),
        }
    }
    all.retain(|it| it.symlink_metadata().is_ok());
    all
}

/// Whether terraform reads it of a folder of settings, but for the one that `terraform login`
/// writes: that holds tokens alone and is never opened.
fn is_settings(file: &Path) -> bool {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    (name.ends_with(".tfrc") || name.ends_with(".tfrc.json")) && name != "credentials.tfrc.json"
}

/// `workspace` is one that was found to be there; without one it is that which is selected
/// in `folder`, where terraform runs. `base` is the login shell's.
pub(crate) fn of(
    purpose: Purpose,
    workspace: Option<&str>,
    base: &Environment,
    folder: &Path,
    scratch: &Scratch,
) -> Environment {
    let mut environment = base.clone();
    match purpose {
        Purpose::Reading | Purpose::Fetching => {
            let is_fetching = purpose == Purpose::Fetching;
            environment
                .retain(|name, _| is_kept(name) || (is_fetching && name == "TF_PLUGIN_CACHE_DIR"));
            full_path(&mut environment);
            // Its versions are in the home it would now look for in ours.
            let home = base.get(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
            if environment.get("TENV_ROOT").is_none()
                && let Some(home) = home
            {
                environment.set("TENV_ROOT", Path::new(home).join(".tenv"));
            }
            for name in ["TENV_AUTO_INSTALL", "TFENV_AUTO_INSTALL"] {
                environment.set(name, "false");
            }
            let settings = if is_fetching { scratch.fetching() } else { scratch.settings() };
            environment.set("TF_CLI_CONFIG_FILE", settings);
            if is_fetching {
                for (name, value) in GITS {
                    environment.set(name, value);
                }
            }
            let homes: &[&str] = match cfg!(windows) {
                true => &["HOME", "USERPROFILE", "APPDATA", "LOCALAPPDATA"],
                false => &["HOME"],
            };
            for name in homes {
                environment.set(name, scratch.home());
            }
        }
        Purpose::Reaching => {
            environment.retain(|name, _| !changes_unseen(&name.to_string_lossy()));
        }
    }
    if let Some(workspace) = workspace {
        environment.set("TF_WORKSPACE", workspace);
    }
    // No call home, no question, and no advice on what to type next.
    environment.set("CHECKPOINT_DISABLE", "1");
    environment.set("TF_INPUT", "0");
    environment.set("TF_IN_AUTOMATION", "1");
    environment.set("TF_DATA_DIR", folder.join(".terraform"));
    if cfg!(windows) {
        // It stands in the checkout, and there Windows takes a program from it before
        // one of the person's.
        environment.set("NoDefaultCurrentDirectoryInExePath", "1");
    }
    environment
}

/// For a version manager that is asked which terraform a folder has: as for reading,
/// but with the person's home, where its versions are.
pub(crate) fn for_manager(base: &Environment) -> Environment {
    let homes = ["HOME", "USERPROFILE", "APPDATA", "LOCALAPPDATA"];
    let mut environment = base.clone();
    environment.retain(|name, _| {
        let is_home = |name: &str| {
            homes.iter().any(|home| is_same(home, name))
                || matches!(name, "XDG_CACHE_HOME" | "XDG_CONFIG_HOME" | "XDG_DATA_HOME")
                || name == "XDG_STATE_HOME"
        };
        is_kept(name) || name.to_str().is_some_and(is_home)
    });
    full_path(&mut environment);
    environment
}

/// Leaves only full folders in `PATH`: from the checkout, `.` is the checkout, and its
/// programs aren't the person's.
fn full_path(environment: &mut Environment) {
    let Some(path) = environment.get("PATH") else { return };
    let folders = std::env::split_paths(path).filter(|folder| folder.is_absolute());
    if let Ok(path) = std::env::join_paths(folders) {
        environment.set("PATH", path);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    const SECRET: &str = "acme-hunter2";

    #[test]
    fn whose_settings_terraform_has() {
        let of = |one: Option<&str>, other: Option<&str>| {
            let named = [("TF_CLI_CONFIG_FILE", one), ("TERRAFORM_CONFIG", other)];
            let named = named.into_iter().filter_map(|(name, it)| Some((name, it?)));
            settings(&named.fold(Environment::empty(), |all, (name, it)| all.with(name, it)))
        };
        assert!(of(None, None).is_empty());
        assert_eq!(of(Some("a"), Some("b")), [Path::new("a")]);
        assert_eq!(of(Some(""), Some("b")), [Path::new("b")]);
        assert!(of(Some(""), Some("")).is_empty());
    }

    #[test]
    fn the_usual_ones_where_no_variable_names_any() {
        let home = tempfile::tempdir().unwrap();
        let (name, files, folder) = match cfg!(windows) {
            true => ("APPDATA", ["terraform.rc", "tofu.rc"], "terraform.d"),
            false => ("HOME", [".terraformrc", ".tofurc"], ".terraform.d"),
        };
        let of = Environment::empty().with(name, home.path());
        assert!(settings(&of).is_empty(), "none is there");
        let folder = home.path().join(folder);
        std::fs::create_dir(&folder).unwrap();
        // The tokens' file isn't one to open.
        for name in ["b.tfrc", "a.tfrc.json", "credentials.tfrc.json", "checkpoint_signature"] {
            std::fs::write(folder.join(name), "").unwrap();
        }
        let more = [folder.join("a.tfrc.json"), folder.join("b.tfrc")];
        assert_eq!(settings(&of), more);
        let files = files.map(|it| home.path().join(it));
        for file in &files {
            std::fs::write(file, "").unwrap();
        }
        assert_eq!(settings(&of), [&files[..], &more].concat());
        assert_eq!(settings(&of.with("TF_CLI_CONFIG_FILE", "a")), [Path::new("a")]);
    }

    #[cfg(unix)]
    #[test]
    fn opentofus_own_place_counts_and_a_folder_that_cant_be_read() {
        use std::os::unix::fs::PermissionsExt as _;
        let home = tempfile::tempdir().unwrap();
        let config = home.path().join("config");
        let own = config.join("opentofu");
        std::fs::create_dir_all(&own).unwrap();
        let of = Environment::empty().with("HOME", home.path()).with("XDG_CONFIG_HOME", &config);
        for name in ["tofurc", "dev.tfrc", "credentials.tfrc.json"] {
            std::fs::write(own.join(name), "").unwrap();
        }
        assert_eq!(settings(&of), [own.join("tofurc"), own.join("dev.tfrc")]);

        let folder = home.path().join(".terraform.d");
        std::fs::create_dir(&folder).unwrap();
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o000)).unwrap();
        // Root reads it all the same.
        let is_shut = folder.read_dir().is_err();
        assert_eq!(settings(&of).contains(&folder), is_shut);
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o700)).unwrap();
    }

    /// What a shell may have, and nothing that reads may.
    const THEIRS: [&str; 34] = [
        "AWS_PROFILE",
        "AWS_SECRET_ACCESS_KEY",
        "ARM_CLIENT_SECRET",
        "CONSUL_HTTP_ADDR",
        "DATABASE_URL",
        "GITHUB_TOKEN",
        "GIT_ASKPASS",
        "GOOGLE_APPLICATION_CREDENTIALS",
        "HTTPS_PROXY",
        "KUBECONFIG",
        "KUBE_CONFIG_PATH",
        "MISE_GITHUB_TOKEN",
        "MISE_HTTP_PROXY",
        "OVERTERM_MCP_TOKEN",
        "PGPASSWORD",
        "SOMETHING_NOBODY_THOUGHT_OF",
        "SSH_AUTH_SOCK",
        "TENV_GITHUB_TOKEN",
        "TFENV_REMOTE",
        "TFE_TOKEN",
        "TF_ENCRYPTION",
        "TF_HTTP_PASSWORD",
        "TF_PLUGIN_CACHE_DIR",
        "TF_TOKEN_app_terraform_io",
        "TF_VAR_db_password",
        "VAULT_ADDR",
        "VAULT_TOKEN",
        "XDG_CONFIG_HOME",
        "aws_profile",
        "https_proxy",
        "npm_config__auth",
        // Near a kept one's name.
        "PATH_TO_KEY",
        "TERM_PROGRAM",
        "USER_TOKEN",
    ];
    const UNSEEN: [&str; 9] = [
        "TF_CLI_ARGS",
        "TF_CLI_ARGS_apply",
        "TF_CLI_ARGS_plan",
        "TF_DATA_DIR",
        "TF_LOG",
        "TF_LOG_CORE",
        "TF_LOG_PATH",
        "TF_REATTACH_PROVIDERS",
        "TF_WORKSPACE",
    ];

    #[test]
    fn what_downloads_has_no_credential_either() {
        let scratch = Scratch::new(root().join("scratch"));
        let of = |purpose| super::of(purpose, None, &hostile(), &root(), &scratch);
        let (reading, fetching) = (names(&of(Purpose::Reading)), names(&of(Purpose::Fetching)));
        let more: Vec<_> = fetching.difference(&reading).map(String::as_str).collect();
        let gits = ["GIT_ALLOW_PROTOCOL", "GIT_CONFIG_NOSYSTEM", "GIT_TERMINAL_PROMPT"];
        assert_eq!(more, [&gits[..], &["TF_PLUGIN_CACHE_DIR"]].concat());
        assert!(reading.is_subset(&fetching));
        let settings = of(Purpose::Fetching).get("TF_CLI_CONFIG_FILE").unwrap().to_owned();
        assert_eq!(Path::new(&settings), scratch.fetching());
    }

    fn root() -> PathBuf {
        Path::new(if cfg!(windows) { r"C:\work\acme" } else { "/work/acme" }).to_owned()
    }

    fn hostile() -> Environment {
        let folder = |name| root().join(name);
        let path = std::env::join_paths([folder("bin"), ".".into(), "bin".into(), "".into()]);
        THEIRS
            .iter()
            .chain(&UNSEEN)
            .map(|name| (*name, SECRET))
            .collect::<Environment>()
            .with("HOME", folder("home"))
            .with("USERPROFILE", folder("home"))
            .with("LANG", "en_US.UTF-8")
            .with("LC_ALL", "C")
            .with("PATH", path.unwrap())
            .with("TF_CLI_CONFIG_FILE", folder(".terraformrc"))
            .with("TFENV_ROOT", folder("tfenv"))
            .with("TFENV_AUTO_INSTALL", "true")
            .with("CHECKPOINT_DISABLE", "")
            .with("TF_INPUT", "1")
    }

    fn names(environment: &Environment) -> BTreeSet<String> {
        environment.iter().map(|(name, _)| name.to_str().unwrap().to_owned()).collect()
    }

    fn scratch() -> Scratch {
        Scratch::new(root().join("scratch"))
    }

    #[test]
    fn what_reads_has_nothing_to_reach_anybody_with() {
        let base = hostile();
        let environment = of(Purpose::Reading, None, &base, &root(), &scratch());
        let mut expected = BTreeSet::from(
            [
                "CHECKPOINT_DISABLE",
                "HOME",
                "PATH",
                "TENV_AUTO_INSTALL",
                "TENV_ROOT",
                "TFENV_AUTO_INSTALL",
                "TFENV_ROOT",
                "TF_CLI_CONFIG_FILE",
                "TF_DATA_DIR",
                "TF_INPUT",
                "TF_IN_AUTOMATION",
            ]
            .map(str::to_owned),
        );
        match cfg!(windows) {
            true => expected.extend(
                ["APPDATA", "LOCALAPPDATA", "NoDefaultCurrentDirectoryInExePath", "USERPROFILE"]
                    .map(str::to_owned),
            ),
            false => expected.extend(["LANG", "LC_ALL"].map(str::to_owned)),
        }
        assert_eq!(names(&environment), expected);
        assert!(environment.iter().all(|(_, value)| !value.to_string_lossy().contains(SECRET)));
        let get = |name| Path::new(environment.get(name).unwrap()).to_owned();
        assert_eq!(get("HOME"), root().join("scratch").join("home"));
        assert_eq!(get("TF_CLI_CONFIG_FILE"), root().join("scratch").join("terraformrc"));
        assert_eq!(get("TF_DATA_DIR"), root().join(".terraform"));
        assert_eq!(get("PATH"), root().join("bin"), "none that is the checkout's");
        assert_eq!(get("TENV_ROOT"), root().join("home").join(".tenv"));
        assert_eq!(get("TFENV_AUTO_INSTALL"), Path::new("false"), "nothing is downloaded");
        assert_eq!(get("TF_INPUT"), Path::new("0"));
        assert_eq!(get("CHECKPOINT_DISABLE"), Path::new("1"));
    }

    #[test]
    fn what_reaches_the_clouds_has_the_persons_but_what_nobody_would_see() {
        let base = hostile();
        let with = |workspace| of(Purpose::Reaching, workspace, &base, &root(), &scratch());
        let selected = with(None);
        for name in THEIRS {
            assert_eq!(selected.get(name), base.get(name), "{name}");
        }
        for name in ["HOME", "PATH", "TF_CLI_CONFIG_FILE", "TFENV_AUTO_INSTALL", "USERPROFILE"] {
            assert_eq!(selected.get(name), base.get(name), "{name}");
        }
        for name in UNSEEN.iter().filter(|name| **name != "TF_DATA_DIR") {
            assert_eq!(selected.get(name), None, "{name}");
        }
        assert_eq!(selected.get("TF_DATA_DIR").unwrap(), root().join(".terraform").as_os_str());
        assert_eq!(with(Some("live")).get("TF_WORKSPACE").unwrap(), "live");
    }

    #[test]
    fn a_manager_has_its_home_and_no_credential() {
        let environment = for_manager(&hostile());
        assert_eq!(environment.get("HOME").unwrap(), root().join("home").as_os_str());
        assert_eq!(environment.get("PATH").unwrap(), root().join("bin").as_os_str());
        for name in THEIRS.iter().chain(&UNSEEN).filter(|name| **name != "XDG_CONFIG_HOME") {
            assert_eq!(environment.get(name), None, "{name}");
        }
    }

    #[test]
    fn what_nobody_would_see() {
        assert!(UNSEEN.iter().all(|name| changes_unseen(name)));
        assert!(changes_unseen("tf_cli_args_apply"), "Windows takes it for the same");
        for name in ["TF_VAR_TF_LOG", "TF_LOGIN", "TF_CLI_ARGSX", "TF_CLI_CONFIG_FILE"] {
            assert!(!changes_unseen(name), "{name}");
        }
    }
}
