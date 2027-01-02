//! The filter's words the server answers: `label:`, `field:` and `node:`.
//!
//! A row is only cells, so what it is labelled with is asked of the server,
//! which then sends only those rows: of a namespace's thousands, the few.
//!
//! ```text
//! label:app=web,tier=fe        app=web,tier=fe
//! -label:app=web               app!=web
//! -label:app                   !app
//! field:status.phase!=Running  status.phase!=Running
//! node:worker-1                spec.nodeName=worker-1
//! ```
//!
//! A word the server would refuse is refused here and asks nothing. So is `not
//! (a and b)`, which no selector can say: `-label:a=1,b=2`.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fmt;

use serde_json::value::RawValue;

use crate::filter::{Filter, Key, Term};
use crate::json;

/// What a list is asked for with.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Selectors {
    pub label: Option<String>,
    pub field: Option<String>,
}

/// `label app=web, field status.phase=Running`; nothing for none.
impl fmt::Display for Selectors {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let label = self.label.iter().map(|label| ("label", label));
        for (at, (what, said)) in
            label.chain(self.field.iter().map(|field| ("field", field))).enumerate()
        {
            write!(f, "{}{what} {said}", if at == 0 { "" } else { ", " })?;
        }
        Ok(())
    }
}

impl Selectors {
    /// What `filter` asks of the server, and its words that ask for nothing
    /// the server has, as they were typed.
    pub fn read(filter: &Filter) -> (Self, Vec<String>) {
        let (mut labels, mut fields, mut refused) = (Vec::new(), Vec::new(), Vec::new());
        for term in filter.terms() {
            let (name, asked, read) = match term.key {
                Key::Label => ("label", &mut labels, requirements(term, label)),
                Key::Field => ("field", &mut fields, requirements(term, field)),
                Key::Node => ("node", &mut fields, node(term)),
                _ => continue,
            };
            match read {
                Some(mut requirements) => asked.append(&mut requirements),
                None => refused.push(format!(
                    "{}{name}:{}",
                    if term.negated { "-" } else { "" },
                    term.raw
                )),
            }
        }
        let joined = |asked: Vec<String>| Some(asked.join(",")).filter(|asked| !asked.is_empty());
        (Self { label: joined(labels), field: joined(fields) }, refused)
    }

    /// What an object selects, by its own `spec.selector`: a workload's pods.
    ///
    /// `None` for one that can't be said whole, for the rest of it would select
    /// others' pods as well; and for one that selects everything. A custom
    /// resource's was checked by nobody.
    pub fn of_object(selector: &RawValue) -> Option<Self> {
        type Fields<'a> = BTreeMap<Cow<'a, str>, &'a RawValue>;
        /// Far more than any has, and as much as a path should have.
        const LONGEST: usize = 2 * 1024;
        // Its keys, quotes and spaces are more than what it says.
        if selector.get().len() > 4 * LONGEST {
            return None;
        }
        let selector: Fields = serde_json::from_str(selector.get()).ok()?;
        let given = |key| selector.get(key).map_or("null", |value| value.get());
        let labels: Option<Fields> = serde_json::from_str(given("matchLabels")).ok()?;
        let expressions: Option<Vec<Fields>> =
            serde_json::from_str(given("matchExpressions")).ok()?;
        let mut asked = Vec::new();
        for (key, value) in labels.unwrap_or_default() {
            let value = json::text(value)?;
            asked.push(if is_label(&key) && is_value(&value) {
                format!("{key}={value}")
            } else {
                return None;
            });
        }
        for expression in expressions.unwrap_or_default() {
            let key = json::text(expression.get("key")?).filter(|key| is_label(key))?;
            let values = expression.get("values").map_or("null", |values| values.get());
            let values: Option<Vec<&RawValue>> = serde_json::from_str(values).ok()?;
            let values: Vec<_> =
                values.unwrap_or_default().into_iter().map(json::text).collect::<Option<_>>()?;
            if !values.iter().all(|value| is_value(value)) {
                return None;
            }
            let among = values.join(",");
            asked.push(match (&*json::text(expression.get("operator")?)?, values.is_empty()) {
                ("In", false) => format!("{key} in ({among})"),
                ("NotIn", false) => format!("{key} notin ({among})"),
                ("Exists", true) => key.into_owned(),
                ("DoesNotExist", true) => format!("!{key}"),
                _ => return None,
            });
        }
        let label = asked.join(",");
        (1..=LONGEST).contains(&label.len()).then_some(Self { label: Some(label), field: None })
    }
}

