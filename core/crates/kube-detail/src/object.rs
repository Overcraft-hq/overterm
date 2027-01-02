//! An object as a GET of it brings it, and how its fields are looked at.

use std::fmt;

use overterm_kube_rows::kind::Kind;
use overterm_kube_rows::selectors::Selectors;
use serde_json::{Map, Value};

/// `kubectl`'s own copy of what was applied: the whole object again, a Secret's values with
/// it.
pub(crate) const APPLIED: &str = "kubectl.kubernetes.io/last-applied-configuration";

/// One object, without what is never shown: `kubectl`'s copy of it, and who wrote which
/// field, of which only [`Writer`]s stay.
#[derive(Clone, Debug, PartialEq)]
pub struct Object {
    json: Value,
    pub writers: Vec<Writer>,
    /// Whether anything was taken out: there is more to it as it was served.
    pub has_more: bool,
}

/// Who wrote some of an object's fields last: which, by their names only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Writer {
    pub manager: String,
    pub is_applied: bool,
    pub part: Option<String>,
    /// Milliseconds since 1970.
    pub time: Option<i64>,
    pub fields: Vec<String>,
}

/// Why an answer is no object that may be shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    Malformed,
    /// Somebody answered with one where another kind was asked for: dropped, not kept.
    Secret,
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Self::Malformed => "The answer is no object.",
            Self::Secret => "The answer is a Secret, which isn't shown.",
        })
    }
}

impl Object {
    pub fn read(answer: &[u8]) -> Result<Self, Refused> {
        Self::of(serde_json::from_slice(answer).map_err(|_| Refused::Malformed)?)
    }

    /// From one of a list's or a watch's.
    pub fn of(mut json: Value) -> Result<Self, Refused> {
        if json["kind"] == "Secret" && json["apiVersion"].as_str().is_none_or(|it| it == "v1") {
            return Err(Refused::Secret);
        }
        if json["metadata"]["name"].as_str().is_none_or(str::is_empty) {
            return Err(Refused::Malformed);
        }
        let metadata = &json["metadata"];
        let has_more =
            !metadata["managedFields"].is_null() || !metadata["annotations"][APPLIED].is_null();
        let writers = strip(&mut json).map(|it| Writer::all(&it)).unwrap_or_default();
        Ok(Self { json, writers, has_more })
    }

    pub fn json(&self) -> &Value {
        &self.json
    }

    pub fn kind(&self) -> &str {
        self.json["kind"].as_str().unwrap_or("")
    }

    pub fn name(&self) -> &str {
        name(&self.json)
    }

    pub fn namespace(&self) -> Option<&str> {
        self.json["metadata"]["namespace"].as_str()
    }

    pub fn uid(&self) -> Option<&str> {
        self.json["metadata"]["uid"].as_str().filter(|uid| !uid.is_empty())
    }

    pub fn version(&self) -> Option<&str> {
        self.json["metadata"]["resourceVersion"].as_str().filter(|it| !it.is_empty())
    }
}

/// Takes out what is never shown, and gives who wrote what.
pub(crate) fn strip(json: &mut Value) -> Option<Value> {
    let metadata = json.get_mut("metadata")?.as_object_mut()?;
    let written = metadata.remove("managedFields");
    if let Some(Value::Object(annotations)) = metadata.get_mut("annotations") {
        annotations.remove(APPLIED);
        if annotations.is_empty() {
            metadata.remove("annotations");
        }
    }
    written
}

impl Writer {
    /// As many as an object may have, and more than any has.
    const MOST: usize = 100;

    fn all(written: &Value) -> Vec<Self> {
        let read = |it: &Value| Self {
            manager: text(&it["manager"]).unwrap_or("an unnamed manager").to_owned(),
            is_applied: it["operation"] == "Apply",
            part: text(&it["subresource"]).map(Into::into),
            time: time(&it["time"]),
            fields: fields(&it["fieldsV1"]),
        };
        each(written).take(Self::MOST).map(read).collect()
    }
}

/// How deep the names of a writer's fields go.
const DEEPEST: usize = 4;
const MOST_FIELDS: usize = 200;

