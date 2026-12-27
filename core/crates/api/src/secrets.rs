//! An environment's secrets (Swift's `APISecretStore`): `vars:secret` names
//! a value the `.bru` never holds; it is kept in the system's store, one
//! item a collection, environment and name, under the Swift app's own
//! service and account — so either app reads what the other kept.

use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use overterm_platform::secrets::{Secret, SecretName, SecretStore};

pub struct EnvironmentSecrets {
    secrets: Arc<dyn SecretStore>,
    service: String,
}

/// A path as `URL.standardizedFileURL.path` gives it: `.` and `..` worked
/// out, no trailing slash, links not followed — and `/` between its parts
/// on Windows too (`C:/work/shop`), since it names a secret's item and a
/// target of `bru run`, never a file opened.
pub fn standardized(path: &Path) -> String {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    let text = out.to_string_lossy();
    if cfg!(windows) { text.replace('\\', "/") } else { text.into_owned() }
}

impl EnvironmentSecrets {
    /// The secrets under `<app id>.api-secrets`.
    pub fn open(secrets: Arc<dyn SecretStore>, app_id: &str) -> Self {
        EnvironmentSecrets { secrets, service: format!("{app_id}.api-secrets") }
    }

    fn name(&self, collection: &Path, environment: &str, name: &str) -> SecretName {
        SecretName::new(
            self.service.clone(),
            format!("{}|{environment}|{name}", standardized(collection)),
        )
    }

    pub fn value(&self, collection: &Path, environment: &str, name: &str) -> Option<String> {
        let secret = self.secrets.read(&self.name(collection, environment, name)).ok()??;
        secret.expose_text().map(str::to_owned)
    }

    /// Kept, or — none or empty — taken out.
    pub fn set(&self, value: Option<&str>, collection: &Path, environment: &str, name: &str) {
        let key = self.name(collection, environment, name);
        let _ = self.secrets.remove(&key);
        let Some(value) = value.filter(|it| !it.is_empty()) else { return };
        let label = format!("Overterm API secret: {name} ({environment})");
        let _ = self.secrets.write(&key, &label, &Secret::from(value.to_owned()));
    }
}

#[cfg(test)]
mod tests {
    use overterm_platform::secrets::MemorySecrets;

    use super::*;

    #[test]
    fn a_secret_is_kept_where_the_swift_app_keeps_it() {
        let memory = Arc::new(MemorySecrets::new());
        let store = EnvironmentSecrets::open(memory.clone(), "io.github.overcraft-hq.overterm");
        store.set(Some("s3cret"), Path::new("/work/shop/./api/../bruno"), "Local", "token");
        let kept = SecretName::new(
            "io.github.overcraft-hq.overterm.api-secrets",
            "/work/shop/bruno|Local|token",
        );
        assert_eq!(
            memory.read(&kept).ok().flatten().and_then(|it| it.expose_text().map(str::to_owned)),
            Some("s3cret".into())
        );
        assert_eq!(
            store.value(Path::new("/work/shop/bruno/"), "Local", "token"),
            Some("s3cret".into())
        );
        store.set(Some(""), Path::new("/work/shop/bruno"), "Local", "token");
        assert_eq!(store.value(Path::new("/work/shop/bruno"), "Local", "token"), None);
        assert!(memory.names().is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn on_windows_a_collection_is_named_with_slashes() {
        assert_eq!(standardized(Path::new(r"C:\work\shop\.\api\..\bruno\")), "C:/work/shop/bruno");
    }
}
