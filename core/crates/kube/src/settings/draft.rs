//! A context's entry in `kubernetes.contexts` as a person changes it on the page.
//!
//! Only what they changed is written: the entry's other fields stay as the file has them, and
//! so do the other contexts. What this version doesn't do anything with yet is left to
//! `settings.json` and isn't offered here.

use std::collections::BTreeMap;

use overterm_kube_prometheus::service::Service;
use overterm_settings::schema;
use overterm_settings::value::Value;

use super::{Class, ContextSettings, Metrics};
use crate::change::{NO_NAMESPACE, is_namespace};

pub const CONTEXTS: &str = "kubernetes.contexts";
pub const PINNED: &str = "kubernetes.pinnedContexts";
pub const FAVOURITES: &str = "kubernetes.favoriteKinds";

/// A field that is text, by its name in the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Text {
    DisplayName,
    DefaultNamespace,
    Favourites,
    Prometheus,
    Loki,
    Tempo,
}

impl Text {
    pub const ALL: [Self; 6] = [
        Self::DisplayName,
        Self::DefaultNamespace,
        Self::Favourites,
        Self::Prometheus,
        Self::Loki,
        Self::Tempo,
    ];

    fn key(self) -> &'static str {
        match self {
            Self::DisplayName => "displayName",
            Self::DefaultNamespace => "defaultNamespace",
            Self::Favourites => "favouriteNamespaces",
            Self::Prometheus => "prometheus",
            Self::Loki => "loki",
            Self::Tempo => "tempo",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::DisplayName => "Shown as",
            Self::DefaultNamespace => "Opens in namespace",
            Self::Favourites => "Favourite namespaces",
            Self::Prometheus => "Prometheus",
            Self::Loki => "Loki",
            Self::Tempo => "Tempo",
        }
    }

    /// What stands in the empty field.
    pub fn asks(self) -> &'static str {
        match self {
            Self::DisplayName => "Its own name",
            Self::DefaultNamespace => "What the kubeconfig says",
            Self::Favourites => "first in the picker: shop, payments",
            Self::Prometheus => "namespace/service:port",
            Self::Loki => "a saved Loki connection's name, for older lines",
            Self::Tempo => "a saved Tempo connection's name, or the only one",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Draft {
    pub context: String,
    pub class: Option<Class>,
    pub writable: Option<bool>,
    pub metrics: Option<Metrics>,
    pub texts: BTreeMap<Text, String>,
    was: Option<Box<Draft>>,
}

impl Draft {
    pub fn new(context: &str, now: &ContextSettings) -> Self {
        let text = |of: Text| match of {
            Text::DisplayName => now.display_name.clone().unwrap_or_default(),
            Text::DefaultNamespace => now.default_namespace.clone().unwrap_or_default(),
            Text::Favourites => now.favourite_namespaces.join(", "),
            Text::Prometheus => now.prometheus.clone().unwrap_or_default(),
            Text::Loki => now.loki.clone().unwrap_or_default(),
            Text::Tempo => now.tempo.clone().unwrap_or_default(),
        };
        let draft = Self {
            context: context.to_owned(),
            class: now.class,
            writable: now.writable,
            metrics: now.metrics,
            texts: Text::ALL.into_iter().map(|it| (it, text(it))).collect(),
            was: None,
        };
        Self { was: Some(Box::new(draft.clone())), ..draft }
    }

    /// What was changed, each with what it is now; `None`: it is taken out.
    fn changed(&self) -> BTreeMap<&'static str, Option<Value>> {
        let mut now = self.fields();
        if let Some(was) = &self.was {
            let was = was.fields();
            now.retain(|key, value| was.get(key) != Some(value));
        }
        now
    }

    fn fields(&self) -> BTreeMap<&'static str, Option<Value>> {
        let word = |it: &str| Value::String(it.to_owned());
        let class = self.class.map(|it| match it {
            Class::Production => word("production"),
            Class::Remote => word("remote"),
            Class::Local => word("local"),
        });
        let metrics = self.metrics.map(|it| match it {
            Metrics::Auto => word("auto"),
            Metrics::Server => word("metricsServer"),
            Metrics::Prometheus => word("prometheus"),
            Metrics::Nothing => word("none"),
        });
        let texts = Text::ALL.into_iter().map(|of| {
            let value = match of {
                Text::Favourites => {
                    let names = self.favourites();
                    (!names.is_empty()).then_some(Value::List(names))
                }
                _ => Some(self.text(of)).filter(|it| !it.is_empty()).map(word),
            };
            (of.key(), value)
        });
        let writable = ("writable", self.writable.map(Value::Bool));
        texts.chain([("class", class), ("metrics", metrics), writable]).collect()
    }

    fn text(&self, of: Text) -> &str {
        self.texts.get(&of).map_or("", |it| it.trim())
    }

    /// Those typed, in their order and each once.
    fn favourites(&self) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        let typed = self.text(Text::Favourites);
        for name in typed.split(|it: char| it == ',' || it.is_whitespace()) {
            if !name.is_empty() && !names.iter().any(|it| it == name) {
                names.push(name.to_owned());
            }
        }
        names
    }

    /// Why it can't be so, before anything is written.
    pub fn problem(&self) -> Option<String> {
        let prometheus = self.text(Text::Prometheus);
        if !prometheus.is_empty() && Service::of_setting(prometheus).is_none() {
            return Some(format!("Prometheus is namespace/service:port: {prometheus} isn't."));
        }
        let default = self.text(Text::DefaultNamespace).to_owned();
        let names = Some(default).filter(|it| !it.is_empty()).into_iter().chain(self.favourites());
        let wrong = names.into_iter().find(|it| !is_namespace(it));
        wrong.map(|it| format!("{it}: {NO_NAMESPACE}"))
    }

    /// Whether a context that `now` is taken for production won't be after this: less is asked
    /// there then, so it wants its name.
    pub fn loosens(&self, now: &ContextSettings) -> bool {
        let is_marked = now.class == Some(Class::Production) || now.is_class_unclear;
        let changes = self.changed().contains_key("class");
        is_marked && changes && self.class != Some(Class::Production)
    }

    /// The setting with this in it, from what the file has. `typed`: the name that was, where
    /// one is wanted.
    pub fn written(&self, contexts: Option<&Value>, typed: &str) -> Result<Value, String> {
        if let Some(why) = self.problem() {
            return Err(why);
        }
        let changed = self.changed();
        entry(contexts, &self.context, |fields| {
            if self.loosens(&ContextSettings::of(fields)) && typed.trim() != self.context {
                return Err(format!(
                    "{0} is production: type {0} to make it another. Nothing was written.",
                    self.context
                ));
            }
            for (key, value) in changed {
                match value {
                    Some(value) => _ = fields.insert(key.to_owned(), value),
                    None => _ = fields.remove(key),
                }
            }
            Ok(())
        })
    }
}

