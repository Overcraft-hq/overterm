//! One revision of a release, read from its record because a person asked to see it: its
//! values, its manifest, its notes, each with what looks secret masked, or two revisions
//! side by side.
//!
//! The record is a Secret (or a ConfigMap) with one key: the release as JSON, zipped and in
//! base64. What comes out of here is masked already, and the record itself goes as soon as
//! it was read. A text of it is never part of an error, and [`Opened`] says of itself only
//! which release it is.

use std::fmt;
use std::io::Read as _;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use overterm_kube_rows::ask::Ask;
use overterm_kube_rows::kind::escaped;
use overterm_kube_rows::time;
use overterm_masking::names::is_secret;
use overterm_masking::{MASK, scrub, url};
use serde_json::{Map, Value};

use super::{Record, Storage};
use crate::history::compare::{Line, changed};
use crate::yaml;

/// As much as a record may be unzipped.
const LARGEST: u64 = 32 << 20;
/// A record as the API sends it: more than a Secret can hold.
pub const LONGEST: usize = 4 << 20;

/// What a revision says of its chart.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Chart {
    pub name: String,
    pub version: String,
    pub app_version: String,
}

impl fmt::Display for Chart {
    /// `web-1.2.3`, as `helm list` has it.
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.name)?;
        if !self.version.is_empty() {
            write!(f, "-{}", self.version)?;
        }
        Ok(())
    }
}

/// A revision as it may be shown.
#[derive(Clone, PartialEq, Eq)]
pub struct Opened {
    pub release: String,
    pub revision: u32,
    pub chart: Chart,
    /// Helm's word on it: `Install complete`, `Upgrade "web" failed: …`.
    pub summary: String,
    /// Milliseconds since 1970.
    pub deployed: Option<i64>,
    /// What the person gave, as YAML; empty where that is nothing.
    pub values: String,
    /// The chart's own with those over them.
    pub all_values: String,
    pub manifest: String,
    pub notes: String,
    /// The kinds of its objects, each once: the group and the name.
    pub kinds: Vec<(String, String)>,
    /// How many values were masked in each.
    pub masked: usize,
    pub all_masked: usize,
    /// The Secrets of the manifest.
    pub secrets: usize,
    /// Documents that couldn't be read whole, so that nothing in them could be masked.
    pub left_out: usize,
}

impl fmt::Debug for Opened {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "Opened({} v{})", self.release, self.revision)
    }
}

/// Why a record wasn't read, without a word of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unread {
    NoRecord,
    Broken,
    TooLarge,
}

impl fmt::Display for Unread {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Self::NoRecord => "The answer is no Helm release record.",
            Self::Broken => "The release record couldn't be read: it isn't in Helm's encoding.",
            Self::TooLarge => "The release record is larger than 32 MB unzipped: it isn't read.",
        })
    }
}

impl Record {
    /// The one record, by its name. Only for somebody who asked to see what is in it.
    pub fn ask(&self) -> Ask {
        let all = if self.storage == Storage::Secrets { "secrets" } else { "configmaps" };
        let (namespace, name) = (escaped(&self.namespace), escaped(&self.object));
        let path = format!("/api/v1/namespaces/{namespace}/{all}/{name}");
        Ask { path, accept: crate::JSON }
    }
}

/// The release in an answer to [`Record::ask`].
pub(super) struct Release(pub(super) Value);

impl Release {
    pub(super) fn read(answer: &[u8], storage: Storage) -> Result<Self, Unread> {
        let object: Value = serde_json::from_slice(answer).map_err(|_| Unread::NoRecord)?;
        let kind = if storage == Storage::Secrets { "Secret" } else { "ConfigMap" };
        let kept = object["data"]["release"].as_str().filter(|_| object["kind"] == kind);
        let kept = kept.ok_or(Unread::NoRecord)?;
        let decoded = |text: &[u8]| {
            let text: Vec<u8> =
                text.iter().copied().filter(|it| !it.is_ascii_whitespace()).collect();
            STANDARD.decode(text).map_err(|_| Unread::Broken)
        };
        // A Secret's values are in base64 whatever they are.
        let zipped = match storage {
            Storage::Secrets => decoded(&decoded(kept.as_bytes())?)?,
            Storage::ConfigMaps => decoded(kept.as_bytes())?,
        };
        let text = if zipped.starts_with(&[0x1f, 0x8b, 8]) {
            let mut text = Vec::new();
            let unzipped = flate2::read::GzDecoder::new(&*zipped).take(LARGEST + 1);
            { unzipped }.read_to_end(&mut text).map_err(|_| Unread::Broken)?;
            text
        } else {
            zipped
        };
        if text.len() as u64 > LARGEST {
            return Err(Unread::TooLarge);
        }
        let release: Value = serde_json::from_slice(&text).map_err(|_| Unread::Broken)?;
        if release.is_object() { Ok(Self(release)) } else { Err(Unread::Broken) }
    }