/// `data.LOG_LEVEL`, `spec.ports[http].port`: names only. `f:` is a field's name, `k:` an
/// item of a list, by its own name or `[…]`; `v:` is a value, and always `[…]`.
fn fields(set: &Value) -> Vec<String> {
    fn walk(set: &Value, path: &str, depth: usize, out: &mut Vec<String>) {
        let Some(set) = set.as_object() else { return };
        let inside: Vec<_> = set.iter().filter(|(key, _)| *key != ".").collect();
        if inside.is_empty() || depth >= DEEPEST {
            if !path.is_empty() && !out.iter().any(|it| it == path) {
                out.push(path.to_owned());
            }
            return;
        }
        for (key, value) in inside {
            if out.len() >= MOST_FIELDS {
                return;
            }
            let step = if let Some(name) = key.strip_prefix("f:") {
                if path.is_empty() { name.to_owned() } else { format!("{path}.{name}") }
            } else {
                let item = key.strip_prefix("k:");
                let item = item.and_then(|it| serde_json::from_str::<Value>(it).ok());
                let name = item.as_ref().and_then(|it| it["name"].as_str());
                format!("{path}[{}]", name.unwrap_or("…"))
            };
            walk(value, &step, depth + 1, out);
        }
    }
    let mut out = Vec::new();
    walk(set, "", 0, &mut out);
    out
}

/// Another object that an object names: its owner, its node, a Service that a rule sends to.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Link {
    /// `apps/v1`.
    pub version: String,
    /// `Deployment`.
    pub kind: String,
    pub namespace: Option<String>,
    pub name: String,
}

impl Link {
    pub fn new(version: &str, kind: &str, namespace: Option<&str>, name: &str) -> Self {
        let namespace = namespace.map(Into::into);
        Self { version: version.into(), kind: kind.into(), namespace, name: name.into() }
    }

    pub fn group(&self) -> &str {
        self.version.split_once('/').map_or("", |it| it.0)
    }
}

/// Which object it is that is looked at.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Place {
    pub kind: Kind,
    /// `Deployment`.
    pub title: String,
    pub namespace: Option<String>,
    pub name: String,
}

impl Place {
    pub fn new(kind: Kind, title: &str, namespace: Option<&str>, name: &str) -> Self {
        let namespace = namespace.filter(|_| kind.namespaced).map(Into::into);
        Self { kind, title: title.into(), namespace, name: name.into() }
    }

    /// `apps/deployments`; `pods` of the core group.
    pub fn is(&self, group: &str, resource: &str) -> bool {
        &*self.kind.group == group && &*self.kind.resource == resource
    }

    pub fn is_secret(&self) -> bool {
        self.is("", "secrets")
    }

    pub fn is_pod(&self) -> bool {
        self.is("", "pods") && self.namespace.is_some()
    }

    /// The path of a GET of it.
    pub fn path(&self) -> String {
        let all = self.kind.path(self.namespace.as_deref());
        format!("{all}/{}", overterm_kube_rows::kind::escaped(&self.name))
    }
}

// Fields of any shape.

pub(crate) fn text(value: &Value) -> Option<&str> {
    value.as_str().filter(|it| !it.is_empty())
}

pub(crate) fn name(object: &Value) -> &str {
    object["metadata"]["name"].as_str().unwrap_or("")
}

/// A whole number, also one that is written as text.
pub(crate) fn whole(value: &Value) -> Option<i64> {
    match value {
        Value::Number(number) => {
            number.as_i64().or_else(|| number.as_f64().map(|number| number as i64))
        }
        Value::String(text) => text.parse().ok(),
        _ => None,
    }
}

pub(crate) fn count(value: &Value) -> i64 {
    whole(value).unwrap_or(0)
}

/// The objects of a list; none of anything else.
pub(crate) fn each(list: &Value) -> impl Iterator<Item = &Value> {
    list.as_array().into_iter().flatten().filter(|it| it.is_object())
}

/// The texts of a list.
pub(crate) fn texts(list: &Value) -> Vec<&str> {
    list.as_array().into_iter().flatten().filter_map(Value::as_str).collect()
}

pub(crate) fn map(value: &Value) -> impl Iterator<Item = (&String, &Value)> {
    value.as_object().into_iter().flatten()
}

pub(crate) fn is_empty(value: &Value) -> bool {
    value.as_object().is_none_or(Map::is_empty)
}

/// An RFC 3339 time, in milliseconds since 1970.
pub(crate) fn time(value: &Value) -> Option<i64> {
    overterm_kube_rows::time::parse(value.as_str()?)
}

/// How long ago, as `kubectl` says an age.
pub(crate) fn ago(time: i64, now: i64) -> String {
    format!("{} ago", overterm_kube_rows::time::said(((now - time) / 1000).max(0)))
}

/// Any value as a line of text; an object or a list as YAML.
pub(crate) fn said(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        Value::Bool(_) | Value::Number(_) => value.to_string(),
        _ => crate::yaml::write(value).trim_matches('\n').to_owned(),
    }
}

pub(crate) fn plural(count: usize, of: &str) -> String {
    format!("{count} {of}{}", if count == 1 { "" } else { "s" })
}

