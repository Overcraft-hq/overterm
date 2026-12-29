//! A list's filter kept by a name: its words, the kind and the namespaces it was made for, and
//! the context they are of. What it asks of the server is asked again when it is used.
//!
//! Names and selectors, never a value read from a cluster. The file is the shipped app's too.

use std::hash::{BuildHasher as _, RandomState};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::kind::Kind;
use crate::scope::Scope;

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Saved {
    /// A UUID: the shipped app reads no other.
    pub id: String,
    pub name: String,
    pub context: String,
    kind: Of,
    /// The first of them, where there are several; none is all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    namespace: Option<String>,
    pub filter: String,
    /// All of them, where there are several.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    namespaces: Option<Vec<String>>,
    #[serde(flatten)]
    others: Map<String, Value>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
struct Of {
    group: String,
    version: String,
    resource: String,
    /// `Deployment`.
    kind: String,
    namespaced: bool,
}

impl Saved {
    /// `title`: `Deployment`. `None`: there is no name, or nothing to keep.
    pub fn new(
        name: &str,
        context: &str,
        (kind, title): (&Kind, &str),
        scope: &Scope,
        filter: &str,
    ) -> Option<Self> {
        let (name, filter) = (name.trim(), filter.trim());
        if name.is_empty() || filter.is_empty() {
            return None;
        }
        let names: Vec<_> = scope.names().filter(|_| kind.namespaced).map(Into::into).collect();
        Some(Self {
            id: uuid(),
            name: name.to_owned(),
            context: context.to_owned(),
            kind: Of {
                group: kind.group.clone(),
                version: kind.version.clone(),
                resource: kind.resource.clone(),
                kind: title.to_owned(),
                namespaced: kind.namespaced,
            },
            namespace: names.first().cloned(),
            filter: filter.to_owned(),
            namespaces: (names.len() > 1).then_some(names),
            others: Map::new(),
        })
    }

    pub fn kind(&self) -> Kind {
        let Of { group, version, resource, namespaced, .. } = &self.kind;
        Kind::new(group, version, resource, *namespaced)
    }

    /// `None`: the kind is in none, and says nothing of them.
    pub fn scope(&self) -> Option<Scope> {
        let several = self.namespaces.as_deref().filter(|it| !it.is_empty());
        self.kind.namespaced.then(|| match (several, &self.namespace) {
            (Some(names), _) => Scope::of(names),
            (None, Some(name)) => Scope::of([name]),
            (None, None) => Scope::all(),
        })
    }

    /// `Deployment · shop · fake-dev`.
    pub fn said(&self) -> String {
        let place = self.scope().map(|it| it.title());
        let parts = [Some(self.kind.kind.clone()), place, Some(self.context.clone())];
        parts.into_iter().flatten().collect::<Vec<_>>().join(" · ")
    }
}

/// Keeps one, in place of that of the same name in the same context.
pub fn keep(all: &mut Vec<Saved>, mut it: Saved) {
    let is_it = |had: &&mut Saved| (&had.context, &had.name) == (&it.context, &it.name);
    match all.iter_mut().find(is_it) {
        Some(had) => {
            it.id.clone_from(&had.id);
            *had = it;
        }
        None => all.push(it),
    }
}

/// Of no secret and not looked for: it only has to be another than the others.
fn uuid() -> String {
    let of = |salt: u8| RandomState::new().hash_one(salt);
    let bits = (u128::from(of(0)) << 64) | u128::from(of(1));
    let bits = (bits & !(0xf << 76) & !(0x3 << 62)) | (0x4 << 76) | (0x2 << 62);
    let hex = format!("{bits:032X}");
    [&hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..]].join("-")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved(name: &str, scope: &Scope) -> Option<Saved> {
        Saved::new(name, "dev", (&Kind::pods(), "Pod"), scope, " is:failing ")
    }

    #[test]
    fn a_filter_is_kept_by_its_name() {
        assert!(saved(" ", &Scope::all()).is_none());
        let mut all = Vec::new();
        keep(&mut all, saved("Broken ", &Scope::of(["shop", "pay"])).unwrap());
        let id = all[0].id.clone();
        assert_eq!(all[0].scope(), Some(Scope::of(["pay", "shop"])));
        assert_eq!((&*all[0].name, &*all[0].filter), ("Broken", "is:failing"));
        assert_eq!(all[0].kind(), Kind::pods());
        keep(&mut all, saved("Broken", &Scope::all()).unwrap());
        assert_eq!((all.len(), &all[0].id), (1, &id));
        assert_eq!(all[0].scope(), Some(Scope::all()));
        keep(&mut all, saved("Another", &Scope::all()).unwrap());
        assert_eq!(all.len(), 2);
        assert!(all[1].said().starts_with("Pod · ") && all[1].said().ends_with(" · dev"));
        let parts: Vec<_> = id.split('-').map(str::len).collect();
        assert_eq!(parts, [8, 4, 4, 4, 12]);
        assert_eq!(id.as_bytes()[14], b'4');
        assert!(b"89AB".contains(&id.as_bytes()[19]));
    }

    #[test]
    fn it_is_kept_as_the_shipped_app_does() {
        let text = r#"{"context":"dev","filter":"app","id":"6B1C0C3E-3B7F-4C43-9C5D-0F0C2B1A9E77",
            "kind":{"group":"apps","kind":"Deployment","namespaced":true,"resource":"deployments",
            "version":"v1"},"name":"Mine","namespace":"a","namespaces":["a","b"],"since":7}"#;
        let kept: Saved = serde_json::from_str(text).unwrap();
        assert_eq!(kept.scope(), Some(Scope::of(["a", "b"])));
        let (a, b): (Value, Value) =
            (serde_json::to_value(&kept).unwrap(), serde_json::from_str(text).unwrap());
        assert_eq!(a, b);
    }
}