/// The setting with one context's entry changed, and all else as it was.
fn entry(
    contexts: Option<&Value>,
    context: &str,
    changes: impl FnOnce(&mut BTreeMap<String, Value>) -> Result<(), String>,
) -> Result<Value, String> {
    let mut entries = contexts.and_then(Value::as_entries).cloned().unwrap_or_default();
    let mut fields = entries.remove(context).unwrap_or_default();
    changes(&mut fields)?;
    if !fields.is_empty() {
        entries.insert(context.to_owned(), fields);
    }
    held_to(CONTEXTS, Value::Entries(entries))
}

/// A context is left out of the list, or in it again.
pub fn hidden(contexts: Option<&Value>, context: &str, is_hidden: bool) -> Result<Value, String> {
    entry(contexts, context, |fields| {
        match is_hidden {
            true => _ = fields.insert("hidden".into(), Value::Bool(true)),
            false => _ = fields.remove("hidden"),
        }
        Ok(())
    })
}

/// A context stands first in the list, after those that did before, or doesn't any more.
pub fn pinned(names: Option<&Value>, context: &str, is_pinned: bool) -> Result<Value, String> {
    listed(PINNED, names, context, is_pinned)
}

/// The kinds on top of the others, with one of them there or gone.
pub fn favourite(names: Option<&Value>, kind: &str, is_one: bool) -> Result<Value, String> {
    listed(FAVOURITES, names, kind, is_one)
}

fn listed(key: &str, names: Option<&Value>, name: &str, is_there: bool) -> Result<Value, String> {
    let mut names = names.and_then(Value::as_list).map(<[_]>::to_vec).unwrap_or_default();
    names.retain(|it| it != name || is_there);
    if is_there && !names.iter().any(|it| it == name) {
        names.push(name.to_owned());
    }
    held_to(key, Value::List(names))
}

