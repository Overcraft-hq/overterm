//! The hosts whose TLS certificates aren't checked, a collection's own — a
//! local HTTPS server with a self-signed certificate, say — while every
//! other request is checked as Settings says (Swift's `APITLSExceptions`).
//! Kept in Overterm's own folder (`API/RelaxedTLS.json`), never in the
//! collection's files: whether to trust a server is this machine's call,
//! not the repository's. The file is the truth: every read looks at it
//! again, and every change reads it before writing, so one window never
//! writes back another's stale map.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};

use overterm_platform::kept;

use crate::mcp_config::lay_aside;
use crate::secrets::standardized;

pub struct TlsExceptions {
    pub file: PathBuf,
}

impl TlsExceptions {
    pub fn new(file: impl Into<PathBuf>) -> TlsExceptions {
        TlsExceptions { file: file.into() }
    }

    /// Collection root → its hosts, as the file says now; nothing when it
    /// isn't there or isn't the map Swift writes.
    fn read(&self) -> BTreeMap<String, BTreeSet<String>> {
        let Ok(text) = std::fs::read_to_string(&self.file) else { return BTreeMap::new() };
        let Ok(serde_json::Value::Object(map)) = serde_json::from_str(&text) else {
            return BTreeMap::new();
        };
        map.into_iter()
            .filter_map(|(root, hosts)| {
                let hosts = hosts.as_array()?;
                let hosts: Option<BTreeSet<String>> =
                    hosts.iter().map(|it| it.as_str().map(str::to_owned)).collect();
                Some((root, hosts?))
            })
            .collect()
    }

    /// The hosts not checked for the collection at `root`, lowercased.
    pub fn relaxed(&self, root: &Path) -> BTreeSet<String> {
        self.read().remove(&standardized(root)).unwrap_or_default()
    }

    pub fn is_relaxed(&self, host: &str, root: &Path) -> bool {
        self.relaxed(root).contains(&host.to_lowercase())
    }

    /// `host` let through for the collection at `root`, or checked again.
    pub fn set(&self, relaxed: bool, host: &str, root: &Path) -> io::Result<()> {
        let host = host.to_lowercase();
        if host.is_empty() {
            return Ok(());
        }
        let mut all = self.read();
        // What of it can be read goes on; the whole is kept beside it.
        lay_aside(&self.file, |text| {
            serde_json::from_str::<BTreeMap<String, BTreeSet<String>>>(text).is_ok()
        })?;
        let key = standardized(root);
        let hosts = all.entry(key.clone()).or_default();
        if relaxed {
            hosts.insert(host);
        } else {
            hosts.remove(&host);
        }
        if hosts.is_empty() {
            all.remove(&key);
        }
        let text = serde_json::to_string_pretty(&all).map_err(io::Error::other)?;
        kept::write(&self.file, text.as_bytes())
    }
}

/// The host of an HTTPS (or WSS) URL, lowercased; `None` for any other.
pub fn secure_host(url: &str) -> Option<String> {
    let url = url.trim();
    let (scheme, rest) = url.split_once("://")?;
    if !matches!(scheme.to_lowercase().as_str(), "https" | "wss") {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = authority.rsplit('@').next().unwrap_or_default();
    let host = if let Some(inner) = host.strip_prefix('[') {
        inner.split(']').next().unwrap_or_default()
    } else {
        host.split(':').next().unwrap_or_default()
    };
    (!host.is_empty() && !host.contains("{{")).then(|| host.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_host_is_let_through_for_one_collection() {
        let folder = tempfile::tempdir().unwrap();
        let exceptions = TlsExceptions::new(folder.path().join("API/RelaxedTLS.json"));
        let (one, two) = (Path::new("/work/a/api"), Path::new("/work/b/api"));
        assert!(exceptions.relaxed(one).is_empty());
        exceptions.set(true, "Local.Test", one).unwrap();
        assert!(exceptions.is_relaxed("local.test", one));
        assert!(!exceptions.is_relaxed("local.test", two), "another collection's checked");
        // Keyed by the collection's path as Swift's `standardizedFileURL` says
        // it: this system's own separators.
        let text = std::fs::read_to_string(&exceptions.file).unwrap();
        let kept: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(kept, serde_json::json!({ standardized(one): ["local.test"] }));
        exceptions.set(false, "local.test", one).unwrap();
        assert_eq!(std::fs::read_to_string(&exceptions.file).unwrap(), "{}");
    }

    #[test]
    fn a_file_that_cant_be_read_is_kept_beside_the_new_one() {
        let folder = tempfile::tempdir().unwrap();
        let exceptions = TlsExceptions::new(folder.path().join("RelaxedTLS.json"));
        let broken = r#"{"/work/b/api": ["b.test"], "/work/c/api": 1}"#;
        std::fs::write(&exceptions.file, broken).unwrap();
        let (one, two) = (Path::new("/work/a/api"), Path::new("/work/d/api"));
        exceptions.set(true, "a.test", one).unwrap();
        exceptions.set(true, "d.test", two).unwrap();
        assert!(exceptions.is_relaxed("a.test", one) && exceptions.is_relaxed("d.test", two));
        let all = exceptions.read();
        assert!(all.contains_key("/work/b/api"), "{all:?}");
        let names = std::fs::read_dir(folder.path()).unwrap().map(|it| it.unwrap().path());
        let aside: Vec<_> = names.filter(|it| *it != exceptions.file).collect();
        assert_eq!(aside.len(), 1, "{aside:?}");
        assert_eq!(std::fs::read_to_string(&aside[0]).unwrap(), broken);
    }

    #[test]
    fn an_https_urls_host() {
        assert_eq!(secure_host("https://User@Local.Test:8443/x?y").as_deref(), Some("local.test"));
        assert_eq!(secure_host("https://[::1]:8443/").as_deref(), Some("::1"));
        assert_eq!(secure_host("http://local.test/"), None);
        assert_eq!(secure_host("WSS://sock.test/x").as_deref(), Some("sock.test"));
        assert_eq!(secure_host("{{baseUrl}}/x"), None);
        assert_eq!(secure_host("https://{{host}}/x"), None);
    }
}
