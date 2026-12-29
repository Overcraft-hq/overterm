//! A file of manifests as somebody types in it: each of its objects by itself, as it is to be
//! applied. Nothing is filled in here: a chart's template says what it makes only once Helm
//! has rendered it.

use overterm_masking::MASK;
use serde_json::{Map, Value};

use super::edit::{Hidden, SERVERS, difference, restore, trouble};
use super::read::all;
use crate::docs::Named;
use crate::history::compare::Line;

/// The most that are applied after one yes: each of them is in the question.
pub const MOST: usize = 50;

/// One object of it.
#[derive(Clone)]
pub struct Written {
    pub kind: Named,
    pub name: String,
    pub namespace: Option<String>,
    object: Value,
}

/// It has an environment's values in it, so it is never printed.
impl std::fmt::Debug for Written {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Written({} {:?} {})", self.kind.kind, self.namespace, self.name)
    }
}

/// The objects of a file, or why it isn't one that can be applied.
pub fn objects(text: &str) -> Result<Vec<Written>, String> {
    let is_template = text.contains("{{")
        && [".Values", ".Release", ".Chart", "include ", "template "]
            .iter()
            .any(|it| text.contains(it));
    if is_template {
        return Err("It is a chart's template: what it makes is known only once Helm has filled \
                    it in, so it isn't applied by itself."
            .into());
    }
    let Some(documents) = all(text) else {
        return Err(trouble(text).unwrap_or_else(|| {
            "It is YAML that this version can't read whole: it goes too deep, or is too much."
                .into()
        }));
    };
    let mut found = Vec::<Written>::new();
    for document in documents {
        let items = match document {
            Value::Null => continue,
            // As `kubectl get -o yaml` writes several.
            Value::Object(mut list) if list.get("kind") == Some(&"List".into()) => {
                match list.remove("items") {
                    Some(Value::Array(items)) => items,
                    _ => Vec::new(),
                }
            }
            one => vec![one],
        };
        for object in items {
            let one = Written::new(object)
                .map_err(|why| format!("{} {why}", ordinal(found.len() + 1)))?;
            let is_twice = |it: &Written| {
                (&it.kind.group, &it.kind.kind, &it.namespace, &it.name)
                    == (&one.kind.group, &one.kind.kind, &one.namespace, &one.name)
            };
            if found.iter().any(is_twice) {
                return Err(format!("{} {} is in it twice.", one.kind.kind, one.name));
            }
            found.push(one);
        }
    }
    match found.len() {
        0 => Err("There is no object in it.".into()),
        many if many > MOST => {
            Err(format!("{many} objects are in it: at most {MOST} are applied at once."))
        }
        _ => Ok(found),
    }
}

fn ordinal(at: usize) -> String {
    match at {
        1 => "Its first object".into(),
        _ => format!("Its object number {at}"),
    }
}

impl Written {
    fn new(object: Value) -> Result<Self, String> {
        let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
        let (version, kind) = (text(&object["apiVersion"]), text(&object["kind"]));
        let kind =
            Named::new(&version, &kind).ok_or("doesn't say its apiVersion and kind.".to_owned())?;
        let metadata = &object["metadata"];
        let name = text(&metadata["name"]);
        if name.is_empty() {
            let why = match metadata["generateName"].is_string() {
                true => {
                    "would be named by the server (generateName), and be another each time: \
                         that is created and not applied."
                }
                false => "has no metadata.name.",
            };
            return Err(format!("({}) {why}", kind.kind));
        }
        let namespace = Some(text(&metadata["namespace"])).filter(|it| !it.is_empty());
        Ok(Self { kind, name, namespace, object })
    }

    /// The names of the kind that it defines, if it does: its group, and what a manifest
    /// calls it.
    pub fn defines(&self) -> Option<(&str, &str)> {
        let spec = &self.object["spec"];
        let is_one = (&*self.kind.group, &*self.kind.kind)
            == ("apiextensions.k8s.io", "CustomResourceDefinition");
        is_one.then_some(())?;
        Some((spec["group"].as_str()?, spec["names"]["kind"].as_str()?))
    }

    /// As it is sent. Of one that is there it is that object at that version and no other.
    pub fn manifest(&self, namespace: Option<&str>, live: Option<&Value>) -> Result<Value, String> {
        let mut object = self.object.clone();
        if let Some(whole) = object.as_object_mut() {
            whole.remove("status");
        }
        let metadata = object.get_mut("metadata").and_then(Value::as_object_mut);
        let Some(metadata) = metadata else { return Err("It has no metadata.".into()) };
        metadata.retain(|key, _| !SERVERS.contains(&&**key));
        match namespace {
            Some(it) => metadata.insert("namespace".into(), it.into()),
            None => metadata.remove("namespace"),
        };
        if let Some(live) = live {
            for field in ["uid", "resourceVersion"] {
                let said = live["metadata"][field].as_str().filter(|it| !it.is_empty());
                let said = said.ok_or("The server doesn't say which object it is.")?;
                metadata.insert(field.into(), said.into());
            }
        }
        // Copied from where it isn't shown.
        restore(&mut object, "", &Hidden::new()).map_err(|_| {
            format!(
                "A value in its env has {MASK} in it, as Overterm shows one \
                                  that it hides: type the value itself."
            )
        })?;
        Ok(object)
    }
}

