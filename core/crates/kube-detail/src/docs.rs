//! What a cluster itself says of its kinds and their fields: `kubectl explain`, for the
//! manifest that somebody writes.
//!
//! The server keeps one document for each group and version, and an index of them
//! ([`Index`]); [`Document`] is what is kept of one, and [`fields`] which field of which
//! kind a place in a manifest is. Schemas only: there is no object in them, and no value.
//!
//! - **Which path is asked is the server's word**, and it goes through our own proxy: only
//!   one under `/openapi/v3/` is taken.
//! - **All of it is bounded**: how much is read, how many schemas, how deep.

pub mod fields;
mod schema;

use std::collections::BTreeMap;
use std::fmt;

use serde_json::Value;

pub use schema::{Doc, Document, Field, Looked};

/// How much of an answer is read.
pub const INDEX_MOST: usize = 4 << 20;
pub const DOCUMENT_MOST: usize = 32 << 20;
pub const INDEX: &str = "/openapi/v3";

const PATHS: usize = 4_000;
const LONGEST: usize = 1_024;

/// A kind as a manifest names it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Named {
    /// Empty for the core group.
    pub group: String,
    pub version: String,
    /// `Deployment`.
    pub kind: String,
}

impl Named {
    /// `apps/v1` and `Deployment`.
    pub fn new(api_version: &str, kind: &str) -> Option<Self> {
        let (group, version) = match api_version.split_once('/') {
            Some((group, _)) if group.is_empty() => return None,
            Some((group, version)) => (group, version),
            None => ("", api_version),
        };
        let is_one = !version.is_empty() && !version.contains('/') && !kind.is_empty();
        is_one.then(|| Self { group: group.into(), version: version.into(), kind: kind.into() })
    }

    pub fn api_version(&self) -> String {
        match &*self.group {
            "" => self.version.clone(),
            group => format!("{group}/{}", self.version),
        }
    }

    /// What the index calls the document that has it.
    pub fn document(&self) -> String {
        match &*self.group {
            "" => format!("api/{}", self.version),
            group => format!("apis/{group}/{}", self.version),
        }
    }
}

impl fmt::Display for Named {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{} {}", self.kind, self.api_version())
    }
}

/// Which documents there are, and where. A path says by itself which version of the
/// document it is, so another one is another document.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Index(BTreeMap<String, String>);

impl Index {
    pub fn read(answer: &[u8]) -> Result<Self, String> {
        let not = || "The cluster's /openapi/v3 isn't the index that Kubernetes serves.".to_owned();
        let root: Value = serde_json::from_slice(answer).map_err(|_| not())?;
        let paths = root["paths"].as_object().ok_or_else(not)?;
        let one = |(name, it): (&String, &Value)| {
            let path = it["serverRelativeURL"].as_str().filter(|it| is_safe(it))?;
            Some((name.clone(), path.to_owned()))
        };
        Ok(Self(paths.iter().take(PATHS).filter_map(one).collect()))
    }

    pub fn path(&self, of: &Named) -> Option<&str> {
        self.0.get(&of.document()).map(String::as_str)
    }
}

/// Whether a path leads to one of its documents and nowhere else.
fn is_safe(path: &str) -> bool {
    let Some(rest) = path.strip_prefix("/openapi/v3/") else { return false };
    let own = rest.split('?').next().unwrap_or_default().to_ascii_lowercase();
    path.len() <= LONGEST
        && path.bytes().all(|it| it.is_ascii_graphic() && !matches!(it, b'\\' | b'#'))
        // As it stands, and as a server may read it.
        && !["%2e", "%2f", "%5c", "%25", "%3f"].iter().any(|it| own.contains(it))
        && own.split('/').all(|it| !matches!(it, "" | "." | ".."))
}

#[cfg(test)]
mod tests;
