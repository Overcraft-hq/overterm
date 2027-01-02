//! Helm's releases as a cluster keeps them: a record for each revision, in a Secret or a
//! ConfigMap. Its labels say all that is listed. What is in a record are a release's
//! values, and a list of metadata has none: one record is read whole where a person asks to
//! see what is in it ([`opened`]).

pub mod opened;
pub mod reads;
pub mod rendered;

use overterm_kube_rows::ask::Ask;
use overterm_kube_rows::kind::escaped;
use overterm_kube_rows::time;
use serde::Deserialize;

/// Metadata alone. Whoever can't answer so is to refuse.
pub const METADATA: &str = "application/json;as=PartialObjectMetadataList;g=meta.k8s.io;v=v1";
/// A page of it.
pub const PAGE: usize = 500;
const NAMED: &str = "sh.helm.release.v1.";

/// Where Helm keeps a release.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Storage {
    /// Unless it is told otherwise.
    Secrets,
    ConfigMaps,
}

/// One revision of a release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub storage: Storage,
    pub namespace: String,
    /// What its Secret or ConfigMap is called.
    pub object: String,
    pub release: String,
    pub revision: u32,
    /// Helm's word: `deployed`, `superseded`, `failed`, `pending-upgrade`.
    pub status: String,
    /// Milliseconds since 1970.
    pub updated: Option<i64>,
}

/// A release: its revisions, the newest first; never none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub history: Vec<Record>,
}

#[derive(Deserialize)]
struct List {
    #[serde(default)]
    metadata: ListMeta,
    items: Vec<Item>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct ListMeta {
    #[serde(rename = "continue")]
    next: Option<String>,
}

#[derive(Deserialize)]
struct Item {
    metadata: Meta,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Meta {
    name: String,
    namespace: String,
    creation_timestamp: Option<String>,
    labels: Labels,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Labels {
    name: Option<String>,
    version: Option<String>,
    status: Option<String>,
    modified_at: Option<String>,
    created_at: Option<String>,
}

impl Storage {
    /// The records of one namespace, or of all; `next` is where the page before ended.
    pub fn ask(self, namespace: Option<&str>, next: Option<&str>) -> Ask {
        let place = namespace.map(|it| format!("namespaces/{}/", escaped(it))).unwrap_or_default();
        let (all, only) = match self {
            Self::Secrets => ("secrets", "&fieldSelector=type%3Dhelm.sh%2Frelease.v1"),
            Self::ConfigMaps => ("configmaps", ""),
        };
        let next = next.map(|it| format!("&continue={}", escaped(it))).unwrap_or_default();
        let path =
            format!("/api/v1/{place}{all}?labelSelector=owner%3Dhelm{only}&limit={PAGE}{next}");
        Ask { path, accept: METADATA }
    }

    /// The records of one release.
    pub fn ask_of(self, namespace: &str, release: &str) -> Ask {
        let Ask { path, accept } = self.ask(Some(namespace), None);
        let only = format!("owner%3Dhelm%2Cname%3D{}", escaped(release));
        Ask { path: path.replacen("owner%3Dhelm", &only, 1), accept }
    }

    pub fn said(self) -> &'static str {
        if self == Self::Secrets { "Secret" } else { "ConfigMap" }
    }
}

/// `sh.helm.release.v1.web.v3`: the release and its revision.
fn named(name: &str) -> Option<(&str, u32)> {
    let (release, revision) = name.strip_prefix(NAMED)?.rsplit_once(".v")?;
    Some((release, revision.parse().ok()?)).filter(|it| !it.0.is_empty())
}

/// A page's records, and where the next begins. What isn't Helm's is passed over; `None`
/// for what is no list.
pub fn records(answer: &[u8], storage: Storage) -> Option<(Vec<Record>, Option<String>)> {
    let list: List = serde_json::from_slice(answer).ok()?;
    let record = |Item { metadata: it }: Item| {
        let said = |of: Option<String>| of.filter(|it| !it.is_empty());
        let by_name = named(&it.name);
        let version = said(it.labels.version).and_then(|it| it.parse().ok());
        let seconds = said(it.labels.modified_at).or_else(|| said(it.labels.created_at));
        let updated = seconds.and_then(|it| it.parse::<i64>().ok()?.checked_mul(1_000));
        let created = it.creation_timestamp.as_deref().and_then(time::parse);
        Some(Record {
            storage,
            release: said(it.labels.name).or_else(|| Some(by_name?.0.to_owned()))?,
            revision: version.or(by_name.map(|it| it.1))?,
            status: said(it.labels.status).unwrap_or_else(|| "unknown".into()).to_lowercase(),
            updated: updated.or(created),
            namespace: it.namespace,
            object: it.name,
        })
    };
    let records = list.items.into_iter().filter_map(record).collect();
    Some((records, list.metadata.next.filter(|it| !it.is_empty())))
}

/// By namespace, then by name.
pub fn releases(mut records: Vec<Record>) -> Vec<Release> {
    fn key(it: &Record) -> (&str, &str, Storage) {
        (&it.namespace, &it.release, it.storage)
    }
    records.sort_by(|a, b| key(a).cmp(&key(b)).then(b.revision.cmp(&a.revision)));
    let same = records.chunk_by(|a, b| key(a) == key(b));
    same.map(|it| Release { history: it.to_vec() }).collect()
}

impl Release {
    pub fn latest(&self) -> &Record {
        &self.history[0]
    }

    /// It didn't go well, or isn't over.
    pub fn is_failing(&self) -> bool {
        let status = &*self.latest().status;
        status == "failed" || status == "uninstalling" || status.starts_with("pending-")
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_release_is_read_from_its_records_labels() {
        let ask = Storage::Secrets.ask(Some("shop"), Some("a/b"));
        assert!(ask.accept.contains("PartialObjectMetadataList"));
        assert!(ask.path.starts_with("/api/v1/namespaces/shop/secrets?labelSelector=owner%3Dhelm"));
        assert!(ask.path.ends_with("&limit=500&continue=a%2Fb"), "{}", ask.path);

        let item = |name: &str, labels| {
            json!({ "metadata": { "name": name, "namespace": "shop", "labels": labels,
                "creationTimestamp": "2026-01-01T00:00:00Z" }, "data": { "release": "hunter22" } })
        };
        let list = json!({ "metadata": { "continue": "more" }, "items": [
            item("sh.helm.release.v1.web.v9", json!({ "name": "web", "version": "9",
                "status": "superseded", "modifiedAt": "1700000000" })),
            item("sh.helm.release.v1.web.v10", json!({ "status": "pending-upgrade" })),
            item("sh.helm.release.v1.a.vip.v2", json!({ "version": "x" })),
            item("db-password", json!({})),
        ] });
        let (records, next) = records(list.to_string().as_bytes(), Storage::Secrets).unwrap();
        assert_eq!((records.len(), next.as_deref()), (3, Some("more")));
        assert!(!format!("{records:?}").contains("hunter22"));
        let releases = releases(records);
        let said = |it: &Release| (it.latest().release.clone(), it.latest().revision);
        assert_eq!(said(&releases[0]), ("a.vip".into(), 2));
        assert_eq!(said(&releases[1]), ("web".into(), 10));
        assert_eq!(releases[1].history[1].updated, Some(1_700_000_000_000));
        assert!(releases[1].is_failing() && !releases[0].is_failing());
        assert!(super::records(b"{}", Storage::Secrets).is_none());
    }
}
