//! AWS profiles, resolved to the keys a request is signed with (Swift's
//! `AWSProfile` and its export): `~/.aws/credentials` and `~/.aws/config`
//! read under the home the app's platform names — a scratch one in an
//! isolated run —, and a profile with no key there (SSO, a
//! `credential_process`, a role) resolved by the person's own AWS CLI
//! (`aws configure export-credentials`), run through overterm-platform. What
//! the CLI gives is kept in memory only, until a minute before it expires:
//! never on disk, never in a log.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use overterm_database::result::DatabaseError;
use overterm_platform::process::{Command, Environment, Exit, Run, Runner};
use serde_json::Value;
use zeroize::Zeroizing;

use crate::http::AwsCredentials;

/// An INI file's sections, each its keys.
pub type Ini = BTreeMap<String, BTreeMap<String, String>>;

/// `~/.aws`'s INI: `[section]`, `key = value`, `#` and `;` comments.
pub fn ini(text: &str) -> Ini {
    let mut sections = Ini::new();
    let mut current: Option<String> = None;
    for raw in text.split(['\n', '\r']) {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') && line.len() >= 2 {
            current = Some(line[1..line.len() - 1].trim().to_owned());
            continue;
        }
        let (Some(section), Some((key, value))) = (&current, line.split_once('=')) else {
            continue;
        };
        sections
            .entry(section.clone())
            .or_default()
            .insert(key.trim().to_owned(), value.trim().to_owned());
    }
    sections
}

/// The profiles `~/.aws/config` names (`[profile x]`, `[default]`): SSO ones
/// are only there.
pub fn config_profiles(config: &Ini) -> Vec<String> {
    config
        .keys()
        .filter_map(|section| {
            if section == "default" {
                return Some(section.clone());
            }
            section.strip_prefix("profile ").map(|it| it.trim().to_owned())
        })
        .collect()
}

/// A profile's region, from `~/.aws/config`.
fn region(config: &Ini, profile: &str) -> Option<String> {
    let section =
        if profile == "default" { "default".to_owned() } else { format!("profile {profile}") };
    config.get(&section).or_else(|| config.get(profile))?.get("region").cloned()
}

/// `export-credentials --format process`'s JSON: the key, its secret, the
/// session token, and when it expires (seconds since 1970).
pub fn parse_export(text: &str, region: Option<String>) -> Option<(AwsCredentials, Option<i64>)> {
    let object: Value = serde_json::from_str(text).ok()?;
    let key = object.get("AccessKeyId")?.as_str().filter(|it| !it.is_empty())?;
    let secret = object.get("SecretAccessKey")?.as_str().filter(|it| !it.is_empty())?;
    let expires = object
        .get("Expiration")
        .and_then(Value::as_str)
        .and_then(|it| it.parse::<jiff::Timestamp>().ok())
        .map(jiff::Timestamp::as_second);
    let token =
        object.get("SessionToken").and_then(Value::as_str).map(|it| Zeroizing::new(it.to_owned()));
    Some((
        AwsCredentials {
            access_key: key.to_owned(),
            secret_key: Zeroizing::new(secret.to_owned()),
            session_token: token,
            region,
        },
        expires,
    ))
}

/// How the person's AWS CLI is run.
#[derive(Clone)]
pub struct AwsCli {
    pub runner: Runner,
    pub environment: Environment,
    /// Another program in the CLI's place: a test's stand-in.
    pub program: Option<PathBuf>,
}

impl AwsCli {
    /// The CLI's places: a GUI app's PATH has no Homebrew.
    pub const CANDIDATES: [&str; 4] =
        ["/opt/homebrew/bin/aws", "/usr/local/bin/aws", "/usr/bin/aws", "/usr/local/aws-cli/aws"];