/// All of an object that isn't there yet, as the server would make it.
pub fn made(then: &Value) -> Vec<Line> {
    let mut lines = difference(&Map::new().into(), then);
    lines.retain(|it| it.text.trim() != "{}");
    lines
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const TWO: &str = "\
# The shop.
apiVersion: v1
kind: Service
metadata: {name: web, namespace: shop, uid: old, resourceVersion: '7'}
status: {loadBalancer: {}}
---
---
apiVersion: v1
kind: List
items:
- apiVersion: apps/v1
  kind: Deployment
  metadata: {name: web}
  spec: {replicas: 2}
";

    #[test]
    fn each_object_is_by_itself() {
        let all = objects(TWO).unwrap();
        let said: Vec<_> = all.iter().map(|it| (&*it.kind.kind, it.namespace.as_deref())).collect();
        assert_eq!(said, [("Service", Some("shop")), ("Deployment", None)]);
        // What only a server says of it isn't sent, and none is taken for another.
        let new = all[0].manifest(Some("shop"), None).unwrap();
        assert_eq!(new["metadata"], json!({"name": "web", "namespace": "shop"}));
        assert_eq!(new.get("status"), None);
        let live = json!({"metadata": {"uid": "u-1", "resourceVersion": "41"}});
        let sent = all[1].manifest(Some("pay"), Some(&live)).unwrap();
        let metadata = json!({"name": "web", "namespace": "pay", "uid": "u-1",
            "resourceVersion": "41"});
        assert_eq!((&sent["metadata"], &sent["spec"]["replicas"]), (&metadata, &2.into()));
        assert!(all[1].manifest(None, Some(&json!({}))).unwrap_err().contains("which object"));
    }

    #[test]
    fn what_cant_be_applied_says_why() {
        let why = |text: &str| objects(text).unwrap_err();
        assert!(why("a: [1").starts_with("Line "), "{}", why("a: [1"));
        assert_eq!(why("# nothing\n"), "There is no object in it.");
        assert!(why("name: ci\n").starts_with("Its first object doesn't say its apiVersion"));
        assert!(why("apiVersion: v1\nkind: Pod\nmetadata: {}\n").contains("no metadata.name"));
        let named = "apiVersion: v1\nkind: Pod\nmetadata: {generateName: web-}\n";
        assert!(why(named).contains("generateName"));
        let pod = "---\napiVersion: v1\nkind: Pod\nmetadata: {name: web}\n";
        assert_eq!(why(&pod.repeat(2)), "Pod web is in it twice.");
        let many: String = (0..51).map(|it| pod.replace("web", &format!("w{it}"))).collect();
        assert!(why(&many).starts_with("51 objects are in it"));
        for template in ["name: {{ .Values.name }}\n", "{{- include \"web\" . }}\n"] {
            assert!(why(template).contains("chart's template"), "{template}");
        }
        // An alert's own words aren't Helm's.
        let alert = pod.replace("web}", "web, annotations: {a: '{{ $labels.pod }}'}}");
        assert!(objects(&alert).is_ok());
    }

    #[test]
    fn a_value_that_isnt_shown_is_never_sent() {
        let text = format!(
            "apiVersion: v1\nkind: Pod\nmetadata: {{name: web}}\nspec: {{containers: [{{name: a, \
             env: [{{name: DB_PASSWORD, value: '{MASK}'}}]}}]}}\n"
        );
        let why = objects(&text).unwrap()[0].manifest(None, None).unwrap_err();
        assert!(why.contains(MASK), "{why}");
        // And one that is typed is sent, and shown to nobody.
        let one = objects(&text.replace(MASK, "hunter22")).unwrap().remove(0);
        let sent = one.manifest(None, None).unwrap();
        assert!(sent.to_string().contains("hunter22") && !format!("{one:?}").contains("hunter22"));
        let lines = made(&sent);
        let text: Vec<_> = lines.iter().map(|it| &*it.text).collect();
        assert!(!text.join("\n").contains("hunter22") && text[0] == "apiVersion: v1", "{text:?}");
    }

    #[test]
    fn a_definition_says_which_kind_it_makes() {
        let text = "apiVersion: apiextensions.k8s.io/v1\nkind: CustomResourceDefinition\n\
                    metadata: {name: ovens.acme.io}\n\
                    spec: {group: acme.io, names: {kind: Oven, plural: ovens}}\n";
        assert_eq!(objects(text).unwrap()[0].defines(), Some(("acme.io", "Oven")));
        assert_eq!(objects(TWO).unwrap()[0].defines(), None);
    }
}