    pub(super) fn revision(&self) -> u32 {
        self.0["version"].as_u64().and_then(|it| it.try_into().ok()).unwrap_or(0)
    }

    pub(super) fn manifest(&self) -> Vec<Document<'_>> {
        documents(self.0["manifest"].as_str().unwrap_or(""))
    }
}

/// The revision that an answer to [`Record::ask`] has.
///
/// It takes a while for a large one: not for a thread that draws.
pub fn read(answer: &[u8], storage: Storage) -> Result<Opened, Unread> {
    let release = Release::read(answer, storage)?;
    let it = &release.0;
    let said = |value: &Value| clean(value.as_str().unwrap_or(""));
    let (info, chart) = (&it["info"], chart(&it["chart"]["metadata"]));
    let (mut few, mut all, mut objects) = (Mask::by_keys(), Mask::by_keys(), Mask::default());
    let nothing = Value::Null;
    let values = few.over(&it["config"], &nothing);
    let all_values = all.over(&laid_over(&it["chart"]["values"], &it["config"]), &nothing);
    let mut manifest = String::new();
    let (mut left_out, mut kinds) = (0, Vec::new());
    for document in release.manifest() {
        kinds.extend(document.kind().filter(|it| !kinds.contains(it)));
        manifest += "---\n";
        manifest.extend(document.source.map(|it| clean(it) + "\n"));
        match &document.object {
            Some(object) => manifest += &yaml::write(&objects.over(object, &nothing)),
            None => {
                left_out += 1;
                manifest += "# Left out: it couldn't be read whole, so nothing in it could be \
                             masked.\n";
            }
        }
    }
    let is_empty = |it: &Value| it.as_object().is_none_or(Map::is_empty);
    Ok(Opened {
        release: said(&it["name"]),
        revision: release.revision(),
        chart,
        summary: said(&info["description"]),
        deployed: info["last_deployed"].as_str().and_then(time::parse),
        values: if is_empty(&values) { String::new() } else { yaml::write(&values) },
        all_values: if is_empty(&all_values) { String::new() } else { yaml::write(&all_values) },
        manifest,
        kinds,
        notes: said(&info["notes"]),
        masked: few.count,
        all_masked: all.count,
        secrets: objects.secrets,
        left_out,
    })
}

/// By what its `Chart.yaml` says.
pub(super) fn chart(about: &Value) -> Chart {
    let said = |value: &Value| match value {
        // Written without quotes, `1.0` is a number.
        Value::Number(it) => it.to_string(),
        it => clean(it.as_str().unwrap_or("")),
    };
    Chart {
        name: said(&about["name"]),
        version: said(&about["version"]),
        app_version: said(&about["appVersion"]),
    }
}

/// What `new` has another than `old`: the person's values, then the manifest. Both are
/// masked together, so that a password that isn't the same any more says so, and not what
/// it is. None where nothing is another; against nothing all of it is new.
pub fn compare(old: Option<&[u8]>, new: &[u8], storage: Storage) -> Result<Vec<Line>, Unread> {
    let old = old.map(|it| Release::read(it, storage)).transpose()?;
    let new = Release::read(new, storage)?;
    let text = |it: &Release, other: Option<&Release>, side| {
        let mut text = String::from("# The person's values\n");
        let nothing = Value::Null;
        let values = other.map_or(&nothing, |it| &it.0["config"]);
        text += &yaml::write(&Mask::beside(side, true).over(&it.0["config"], values));
        let others = other.map(Release::manifest).unwrap_or_default();
        let mut documents = it.manifest();
        // Helm writes them by kind and name: here the same is beside the same.
        documents.sort_by_key(Document::name);
        for document in documents {
            text += "---\n";
            let Some(object) = &document.object else {
                text += "# Left out: it couldn't be read whole.\n";
                continue;
            };
            let name = document.name();
            let same = others.iter().find(|it| it.object.is_some() && it.name() == name);
            let same = same.and_then(|it| it.object.as_ref()).unwrap_or(&nothing);
            text += &yaml::write(&Mask::beside(side, false).over(object, same));
        }
        text
    };
    let before = old.as_ref().map(|it| text(it, Some(&new), "before")).unwrap_or_default();
    Ok(changed(&before, &text(&new, old.as_ref(), "after")))
}

/// The chart's values with the person's over them, map by map. Their `null` takes one away.
fn laid_over(own: &Value, given: &Value) -> Value {
    let (Value::Object(own), Value::Object(given)) = (own, given) else {
        return if given.is_object() { given.clone() } else { own.clone() };
    };
    let mut all = own.clone();
    for (key, value) in given {
        match (all.get(key), value) {
            (_, Value::Null) => drop(all.remove(key)),
            (Some(Value::Object(_)), Value::Object(_)) => {
                let laid = laid_over(&own[key], value);
                all.insert(key.clone(), laid);
            }
            _ => drop(all.insert(key.clone(), value.clone())),
        }
    }
    all.into()
}