    fn program(&self) -> Option<PathBuf> {
        self.program
            .clone()
            .or_else(|| Self::CANDIDATES.iter().map(PathBuf::from).find(|it| is_executable(it)))
    }
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata().is_ok_and(|it| it.is_file() && it.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

fn now() -> i64 {
    jiff::Timestamp::now().as_second()
}

/// The app's AWS profiles.
pub struct AwsProfiles {
    home: PathBuf,
    /// `None` in an isolated run or a test that runs none: never the CLI.
    cli: Option<AwsCli>,
    exported: Mutex<BTreeMap<String, (AwsCredentials, Option<i64>)>>,
}

impl AwsProfiles {
    /// `home`: the platform's home (a scratch one in an isolated run).
    pub fn new(home: impl Into<PathBuf>, cli: Option<AwsCli>) -> AwsProfiles {
        AwsProfiles { home: home.into(), cli, exported: Mutex::new(BTreeMap::new()) }
    }

    fn read(&self, file: &str) -> Ini {
        ini(&std::fs::read_to_string(self.home.join(".aws").join(file)).unwrap_or_default())
    }

    /// A profile's keys from the file, else what the CLI exported for it
    /// while that holds.
    pub fn load(&self, name: &str) -> Option<AwsCredentials> {
        let profile = if name.is_empty() { "default" } else { name };
        let credentials = self.read("credentials");
        let config = self.read("config");
        let section = credentials.get(profile);
        let pair = section
            .and_then(|it| Some((it.get("aws_access_key_id")?, it.get("aws_secret_access_key")?)));
        let Some((key, secret)) = pair else { return self.cached(profile) };
        Some(AwsCredentials {
            access_key: key.clone(),
            secret_key: Zeroizing::new(secret.clone()),
            session_token: section
                .and_then(|it| it.get("aws_session_token"))
                .map(|it| Zeroizing::new(it.clone())),
            region: region(&config, profile),
        })
    }

    fn cached(&self, profile: &str) -> Option<AwsCredentials> {
        let mut held = self.exported.lock().unwrap_or_else(PoisonError::into_inner);
        let (credentials, expires) = held.get(profile)?;
        if expires.is_some_and(|it| it - 60 <= now()) {
            held.remove(profile);
            return None;
        }
        Some(credentials.clone())
    }

    /// The profiles `~/.aws/credentials` has, and `~/.aws/config`'s.
    pub fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.read("credentials").into_keys().collect();
        names.extend(config_profiles(&self.read("config")));
        names.sort();
        names.dedup();
        names
    }

    /// The keys of `name`: from the file, a cached export, or a new one from
    /// the AWS CLI; why not, in the person's words.
    pub async fn resolve(&self, name: &str) -> Result<AwsCredentials, DatabaseError> {
        if let Some(found) = self.load(name) {
            return Ok(found);
        }
        let profile = if name.is_empty() { "default" } else { name };
        let Some(cli) = &self.cli else {
            return Err(DatabaseError::failed(format!(
                "No access key for the AWS profile “{profile}” in ~/.aws/credentials — a test run doesn't ask the AWS CLI."
            )));
        };
        let Some(program) = cli.program() else {
            return Err(DatabaseError::failed(format!(
                "The AWS profile “{profile}” has no access key in ~/.aws/credentials, and the AWS CLI isn't installed to resolve it (SSO, credential_process)."
            )));
        };
        let command = Command::new(program, cli.environment.clone())
            .args(["configure", "export-credentials", "--profile", profile, "--format", "process"])
            .directory(&self.home);
        let finished = cli
            .runner
            .run(Run::new(command).timeout(Some(Duration::from_secs(30))))
            .await
            .map_err(|error| {
                DatabaseError::failed(format!("The AWS CLI couldn't start: {error}"))
            })?;
        if finished.exit != Exit::Code(0) {
            let said = String::from_utf8_lossy(&finished.stderr).trim().to_owned();
            let said = if said.is_empty() { ".".to_owned() } else { format!(": {said}") };
            return Err(DatabaseError::failed(format!(
                "The AWS CLI couldn't give credentials for “{profile}”{said} An SSO profile signs in with aws sso login."
            )));
        }
        let output = Zeroizing::new(String::from_utf8_lossy(&finished.stdout).into_owned());
        let Some((credentials, expires)) =
            parse_export(&output, region(&self.read("config"), profile))
        else {
            return Err(DatabaseError::failed(format!(
                "The AWS CLI's answer for “{profile}” had no access key."
            )));
        };
        self.exported
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(profile.to_owned(), (credentials.clone(), expires));
        Ok(credentials)
    }
}
