//! The preview's releases, apart from the Swift app's (docs/rust.md, Updates).
//!
//! The Swift app asks `releases/latest`, which GitHub answers with the newest
//! release that is neither a draft nor a pre-release. The preview's releases
//! are always pre-releases, tagged `preview-v<version>`, so it never sees one;
//! and the preview asks for the list and takes only its own tags, so it never
//! sees the Swift app's.

use serde::Deserialize;
use serde_json::Value;

use crate::version;

/// The preview's tags: `preview-v3.0.0-preview.1`.
pub const TAG_PREFIX: &str = "preview-v";

/// The repository the releases are published in.
pub const REPOSITORY: &str = "Overcraft-hq/overterm";

/// The list's request: the newest thirty, which hold the preview's newest
/// however many of the Swift app's came after it.
pub fn releases_path() -> String {
    format!("/repos/{REPOSITORY}/releases?per_page=30")
}

/// One release of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Published {
    pub tag: String,
    /// The tag without [`TAG_PREFIX`].
    pub version: String,
    /// Its page, to send a person to when nothing can be installed.
    pub page: Option<String>,
    pub assets: Vec<Asset>,
}

/// One file of a release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asset {
    pub name: String,
    /// Where it is downloaded from (GitHub's `browser_download_url`).
    pub url: String,
    /// Its size in bytes, as GitHub says it.
    pub size: u64,
    /// GitHub's SHA-256 of it, lowercase hex, when it says one.
    pub digest: Option<String>,
}

#[derive(Deserialize)]
struct RawRelease {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    assets: Vec<RawAsset>,
}

#[derive(Deserialize)]
struct RawAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    digest: Option<String>,
}

/// The preview's published releases in `GET /repos/…/releases`' answer: its
/// own tags only, never a draft, and only pre-releases — a release of the tag
/// that isn't one was published by hand and is nobody's update. An entry that
/// doesn't read is passed over; an answer that isn't a list is an error.
pub fn parse_releases(data: &[u8]) -> Result<Vec<Published>, serde_json::Error> {
    let entries: Vec<Value> = serde_json::from_slice(data)?;
    Ok(entries
        .into_iter()
        .filter_map(|entry| serde_json::from_value::<RawRelease>(entry).ok())
        .filter(|raw| !raw.draft && raw.prerelease)
        .filter_map(|raw| {
            let version = raw.tag_name.strip_prefix(TAG_PREFIX)?.to_owned();
            if version.is_empty() {
                return None;
            }
            let assets = raw
                .assets
                .into_iter()
                .map(|asset| Asset {
                    digest: asset
                        .digest
                        .as_deref()
                        .and_then(|it| it.strip_prefix("sha256:"))
                        .and_then(crate::release::sha256_hex),
                    name: asset.name,
                    url: asset.browser_download_url,
                    size: asset.size,
                })
                .collect();
            Some(Published { tag: raw.tag_name, version, page: raw.html_url, assets })
        })
        .collect())
}

/// The newest release after `current`, if there is one.
pub fn newest<'a>(releases: &'a [Published], current: &str) -> Option<&'a Published> {
    releases
        .iter()
        .filter(|it| version::is_newer(&it.version, current))
        .max_by(|a, b| version::compare(&a.version, &b.version))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_previews_published_pre_releases() {
        let json = br#"[
            {"tag_name":"v1.7.0","prerelease":false,"assets":[]},
            {"tag_name":"preview-v3.0.0-preview.3","draft":true,"prerelease":true,"assets":[]},
            {"tag_name":"preview-v3.0.0-preview.2","prerelease":true,"html_url":"https://example.invalid/2",
             "assets":[{"name":"a.deb","browser_download_url":"https://example.invalid/a.deb","size":3,"digest":"sha256:ABABABABABABABABABABABABABABABABABABABABABABABABABABABABABABABAB"}]},
            {"tag_name":"preview-v3.0.0-preview.1","prerelease":true,"assets":[]},
            {"tag_name":"preview-v3.0.0-preview.9","prerelease":false,"assets":[]},
            {"tag_name":"preview-v","prerelease":true,"assets":[]},
            {"name":"no tag"}
        ]"#;
        let releases = parse_releases(json).expect("a list");
        assert_eq!(
            releases.iter().map(|it| it.version.as_str()).collect::<Vec<_>>(),
            ["3.0.0-preview.2", "3.0.0-preview.1"]
        );
        assert_eq!(releases[0].assets[0].digest.as_deref(), Some(&*"ab".repeat(32)));
        assert_eq!(
            newest(&releases, "3.0.0-preview.1").map(|it| &*it.version),
            Some("3.0.0-preview.2")
        );
        assert_eq!(newest(&releases, "3.0.0-preview.2"), None);
        assert_eq!(newest(&releases, "0.0.0").map(|it| &*it.version), Some("3.0.0-preview.2"));
        assert!(parse_releases(b"{}").is_err());
    }
}
