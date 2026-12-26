//! What a server's environment has, and what it never does.
//!
//! A server starts programs of its own, and what is in its environment is in
//! theirs. All but terraform-ls get the person's, as a terminal gives it.
//! terraform-ls runs `terraform`, which starts the checkout's providers:
//! neither gets a credential, nor a home folder that has any.

use std::ffi::OsStr;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use overterm_platform::process::Environment;

use crate::list::Spec;

/// Names a Terraform server never has, in any case: a whole one, `X*` for all
/// that begin with it, `*X` for all that end with it, `*X*` for all that have
/// it.
const TERRAFORM_LOSES: &[&str] = &[
    // The clouds', and what Terraform itself reads.
    "AWS_*",
    "GOOGLE_*",
    "CLOUDSDK_*",
    "ARM_*",
    "AZURE_*",
    "TF_TOKEN_*",
    "TF_CLOUD_*",
    "TF_VAR_*",
    "TF_HTTP_*",
    "VAULT_*",
    "CONSUL_HTTP_*",
    "TFE_*",
    "OCI_*",
    "ALICLOUD_*",
    "CLOUDFLARE_*",
    "DIGITALOCEAN_*",
    "HCLOUD_*",
    "LINODE_*",
    "SCW_*",
    "KUBE_*",
    "HELM_*",
    // Files that hold one, a provider put in by hand, the state's key, a
    // database's password.
    "KUBECONFIG",
    "DOCKER_AUTH_CONFIG",
    "TF_REATTACH_PROVIDERS",
    "TF_ENCRYPTION",
    "PG_CONN_STR",
    "PGPASSWORD",
    "PGPASSFILE",
    "PGSERVICEFILE",
    // Whatever says it is one.
    "*_TOKEN",
    "*_PASSWORD",
    "*_PASSWD",
    "*_API_KEY",
    "*_APIKEY",
    "*_ACCESS_KEY",
    "*_PRIVATE_KEY",
    "*_CREDENTIALS",
    "*_SECRET*",
    "SECRET*",
    // Not credentials: flags put into every command, logs with values in
    // them, another state.
    "TF_CLI_ARGS",
    "TF_CLI_ARGS_*",
    "TF_LOG",
    "TF_LOG_*",
    "TF_WORKSPACE",
    "TF_DATA_DIR",
];

/// A home with nothing in it and Terraform's settings, under the app's own.
#[derive(Debug, Clone)]
pub(crate) struct Scratch(PathBuf);

impl Scratch {
    /// Nothing is made before a Terraform server starts.
    pub(crate) fn new(folder: PathBuf) -> Self {
        Self(folder)
    }

    fn home(&self) -> PathBuf {
        self.0.join("home")
    }

    fn settings(&self) -> PathBuf {
        self.0.join("terraformrc")
    }

    /// Before each start: without them the server, and the terraform it runs,
    /// would have a home that isn't there and read settings that aren't.
    fn make(&self) -> io::Result<()> {
        fs::create_dir_all(self.home())?;
        #[cfg(unix)]
        for folder in [&self.0, &self.home()] {
            use std::os::unix::fs::PermissionsExt as _;
            fs::set_permissions(folder, fs::Permissions::from_mode(0o700))?;
        }
        // Whole at any time: another server may be reading it.
        let mut file = tempfile::NamedTempFile::new_in(&self.0)?;
        file.write_all(
            b"# Overterm's guarded run: no provider is downloaded.\n\
              provider_installation {\n  direct {\n    exclude = [\"*/*/*\"]\n  }\n}\n",
        )?;
        file.persist(self.settings()).map_err(|error| error.error)?;
        Ok(())
    }
}