fn requirements(term: &Term, read: fn(&str, bool) -> Option<String>) -> Option<Vec<String>> {
    let parts = term.raw.split(',');
    if term.negated && term.raw.contains(',') {
        return None;
    }
    parts.map(|part| read(part, term.negated)).collect()
}

/// `a=b`, `a==b` and `a!=b`, as key, whether they are to be equal, and value.
fn compared(part: &str) -> Option<(&str, bool, &str)> {
    let split = |sign| part.split_once(sign);
    let unequal = split("!=").map(|(key, value)| (key, false, value));
    unequal.or_else(|| split("==").or_else(|| split("=")).map(|(key, value)| (key, true, value)))
}

fn label(part: &str, negated: bool) -> Option<String> {
    if let Some((key, equal, value)) = compared(part) {
        let sign = if equal != negated { "=" } else { "!=" };
        return (is_label(key) && is_value(value)).then(|| format!("{key}{sign}{value}"));
    }
    // That it has the label, whatever its value; or that it hasn't.
    let (key, without) = part.strip_prefix('!').map_or((part, false), |key| (key, true));
    is_label(key).then(|| format!("{}{key}", if without == negated { "" } else { "!" }))
}

fn field(part: &str, negated: bool) -> Option<String> {
    let (key, equal, value) = compared(part)?;
    let is_part = |name: &str| {
        !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
    };
    let sign = if equal != negated { "=" } else { "!=" };
    (key.split('.').all(is_part) && is_field_value(value)).then(|| format!("{key}{sign}{value}"))
}

fn node(term: &Term) -> Option<Vec<String>> {
    let name = &term.raw;
    let sign = if term.negated { "!=" } else { "=" };
    (is_field_value(name) && !name.contains('|'))
        .then(|| vec![format!("spec.nodeName{sign}{name}")])
}

/// Nothing that means something in a selector, and no longer than a name.
fn is_field_value(value: &str) -> bool {
    value.len() <= 253 && !value.contains(|c: char| ",=!\\".contains(c) || c.is_whitespace())
}

/// A label's key: a name, with a domain and `/` before it or not.
fn is_label(key: &str) -> bool {
    let Some((domain, name)) = key.split_once('/') else { return is_name(key) };
    let is_end = |b: Option<&u8>| b.is_some_and(u8::is_ascii_alphanumeric);
    let bytes = domain.as_bytes();
    let is_domain =
        bytes.iter().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-.".contains(b));
    is_name(name)
        && bytes.len() <= 253
        && is_domain
        && is_end(bytes.first())
        && is_end(bytes.last())
}

fn is_value(value: &str) -> bool {
    value.is_empty() || is_name(value)
}