/// As the settings themselves would take it.
fn held_to(key: &str, value: Value) -> Result<Value, String> {
    match schema::spec(key).and_then(|it| it.problem(&value)) {
        Some(why) => Err(why),
        None => Ok(value),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn value(it: serde_json::Value) -> Value {
        Value::from_json(&it).unwrap()
    }

    fn draft(contexts: &Value, name: &str) -> Draft {
        let all = super::super::of_contexts(Some(contexts));
        Draft::new(name, &all.get(name).cloned().unwrap_or_default())
    }

    #[test]
    fn only_what_was_changed_is_written() {
        let file = value(json!({
            "dev": { "metrics": "auto", "loki": "logs", "writable": "yes", "of tomorrow": 3 },
            "other": { "class": "local", "shells": false },
        }));
        let mut it = draft(&file, "dev");
        assert_eq!(it.written(Some(&file), ""), Ok(file.clone()), "nothing was");
        it.class = Some(Class::Production);
        it.metrics = None;
        it.texts.insert(Text::Favourites, " shop,payments shop ".into());
        it.texts.insert(Text::Tempo, " Shop Traces ".into());
        let wanted = value(json!({
            "dev": {
                "class": "production", "favouriteNamespaces": ["shop", "payments"],
                "loki": "logs", "tempo": "Shop Traces", "writable": "yes", "of tomorrow": 3,
            },
            "other": { "class": "local", "shells": false },
        }));
        assert_eq!(it.written(Some(&file), ""), Ok(wanted));
        // One that has nothing left goes.
        let file = value(json!({ "dev": { "displayName": "Dev" } }));
        let mut it = draft(&file, "dev");
        it.texts.insert(Text::DisplayName, "  ".into());
        assert_eq!(it.written(Some(&file), ""), Ok(value(json!({}))));
    }

    #[test]
    fn production_is_made_another_by_its_name_alone() {
        for marked in ["production", "prodution"] {
            let file = value(json!({ "shop": { "class": marked } }));
            let mut it = draft(&file, "shop");
            it.writable = Some(false);
            assert!(it.written(Some(&file), "").is_ok(), "that takes nothing away");
            it.class = Some(Class::Remote);
            assert!(it.written(Some(&file), "sho").unwrap_err().contains("type shop"));
            assert!(it.written(Some(&file), " shop ").is_ok());
        }
        // Somebody marked it while this was open.
        let mut it = draft(&value(json!({})), "shop");
        it.class = Some(Class::Local);
        let file = value(json!({ "shop": { "class": "production" } }));
        assert!(it.written(Some(&file), "").is_err());
        // One that was left alone doesn't change it.
        let it = draft(&value(json!({})), "shop");
        assert_eq!(it.written(Some(&file), ""), Ok(file.clone()));
    }

    #[test]
    fn what_cant_be_isnt_written() {
        let mut it = draft(&value(json!({})), "dev");
        for (of, wrong) in [
            (Text::Prometheus, "prometheus"),
            (Text::DefaultNamespace, "Shop"),
            (Text::Favourites, "shop, no_name"),
        ] {
            it.texts.insert(of, wrong.into());
            assert!(it.written(None, "").is_err(), "{wrong}");
            it.texts.insert(of, String::new());
        }
        it.texts.insert(Text::Prometheus, "monitoring/prometheus:9090".into());
        assert!(it.written(None, "").is_ok());
    }

    #[test]
    fn one_is_pinned_and_hidden() {
        let names = value(json!(["b"]));
        let both = pinned(Some(&names), "a", true).unwrap();
        assert_eq!(both, value(json!(["b", "a"])));
        assert_eq!(pinned(Some(&both), "a", true).unwrap(), both, "once");
        assert_eq!(pinned(Some(&both), "b", false).unwrap(), value(json!(["a"])));
        let file = value(json!({ "a": { "class": "local" } }));
        let is_hidden = hidden(Some(&file), "a", true).unwrap();
        assert_eq!(is_hidden, value(json!({ "a": { "class": "local", "hidden": true } })));
        assert_eq!(hidden(Some(&is_hidden), "a", false).unwrap(), file);
        assert_eq!(hidden(None, "a", false).unwrap(), value(json!({})));
    }
}