/// `app=web,tier in (a,b),!legacy`: a selector as a list is asked with one, a Service's
/// plain labels too. `None` where there is none, or it can't be said.
pub fn selector(selector: &Value) -> Option<String> {
    let is_plain = selector["matchLabels"].is_null() && selector["matchExpressions"].is_null();
    let labels = if is_plain { selector } else { &selector["matchLabels"] };
    let labels = map(labels).filter_map(|(key, value)| Some((key, value.as_str()?)));
    let mut parts: Vec<_> = labels.map(|(key, value)| format!("{key}={value}")).collect();
    for expression in each(&selector["matchExpressions"]) {
        let key = expression["key"].as_str()?;
        let mut values = texts(&expression["values"]);
        values.sort_unstable();
        let values = values.join(",");
        parts.push(match expression["operator"].as_str()? {
            "In" => format!("{key} in ({values})"),
            "NotIn" => format!("{key} notin ({values})"),
            "Exists" => key.to_owned(),
            "DoesNotExist" => format!("!{key}"),
            _ => return None,
        });
    }
    (!parts.is_empty()).then(|| parts.join(","))
}

/// The same, to ask with: `None` as well for one that a server would refuse, or that isn't
/// said whole, for what is left of it would pick others' pods.
pub(crate) fn asked(selector: &Value) -> Option<Selectors> {
    let is_plain = selector["matchLabels"].is_null() && selector["matchExpressions"].is_null();
    let whole =
        if is_plain { serde_json::json!({ "matchLabels": selector }) } else { selector.clone() };
    Selectors::of_object(&serde_json::value::to_raw_value(&whole).ok()?)
}

/// Whether plain labels pick `object`; none pick nothing.
pub(crate) fn picks(labels: &Value, object: &Value) -> bool {
    !is_empty(labels) && map(labels).all(|(key, value)| object["metadata"]["labels"][key] == *value)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn kubectls_copy_goes_as_it_is_read() {
        let copy = r#"{"data":{"password":"hunter22"}}"#;
        let object = Object::of(json!({
            "kind": "ConfigMap",
            "metadata": {
                "name": "web",
                "annotations": { APPLIED: copy, "team": "shop" },
                "managedFields": [{ "manager": "kubectl", "operation": "Apply" }],
            },
        }));
        let object = object.unwrap();
        assert!(!object.json().to_string().contains("hunter22"));
        assert_eq!(object.json()["metadata"]["annotations"], json!({ "team": "shop" }));
        assert_eq!(object.json()["metadata"].get("managedFields"), None);
        assert_eq!(object.writers.len(), 1);
    }

    #[test]
    fn a_secret_is_dropped_whoever_answers_with_one() {
        let secret =
            br#"{"kind":"Secret","metadata":{"name":"db"},"data":{"password":"aHVudGVyMjI="}}"#;
        assert_eq!(Object::read(secret), Err(Refused::Secret));
        assert_eq!(Object::read(b"<html>"), Err(Refused::Malformed));
        assert_eq!(Object::read(b"[1]"), Err(Refused::Malformed));
    }

    #[test]
    fn whose_fields_by_name_and_never_a_value() {
        let set = json!({
            "f:data": { ".": {}, "f:LOG_LEVEL": {} },
            "f:spec": { "f:ports": {
                r#"k:{"name":"http"}"#: { "f:port": {} },
                r#"k:{"port":80}"#: { "f:port": {} },
            } },
            "f:metadata": { "f:finalizers": { r#"v:"hunter22""#: {} } },
        });
        let mut fields = fields(&set);
        fields.sort();
        let all = [
            "data.LOG_LEVEL",
            "metadata.finalizers[…]",
            "spec.ports[http].port",
            "spec.ports[…].port",
        ];
        assert_eq!(fields, all);
    }

    #[test]
    fn a_selector_in_the_words_of_a_list() {
        assert_eq!(selector(&json!({ "app": "web" })).as_deref(), Some("app=web"));
        let whole = json!({
            "matchLabels": { "app": "web" },
            "matchExpressions": [
                { "key": "tier", "operator": "In", "values": ["b", "a"] },
                { "key": "old", "operator": "DoesNotExist" },
            ],
        });
        assert_eq!(selector(&whole).as_deref(), Some("app=web,tier in (a,b),!old"));
        let other = json!({ "matchExpressions": [{ "key": "a", "operator": "Gt" }] });
        assert_eq!((selector(&other), asked(&other)), (None, None));
        assert_eq!((selector(&json!({})), asked(&json!({}))), (None, None));
        assert_eq!(asked(&json!({ "app": "web" })).unwrap().label.as_deref(), Some("app=web"));
        // What a server would refuse is asked of nobody.
        assert_eq!(asked(&json!({ "app": "a b" })), None);
    }
}