/// A server's: `base`, the person's, with `path` for its `PATH`.
pub(crate) fn of(
    spec: &Spec,
    base: &Environment,
    path: &OsStr,
    scratch: &Scratch,
) -> io::Result<Environment> {
    let mut environment = base.clone();
    set(&mut environment, "PATH", path);
    // A server stands in the checkout, and there Windows takes a program from
    // it before one of the person's.
    if cfg!(windows) {
        set(&mut environment, "NoDefaultCurrentDirectoryInExePath", "1");
    }
    match spec.id {
        // A checkout may name a toolchain that isn't here, and rustup would
        // download it for the first `cargo` rust-analyzer runs, or for
        // rust-analyzer.
        "rust" => set(&mut environment, "RUSTUP_AUTO_INSTALL", "0"),
        _ if spec.is_terraform => {
            scratch.make()?;
            set(&mut environment, "CHECKPOINT_DISABLE", "1");
            set(&mut environment, "TF_CLI_CONFIG_FILE", scratch.settings());
            set(&mut environment, "HOME", scratch.home());
            if cfg!(windows) {
                set(&mut environment, "USERPROFILE", scratch.home());
                set(&mut environment, "APPDATA", scratch.home());
            }
            environment.retain(|name, _| {
                let name = name.to_string_lossy();
                !TERRAFORM_LOSES.iter().any(|pattern| is_named(&name, pattern))
            });
        }
        _ => {}
    }
    Ok(environment)
}

/// Windows doesn't tell `Path` from `PATH`: there it takes the other's place.
fn set(environment: &mut Environment, name: &str, value: impl AsRef<OsStr>) {
    if cfg!(windows) {
        environment.retain(|other, _| !other.eq_ignore_ascii_case(name));
    }
    environment.set(name, value.as_ref());
}

pub(crate) fn get<'a>(environment: &'a Environment, name: &str) -> Option<&'a OsStr> {
    environment.get(name).or_else(|| {
        let mut others = environment.iter().filter(|_| cfg!(windows));
        others.find(|(other, _)| other.eq_ignore_ascii_case(name)).map(|(_, value)| value)
    })
}

fn is_named(name: &str, pattern: &str) -> bool {
    let name = name.to_uppercase();
    match (pattern.strip_prefix('*'), pattern.strip_suffix('*')) {
        (Some(_), Some(_)) => name.contains(pattern.trim_matches('*')),
        (Some(end), None) => name.ends_with(end),
        (None, Some(beginning)) => name.starts_with(beginning),
        (None, None) => name == pattern,
    }
}

