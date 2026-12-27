//! A release as GitHub's API says it (Swift's `UpdateChecker.parse(latest:)`,
//! `sha256Hex`, `notesDigest`).

use serde::Deserialize;

/// The latest release: its version, page, DMG and the DMG's SHA-256.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    /// The tag without one leading `v`.
    pub version: String,
    /// Its page on GitHub.
    pub url: Option<String>,
    /// The first asset whose name ends in `.dmg`.
    pub dmg_name: Option<String>,
    /// The DMG's SHA-256, lowercase hex: GitHub's digest of the asset, else the
    /// line the release notes carry; none when neither says one.
    pub dmg_digest: Option<String>,
}

/// One asset of a release, as the API lists it.
#[derive(Clone, Debug, Deserialize)]
pub struct Asset {
    pub name: String,
    /// `sha256:<hex>`, on releases made since GitHub started saying it.
    #[serde(default)]
    pub digest: Option<String>,
}

#[derive(Deserialize)]
struct Latest {
    tag_name: String,
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    assets: Option<Vec<Asset>>,
    #[serde(default)]
    body: Option<String>,
}

/// `GET /repos/…/releases/latest`'s answer; an error when it isn't one
/// (no `tag_name`, an asset without a name, not JSON).
pub fn parse_latest(data: &[u8]) -> Result<Release, serde_json::Error> {
    let latest: Latest = serde_json::from_slice(data)?;
    let version = latest.tag_name.strip_prefix('v').unwrap_or(&latest.tag_name).to_owned();
    let dmg =
        latest.assets.as_deref().and_then(|it| it.iter().find(|it| it.name.ends_with(".dmg")));
    let digest = dmg.and_then(|asset| {
        asset_digest(asset)
            .or_else(|| latest.body.as_deref().and_then(|body| notes_digest(body, &asset.name)))
    });
    Ok(Release {
        version,
        url: latest.html_url,
        dmg_name: dmg.map(|it| it.name.clone()),
        dmg_digest: digest,
    })
}

/// GitHub's own digest of an asset, when it is a SHA-256.
pub fn asset_digest(asset: &Asset) -> Option<String> {
    asset.digest.as_deref()?.strip_prefix("sha256:").and_then(sha256_hex)
}

/// 64 hex digits, lowercased, with spaces and tabs around them; none for
/// anything else.
pub fn sha256_hex(text: &str) -> Option<String> {
    let hex = text.trim_matches(is_space).to_lowercase();
    (hex.len() == 64 && hex.bytes().all(|it| it.is_ascii_hexdigit())).then_some(hex)
}

/// Foundation's `whitespaces`: a tab, and Unicode's spaces (Zs).
fn is_space(c: char) -> bool {
    matches!(
        c,
        '\t' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}' | '\u{202f}' | '\u{205f}' | '\u{3000}'
    )
}

/// Foundation's `newlines`.
fn is_newline(c: char) -> bool {
    matches!(c, '\n' | '\u{b}' | '\u{c}' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// The release notes' line for `name` — "SHA-256 `Overterm-1.6.9.dmg`:
/// `<hex>`", as `Scripts/release-notes.sh` writes it; the first such line
/// whose digest reads.
pub fn notes_digest(body: &str, name: &str) -> Option<String> {
    let head = format!("SHA-256 `{name}`: `");
    body.split(is_newline).find_map(|line| {
        let start = line.find(&head)? + head.len();
        let rest = &line[start..];
        let end = rest.find('`')?;
        sha256_hex(&rest[..end])
    })
}