/// One of a manifest.
pub(super) struct Document<'a> {
    /// `# Source: web/templates/deployment.yaml`.
    source: Option<&'a str>,
    /// `None` where it isn't read whole.
    pub(super) object: Option<Value>,
}

impl<'a> Document<'a> {
    fn read(lines: &[&'a str]) -> Self {
        Self {
            source: lines.iter().copied().find(|line| line.starts_with("# Source:")),
            object: yaml::read(&lines.join("\n")).filter(Value::is_object),
        }
    }

    /// The group and the kind, where it says both.
    pub(super) fn kind(&self) -> Option<(String, String)> {
        let [version, kind, ..] = self.name();
        let group = version.split_once('/').map_or("", |it| it.0);
        (!version.is_empty() && !kind.is_empty()).then(|| (group.to_owned(), kind))
    }

    pub(super) fn name(&self) -> [String; 4] {
        let it = self.object.as_ref().unwrap_or(&Value::Null);
        let of = [&it["apiVersion"], &it["kind"], &it["metadata"]["namespace"]];
        let [version, kind, namespace] = of.map(|it| it.as_str().unwrap_or("").to_owned());
        [version, kind, namespace, it["metadata"]["name"].as_str().unwrap_or("").to_owned()]
    }
}

/// Those with something in them.
pub(super) fn documents(manifest: &str) -> Vec<Document<'_>> {
    let mut parts: Vec<Vec<&str>> = vec![Vec::new()];
    for line in manifest.lines() {
        if line.trim_end() == "---" || line.starts_with("--- ") {
            parts.push(Vec::new());
        } else if let Some(part) = parts.last_mut() {
            part.push(line);
        }
    }
    let is_said = |part: &Vec<&str>| {
        part.iter().any(|line| !line.trim().is_empty() && !line.trim_start().starts_with('#'))
    };
    parts.iter().filter(|it| is_said(it)).map(|it| Document::read(it)).collect()
}

/// A text with nothing in it that has the look of a credential.
pub(super) fn clean(text: &str) -> String {
    scrub(&url::without_credentials(text)).into_owned()
}

/// Takes out what looks secret: a variable's value by the variable's name, all that a Secret
/// has, a credential in any text. In a release's values, which are of any shape, also what
/// is under a key that looks so, however deep.
#[derive(Default)]
pub(super) struct Mask {
    by_keys: bool,
    /// The word for a value that is another in what it is compared with.
    side: Option<&'static str>,
    count: usize,
    secrets: usize,
}

impl Mask {
    fn by_keys() -> Self {
        Self { by_keys: true, ..Self::default() }
    }

    pub(super) fn beside(side: &'static str, by_keys: bool) -> Self {
        Self { by_keys, side: Some(side), ..Self::default() }
    }

    pub(super) fn over(&mut self, value: &Value, other: &Value) -> Value {
        self.walk(value, other, false)
    }

    fn walk(&mut self, value: &Value, other: &Value, is_hidden: bool) -> Value {
        match value {
            Value::Object(map) => {
                let is_secret_kind =
                    !self.by_keys && map.get("kind").is_some_and(|it| it == "Secret");
                self.secrets += usize::from(is_secret_kind);
                let names_one = map.get("name").and_then(Value::as_str).is_some_and(is_secret);
                let walked = map.iter().map(|(key, value)| {
                    let is_data = is_secret_kind && (key == "data" || key == "stringData");
                    let is_hidden = is_hidden
                        || is_data
                        || self.by_keys && is_secret(key)
                        || names_one && key == "value";
                    (key.clone(), self.walk(value, &other[key], is_hidden))
                });
                Value::Object(walked.collect())
            }
            Value::Array(list) => {
                let walked = list.iter().enumerate();
                walked.map(|(at, it)| self.walk(it, beside(other, at, it), is_hidden)).collect()
            }
            Value::String(text) if !is_hidden => {
                let clean = clean(text);
                self.count += usize::from(clean != *text);
                clean.into()
            }
            Value::String(text) if text.is_empty() => value.clone(),
            Value::String(_) | Value::Number(_) if is_hidden => {
                self.count += 1;
                let side = self.side.filter(|_| !other.is_null() && other != value);
                side.map_or_else(|| MASK.into(), |side| format!("{MASK} ({side})").into())
            }
            _ => value.clone(),
        }
    }
}

/// The same item of the other list: by its name, where it has one.
fn beside<'a>(other: &'a Value, at: usize, item: &Value) -> &'a Value {
    let Some(name) = item.get("name").filter(|it| it.is_string()) else { return &other[at] };
    let same = other.as_array().and_then(|list| list.iter().find(|it| it["name"] == *name));
    same.unwrap_or(&Value::Null)
}

#[cfg(test)]
mod tests;