/// Folders of `PATH` that mean the same wherever one stands: a server stands
/// in the checkout, and `.` or an empty one would have it run the checkout's
/// programs.
pub(crate) fn full_folders(path: &OsStr) -> impl Iterator<Item = PathBuf> {
    std::env::split_paths(path).filter(|folder| Path::is_absolute(folder))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::list::SPECS;

    fn spec(id: &str) -> &'static Spec {
        SPECS.iter().find(|spec| spec.id == id).unwrap()
    }

    #[test]
    fn patterns_of_names() {
        for (name, pattern, is) in [
            ("AWS_PROFILE", "AWS_*", true),
            ("aws_profile", "AWS_*", true),
            ("MY_AWS_PROFILE", "AWS_*", false),
            ("GITHUB_TOKEN", "*_TOKEN", true),
            ("vault_token", "*_TOKEN", true),
            ("GITHUB_TOKEN_PATH", "*_TOKEN", false),
            ("ACME_SECRET_ID", "*_SECRET*", true),
            ("TF_LOG", "TF_LOG", true),
            ("TF_LOG_PATH", "TF_LOG", false),
        ] {
            assert_eq!(is_named(name, pattern), is, "{name} {pattern}");
        }
    }

    /// What a hostile shell has: each of these must be gone.
    const HOSTILE: &[&str] = &[
        "AWS_PROFILE",
        "AWS_SECRET_ACCESS_KEY",
        "GOOGLE_APPLICATION_CREDENTIALS",
        "ARM_CLIENT_SECRET",
        "TF_TOKEN_app_terraform_io",
        "GITHUB_TOKEN",
        "ACME_CLIENT_SECRET_ID",
        "KUBECONFIG",
        "TF_CLI_ARGS_apply",
        "TF_CLI_ARGS",
        "TF_LOG",
        "TF_LOG_PATH",
        "TF_REATTACH_PROVIDERS",
        "TF_WORKSPACE",
        "TF_DATA_DIR",
        "TF_VAR_db_password",
        "KUBE_CONFIG_PATH",
        "KUBE_CTX",
        "KUBE_CLIENT_KEY_DATA",
        "KUBE_HOST",
        "HELM_KUBETOKEN",
        "aws_secret_access_key",
        "vault_token",
        "acme_client_secret",
        "DATADOG_API_KEY",
        "MYSQL_PASSWORD",
        "SECRET_THING",
        "PGPASSWORD",
        "CONSUL_HTTP_ADDR",
        "TFE_ADDRESS",
    ];

    #[test]
    fn terraforms_server_has_no_credential_and_no_home_with_any() {
        let folder = tempfile::tempdir().unwrap();
        let scratch = Scratch::new(folder.path().join("scratch"));
        let base = HOSTILE.iter().map(|name| (*name, "acme-hunter2")).collect::<Environment>();
        let base = base
            .with("PATH", "/usr/bin")
            .with("HOME", "/Users/acme")
            .with("LANG", "en_US.UTF-8")
            .with("CHECKPOINT_DISABLE", "")
            .with("TF_CLI_CONFIG_FILE", "/Users/acme/.terraformrc");
        let environment = of(spec("terraform"), &base, "/bin".as_ref(), &scratch).unwrap();
        let names: BTreeSet<_> =
            environment.iter().map(|(name, _)| name.to_str().unwrap()).collect();
        let mut expected =
            BTreeSet::from(["PATH", "HOME", "LANG", "CHECKPOINT_DISABLE", "TF_CLI_CONFIG_FILE"]);
        if cfg!(windows) {
            expected.extend(["APPDATA", "NoDefaultCurrentDirectoryInExePath", "USERPROFILE"]);
        }
        assert_eq!(names, expected);
        assert_eq!(environment.get("PATH").unwrap(), "/bin");
        assert_eq!(environment.get("CHECKPOINT_DISABLE").unwrap(), "1");

        let home = PathBuf::from(environment.get("HOME").unwrap());
        assert_eq!(fs::read_dir(&home).unwrap().count(), 0);
        let settings = environment.get("TF_CLI_CONFIG_FILE").unwrap();
        assert!(fs::read_to_string(settings).unwrap().contains("exclude = [\"*/*/*\"]"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
            assert_eq!((mode(&home), mode(Path::new(settings))), (0o700, 0o600));
        }
        // And again, over the last one's.
        of(spec("terraform"), &base, "/bin".as_ref(), &scratch).unwrap();
    }

    #[test]
    fn the_others_have_the_persons() {
        let scratch = Scratch::new("/nowhere/at/all".into());
        let base = Environment::empty().with("PATH", "/a").with("GITHUB_TOKEN", "x");
        for server in SPECS.iter().filter(|spec| spec.id != "terraform") {
            let environment = of(server, &base, "/b".as_ref(), &scratch).unwrap();
            assert_eq!(environment.get("GITHUB_TOKEN").unwrap(), "x", "{}", server.id);
            assert_eq!(environment.get("PATH").unwrap(), "/b");
            let no_download = environment.get("RUSTUP_AUTO_INSTALL").is_some();
            assert_eq!(no_download, server.id == "rust");
        }
    }

    #[test]
    fn a_path_has_only_full_folders() {
        let root = if cfg!(windows) { "C:\\" } else { "/" };
        let folders = ["", ".", "bin", "node_modules/.bin"].map(PathBuf::from);
        let full = [Path::new(root).join("a"), Path::new(root).join("b")];
        let path = std::env::join_paths(folders.iter().chain(&full)).unwrap();
        assert_eq!(full_folders(&path).collect::<Vec<_>>(), full);
    }
}