/// At most 63 letters, digits, `-`, `_` and `.`, a letter or digit at each end.
fn is_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    let is_end = |b: Option<&u8>| b.is_some_and(u8::is_ascii_alphanumeric);
    bytes.len() <= 63
        && bytes.iter().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(b))
        && is_end(bytes.first())
        && is_end(bytes.last())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn of_object(selector: serde_json::Value) -> Option<String> {
        let raw = serde_json::value::to_raw_value(&selector).unwrap();
        Selectors::of_object(&raw)?.label
    }

    #[test]
    fn a_workloads_pods_are_asked_for_by_its_own_selector() {
        for (selector, asked) in [
            (json!({"matchLabels": {"tier": "", "app": "shop"}}), "app=shop,tier="),
            (
                json!({
                    "matchLabels": {"app.kubernetes.io/name": "shop"},
                    "matchExpressions": [
                        {"key": "tier", "operator": "In", "values": ["web", "api"]},
                        {"key": "track", "operator": "NotIn", "values": ["canary"]},
                        {"key": "app", "operator": "Exists"},
                        {"key": "old", "operator": "DoesNotExist", "values": []},
                    ],
                }),
                "app.kubernetes.io/name=shop,tier in (web,api),track notin (canary),app,!old",
            ),
            (json!({"matchLabels": {"a": "b"}, "matchExpressions": null}), "a=b"),
        ] {
            assert_eq!(of_object(selector).as_deref(), Some(asked));
        }
    }

    #[test]
    fn a_selector_that_cannot_be_said_whole_selects_nothing() {
        let expression = |of: serde_json::Value| json!({"matchLabels": {"app": "shop"}, "matchExpressions": [of]});
        let many: BTreeMap<String, &str> = (0..500).map(|n| (format!("k{n}"), "v")).collect();
        for selector in [
            // It would be everything there is.
            json!({}),
            json!({"matchLabels": {}, "matchExpressions": []}),
            json!(null),
            json!("app=shop"),
            json!({"matchLabels": ["app"]}),
            json!({"matchLabels": {"app": "shop", "n": 1}}),
            json!({"matchLabels": {"app": "shop", "a b": "c"}}),
            json!({"matchLabels": {"app": "shop,tier=web"}}),
            json!({"matchLabels": {"app": "v".repeat(64)}}),
            json!({"matchLabels": many}),
            json!({"matchLabels": {"app": "shop"}, "matchExpressions": {}}),
            expression(json!("app")),
            expression(json!({"operator": "Exists"})),
            expression(json!({"key": "a)", "operator": "Exists"})),
            expression(json!({"key": "a"})),
            expression(json!({"key": "a", "operator": "Gt", "values": ["1"]})),
            expression(json!({"key": "a", "operator": "In"})),
            expression(json!({"key": "a", "operator": "In", "values": ["b)"]})),
            expression(json!({"key": "a", "operator": "In", "values": [1]})),
            expression(json!({"key": "a", "operator": "In", "values": "b"})),
            expression(json!({"key": "a", "operator": "Exists", "values": ["b"]})),
        ] {
            assert_eq!(of_object(selector.clone()), None, "{selector}");
        }
    }

    fn read(text: &str) -> (Option<String>, Option<String>, Vec<String>) {
        let (Selectors { label, field }, refused) = Selectors::read(&Filter::new(text));
        (label, field, refused)
    }

    #[test]
    fn labels_are_asked_of_the_server_as_typed() {
        for (text, asked) in [
            ("label:app=web", "app=web"),
            ("l:app==web", "app=web"),
            ("label:app!=web", "app!=web"),
            ("-label:app=web", "app!=web"),
            ("-label:app!=web", "app=web"),
            ("label:app", "app"),
            ("-label:app", "!app"),
            ("label:!app", "!app"),
            ("-label:!app", "app"),
            ("label:App=Web", "App=Web"),
            ("label:app=web,tier=fe label:release", "app=web,tier=fe,release"),
            ("label:app.kubernetes.io/name=api", "app.kubernetes.io/name=api"),
            ("label:app=", "app="),
        ] {
            assert_eq!(read(text), (Some(asked.into()), None, vec![]), "{text}");
        }
        assert_eq!(read("web label:"), (None, None, vec![]));
        let long = format!("label:a={}", "v".repeat(64));
        for text in [
            "label:=x",
            "label:a=b=c",
            "label:a,",
            "-label:a=1,b=2",
            "label:-a",
            "label:Upper.Case/x=1",
            "label:/x",
            "label:a=ç",
            &long,
        ] {
            assert_eq!(read(text), (None, None, vec![text.into()]), "{text}");
        }
    }

    #[test]
    fn fields_are_asked_of_the_server_as_typed() {
        for (text, asked) in [
            ("field:status.phase=Running", "status.phase=Running"),
            ("f:spec.nodeName==node-1", "spec.nodeName=node-1"),
            ("field:status.phase!=Running", "status.phase!=Running"),
            ("-field:status.phase=Running", "status.phase!=Running"),
            ("-field:status.phase!=Running", "status.phase=Running"),
            (
                "field:status.phase=Running,spec.nodeName=n1 field:metadata.name=web-1",
                "status.phase=Running,spec.nodeName=n1,metadata.name=web-1",
            ),
            ("field:status.podIP=10.0.0.10", "status.podIP=10.0.0.10"),
            ("field:spec.nodeName=", "spec.nodeName="),
            ("node:worker-1", "spec.nodeName=worker-1"),
            ("-node:worker-1", "spec.nodeName!=worker-1"),
            (
                "node:worker-1 field:status.phase=Running",
                "spec.nodeName=worker-1,status.phase=Running",
            ),
        ] {
            assert_eq!(read(text), (None, Some(asked.into()), vec![]), "{text}");
        }
        for text in [
            "field:spec",
            "field:=x",
            "field:a=b=c",
            "field:a..b=c",
            "field:a=b,",
            "-field:a=1,b=2",
            "field:a=b!c",
            r"field:a=b\,c",
        ]
        .into_iter()
        .chain(["node:a=b", "node:a|b", "node:a,b"])
        {
            assert_eq!(read(text), (None, None, vec![text.into()]), "{text}");
        }
    }

    #[test]
    fn both_are_read_from_one_filter() {
        let (selectors, refused) = Selectors::read(&Filter::new(
            "web label:app=web field:status.phase=Running label:=x s:running",
        ));
        assert_eq!(selectors.to_string(), "label app=web, field status.phase=Running");
        assert_eq!(refused, ["label:=x"]);
        assert_eq!(Selectors::default().to_string(), "");
    }
}
